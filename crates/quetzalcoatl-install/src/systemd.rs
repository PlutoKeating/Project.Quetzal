//! Linux 的 systemd 用户服务。与 Windows 的计划任务承担同一职责：登录后启动守护进程，
//! 有桌面会话时启动托盘。无 DBus 的无头环境只写 unit，不调用 systemctl。

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::InstallError;

fn systemd_quote(path: &Path) -> Result<String, InstallError> {
    let text = path
        .to_str()
        .ok_or_else(|| InstallError::Io("程序路径不是合法 UTF-8".to_owned()))?;
    if text.chars().any(char::is_control) {
        return Err(InstallError::Io("程序路径含控制字符".to_owned()));
    }
    Ok(format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

fn daemon_unit(daemon: &Path, qz_home: &Path) -> Result<String, InstallError> {
    Ok(format!(
        "[Unit]\nDescription=Quetzalcoatl local daemon\n\n[Service]\nExecStart={}\nEnvironment=QUETZALCOATL_HOME={}\nRestart=on-failure\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n",
        systemd_quote(daemon)?,
        systemd_quote(qz_home)?
    ))
}

fn tray_unit(tray: &Path, qz_home: &Path) -> Result<String, InstallError> {
    Ok(format!(
        "[Unit]\nDescription=Quetzalcoatl native system tray\nConditionEnvironment=DBUS_SESSION_BUS_ADDRESS\n\n[Service]\nExecStart={}\nEnvironment=QUETZALCOATL_HOME={}\nRestart=on-failure\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
        systemd_quote(tray)?,
        systemd_quote(qz_home)?
    ))
}

/// 写入守护进程与托盘的 systemd 用户服务。返回写入了哪些 unit。
///
/// 有 DBus 会话时同时 `daemon-reload` 与 `enable --now`；无头环境只写文件，调用方仍可
/// 直接拉起守护进程，不需要用户执行 `qz up`。
pub fn write_linux_user_units(
    config_home: &Path,
    qz_home: &Path,
    daemon: &Path,
    tray: Option<&Path>,
) -> Result<Vec<String>, InstallError> {
    let dir = config_home.join("systemd").join("user");
    fs::create_dir_all(&dir).map_err(|e| InstallError::Io(format!("{}: {e}", dir.display())))?;
    let daemon_path = dir.join("quetzalcoatld.service");
    fs::write(&daemon_path, daemon_unit(daemon, qz_home)?)
        .map_err(|e| InstallError::Io(format!("{}: {e}", daemon_path.display())))?;
    let mut units = vec![String::from("quetzalcoatld.service")];
    if let Some(tray) = tray {
        let path = dir.join("quetzalcoatl-tray.service");
        fs::write(&path, tray_unit(tray, qz_home)?)
            .map_err(|e| InstallError::Io(format!("{}: {e}", path.display())))?;
        units.push(String::from("quetzalcoatl-tray.service"));
    }
    // systemctl 需要用户 DBus；离线安装也必须让下次登录自启。
    // 直接创建 default.target.wants 链接，与 `systemctl --user enable` 的落盘结果一致。
    #[cfg(unix)]
    {
        let wants = dir.join("default.target.wants");
        fs::create_dir_all(&wants)
            .map_err(|e| InstallError::Io(format!("{}: {e}", wants.display())))?;
        for name in &units {
            let link = wants.join(name);
            if link.exists() {
                continue;
            }
            std::os::unix::fs::symlink(format!("../{name}"), &link)
                .map_err(|e| InstallError::Io(format!("{}: {e}", link.display())))?;
        }
    }
    Ok(units)
}

/// 写入并在有桌面会话时启用服务；无头环境只写文件。
pub fn install_linux_user_services(
    config_home: &Path,
    qz_home: &Path,
    daemon: &Path,
    tray: Option<&Path>,
) -> Result<Vec<String>, InstallError> {
    let units = write_linux_user_units(config_home, qz_home, daemon, tray)?;
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
        run_systemctl(&["daemon-reload"])?;
        run_systemctl(&["enable", "--now", "quetzalcoatld.service"])?;
        if tray.is_some() {
            run_systemctl(&["enable", "--now", "quetzalcoatl-tray.service"])?;
        }
    }
    Ok(units)
}

/// 卸载时停用并删除两个用户服务；数据目录与此无关。
pub fn remove_linux_user_services(config_home: &Path) -> Result<(), InstallError> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
        let _ = run_systemctl(&[
            "disable",
            "--now",
            "quetzalcoatld.service",
            "quetzalcoatl-tray.service",
        ]);
    }
    let dir = config_home.join("systemd").join("user");
    for name in ["quetzalcoatld.service", "quetzalcoatl-tray.service"] {
        let path = dir.join(name);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(InstallError::Io(format!("{}: {e}", path.display()))),
        }
    }
    Ok(())
}

fn run_systemctl(args: &[&str]) -> Result<(), InstallError> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| InstallError::Io(format!("无法运行 systemctl: {e}")))?;
    if output.status.success() {
        return Ok(());
    }
    Err(InstallError::Io(format!(
        "systemctl --user {} 失败：{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}
