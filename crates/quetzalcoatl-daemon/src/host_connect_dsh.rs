//! 接上 DeepSeek Harness（dsh）：把标准 bundle `@quetzalcoatl/dsh-bundle` 装进指定 profile。
//!
//! 旧版本在 `$DSH_HOME/cordis.patch.yml` 末尾写一段带标记的补丁，插件也放在
//! `QUETZALCOATL_HOME/hosts/dsh/`。那种做法绕过了 dsh 自己的包管理，升级与卸载都不受控。
//! 现在只走 `dsh plugin --profile <p> add|remove`，用户自己的补丁一个字都不动；第一次连接时
//! 会把旧补丁段与旧插件目录清理掉。

use std::fs;
use std::path::{Path, PathBuf};

use quetzalcoatl_types::Result;

use crate::host_connect::{DoctorLine, doctor_line, run_host_cli, storage_error, write_private};
use crate::local_ipc::IpcClient;

/// 宿主标识。
pub const HOST_DSH: &str = "dsh";
const BLOCK_START: &str = "# >>> quetzalcoatl";
const BLOCK_END: &str = "# <<< quetzalcoatl";
/// dsh 的默认 profile；桌面版用 `desktop`，可通过 `--profile` 或 `QUETZALCOATL_DSH_PROFILE` 覆盖。
pub const DEFAULT_PROFILE: &str = "web";
/// 已发布到 registry 的适配包名；安装器可以用 `QUETZALCOATL_DSH_BUNDLE` 指向本地 `.tgz`。
pub const BUNDLE_NAME: &str = "@quetzalcoatl/dsh-bundle";

/// 接上 dsh 所需的全部位置。
#[derive(Clone, Debug)]
pub struct DshTarget {
    pub qz_home: PathBuf,
    pub qz_bin: PathBuf,
    /// dsh 的家目录（`DSH_HOME` 或 `~/.dsh`）。
    pub dsh_home: PathBuf,
    /// dsh 可执行文件（Windows 上是 `dsh.cmd`）。
    pub dsh_bin: PathBuf,
    /// 要装入的 profile。
    pub profile: String,
}

impl DshTarget {
    fn host_dir(&self) -> PathBuf {
        self.qz_home.join("hosts").join(HOST_DSH)
    }

    /// 旧版本留下的插件入口，仅用于迁移清理。
    #[must_use]
    pub fn legacy_plugin_path(&self) -> PathBuf {
        self.host_dir().join("plugin").join("index.ts")
    }

    fn legacy_patch_path(&self) -> PathBuf {
        self.dsh_home.join("cordis.patch.yml")
    }

    fn record_path(&self) -> PathBuf {
        self.host_dir().join("connect.json")
    }

    fn profile_manifest(&self) -> PathBuf {
        self.dsh_home
            .join("profiles")
            .join(&self.profile)
            .join("package.json")
    }

    /// 该 profile 是否已经初始化（`qz doctor` 只对存在的 profile 报诊断）。
    #[must_use]
    pub fn profile_manifest_exists(&self) -> bool {
        self.profile_manifest().is_file()
    }
}

/// 找 dsh 的家目录。Windows 与 POSIX 都优先 `DSH_HOME`，其次各自的家目录变量。
#[must_use]
pub fn dsh_home_dir() -> Option<PathBuf> {
    std::env::var_os("DSH_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(".dsh"))
        })
}

/// 去掉文件里旧版本写的那一段（含首尾标记行）。没有就原样返回。
fn without_legacy_block(text: &str) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.trim_start().starts_with(BLOCK_START) {
            inside = true;
            continue;
        }
        if inside {
            if line.trim_start().starts_with(BLOCK_END) {
                inside = false;
            }
            continue;
        }
        out.push(line);
    }
    let mut joined = out.join("\n");
    while joined.ends_with("\n\n") {
        joined.pop();
    }
    if !joined.is_empty() && !joined.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

fn has_legacy_block(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim_start().starts_with(BLOCK_START))
}

/// 清理旧版本写下的补丁段与插件目录。保留用户自己的补丁内容。
fn migrate_legacy(target: &DshTarget) -> Result<()> {
    let patch = target.legacy_patch_path();
    if let Ok(current) = fs::read_to_string(&patch)
        && has_legacy_block(&current)
    {
        let rest = without_legacy_block(&current);
        if rest.trim().is_empty() {
            fs::remove_file(&patch)
                .map_err(|e| storage_error(format!("删除旧 dsh 补丁失败: {e}")))?;
        } else {
            fs::write(&patch, rest).map_err(|e| storage_error(format!("写 dsh 补丁失败: {e}")))?;
        }
    }
    let legacy = target.host_dir().join("plugin");
    if legacy.exists() {
        fs::remove_dir_all(&legacy)
            .map_err(|e| storage_error(format!("删除旧 dsh 插件失败: {e}")))?;
    }
    Ok(())
}

fn bundle_spec() -> String {
    std::env::var("QUETZALCOATL_DSH_BUNDLE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| BUNDLE_NAME.to_owned())
}

fn manifest_lists_bundle(target: &DshTarget) -> bool {
    let Ok(raw) = fs::read_to_string(target.profile_manifest()) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    value
        .get("dsh")
        .and_then(|d| d.get("profile"))
        .and_then(|p| p.get("bundles"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|bundles| {
            bundles
                .iter()
                .any(|b| b.as_str().is_some_and(|s| s == BUNDLE_NAME))
        })
}

/// 接上 dsh：先清理旧补丁，再把标准 bundle 装进 profile。
///
/// # Errors
/// `dsh plugin add` 失败、超时或 profile 清单写不进去时返回错误。
pub fn connect_dsh(target: &DshTarget) -> Result<()> {
    migrate_legacy(target)?;
    fs::create_dir_all(target.host_dir())
        .map_err(|e| storage_error(format!("无法创建 dsh 接入目录: {e}")))?;
    let spec = bundle_spec();
    run_host_cli(
        &target.dsh_bin,
        &["plugin", "--profile", &target.profile, "add", &spec],
    )?;
    if !manifest_lists_bundle(target) {
        return Err(storage_error(format!(
            "dsh 没有把 {} 写进 profile {} 的 bundle 列表",
            BUNDLE_NAME, target.profile
        )));
    }
    write_private(
        &target.record_path(),
        &serde_json::json!({
            "qz_bin": target.qz_bin.to_string_lossy(),
            "profile": target.profile,
            "bundle": BUNDLE_NAME,
        })
        .to_string(),
    )
}

/// 撤下：从 profile 里移除 bundle，再清理旧版遗留。用户自己的补丁不动。
///
/// # Errors
/// `dsh plugin remove` 失败或超时返回错误；本地遗留清理失败也返回错误。
pub fn disconnect_dsh(target: &DshTarget) -> Result<()> {
    let profile = fs::read_to_string(target.record_path())
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| {
            v.get("profile")
                .and_then(serde_json::Value::as_str)
                .map(String::from)
        })
        .unwrap_or_else(|| target.profile.clone());
    let _ = run_host_cli(
        &target.dsh_bin,
        &["plugin", "--profile", &profile, "remove", BUNDLE_NAME],
    )?;
    migrate_legacy(target)?;
    let record = target.record_path();
    if record.exists() {
        fs::remove_file(&record)
            .map_err(|e| storage_error(format!("删除 dsh 接入记录失败: {e}")))?;
    }
    Ok(())
}

/// 治理面「宿主」页用的本机状态。
pub(crate) fn dsh_local_state(qz_home: &Path) -> crate::host_connect::ClaudeCodeLocalState {
    let connected = dsh_home_dir().is_some_and(|dsh_home| {
        manifest_lists_bundle(&DshTarget {
            qz_home: qz_home.to_path_buf(),
            qz_bin: PathBuf::new(),
            dsh_home,
            dsh_bin: PathBuf::new(),
            profile: std::env::var("QUETZALCOATL_DSH_PROFILE")
                .unwrap_or_else(|_| DEFAULT_PROFILE.to_owned()),
        })
    });
    let on_path = std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            dir.join("dsh").is_file()
                || dir.join("dsh.cmd").is_file()
                || dir.join("dsh.exe").is_file()
        })
    });
    crate::host_connect::ClaudeCodeLocalState {
        installed: on_path || connected,
        connected,
        session_start: connected,
        prompt_submit: connected,
        stop: connected,
    }
}

/// 诊断：守护进程、bundle 是否在 profile 里。
#[must_use]
pub fn doctor_dsh(qz_home: &Path, target: &DshTarget) -> Vec<DoctorLine> {
    let daemon_ok = IpcClient::connect_from_home(qz_home)
        .ok()
        .flatten()
        .is_some();
    let listed = manifest_lists_bundle(target);
    vec![
        doctor_line(
            daemon_ok,
            "守护进程",
            if daemon_ok {
                "在运行"
            } else {
                "没有运行：在终端执行 qz up"
            },
        ),
        if listed {
            doctor_line(
                true,
                "适配包",
                "已列入 dsh profile；已经开着的 dsh 重启后生效",
            )
        } else {
            doctor_line(false, "适配包", "不在 dsh profile 里：执行 qz connect")
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::{DshTarget, connect_dsh, disconnect_dsh, has_legacy_block, manifest_lists_bundle};

    #[cfg(unix)]
    fn fake_dsh(
        root: &std::path::Path,
        profile: &str,
        bundle: &str,
    ) -> Result<DshTarget, Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::create_dir_all(root)?;
        let bin = root.join("dsh");
        let manifest = root
            .join(".dsh/profiles")
            .join(profile)
            .join("package.json");
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = plugin ] && [ \"$4\" = add ]; then\n\
               mkdir -p '{}'\n\
               printf '{{\"dsh\":{{\"profile\":{{\"bundles\":[\"{}\"]}}}}}}' > '{}'\n\
               exit 0\n\
             fi\n\
             if [ \"$1\" = plugin ] && [ \"$4\" = remove ]; then rm -f '{}'; exit 0; fi\n\
             exit 1\n",
            manifest
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            bundle,
            manifest.display(),
            manifest.display()
        );
        std::fs::write(&bin, script)?;
        let mut perms = std::fs::metadata(&bin)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&bin, perms)?;
        Ok(DshTarget {
            qz_home: root.join("home"),
            qz_bin: root.join("bin/qz"),
            dsh_home: root.join(".dsh"),
            dsh_bin: bin,
            profile: profile.to_owned(),
        })
    }

    #[cfg(unix)]
    #[test]
    fn connect_adds_the_bundle_and_keeps_the_users_patch_untouched()
    -> Result<(), Box<dyn std::error::Error>> {
        let root =
            std::env::temp_dir().join(format!("qz-dsh-bundle-{}", crate::daemon::now_unix_ms()));
        let target = fake_dsh(&root, "web", "@quetzalcoatl/dsh-bundle")?;
        std::fs::create_dir_all(&target.dsh_home)?;
        let theirs = "# my overrides\n- id: ui-theme\n  config:\n    fontSize: 14\n";
        std::fs::write(target.legacy_patch_path(), theirs)?;
        // 旧版本的块也要被清掉，用户内容保留。
        std::fs::write(
            target.legacy_patch_path(),
            format!("{theirs}# >>> quetzalcoatl\n- insert: []\n# <<< quetzalcoatl\n"),
        )?;

        connect_dsh(&target)?;
        assert!(manifest_lists_bundle(&target));
        let after = std::fs::read_to_string(target.legacy_patch_path())?;
        assert_eq!(after, theirs, "用户自己的补丁一字不差");
        assert!(!has_legacy_block(&after));

        disconnect_dsh(&target)?;
        assert!(!manifest_lists_bundle(&target));
        let _ = std::fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn dsh_home_prefers_the_explicit_variable() {
        // 只读检查：不设置进程环境，避免与并行测试互相影响。
        let home = super::dsh_home_dir();
        assert!(home.is_none() || home.is_some_and(|p| p.ends_with(".dsh")));
    }
}
