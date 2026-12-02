#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

//! 安装核心的行为契约：清单验签、文件摘要、镜像顺序下载、回执读写、目录布局与
//! 与 `scripts/install.sh` 共用的发布公钥。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use quetzalcoatl_install::{
    Entry, InstallError, RELEASE_PUBKEY_RAW, Receipt, fetch_first_verified, linux_layout,
    read_receipt, verify_file, verify_manifest, windows_layout, write_receipt,
};
use sha2::{Digest, Sha256};

fn scratch(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("系统时钟早于 1970")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("qz-install-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 合成的发布密钥（只用于测试，不是生产密钥）。
fn synthetic_key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn sample_sums() -> String {
    format!(
        "{}  quetzalcoatl-2.1.0-linux-x64.tar.gz\n{}  quetzalcoatl-2.1.0-windows-x64-Setup.exe\ncommit {COMMIT} v2.1.0\n",
        sha256_hex(b"linux bytes"),
        sha256_hex(b"windows bytes"),
    )
}

fn sign_base64(key: &SigningKey, msg: &[u8]) -> String {
    STANDARD.encode(key.sign(msg).to_bytes())
}

// ---------------------------------------------------------------- 清单验签

#[test]
fn verify_manifest_accepts_valid_signature_and_parses_entries() {
    let key = synthetic_key();
    let pubkey = key.verifying_key().to_bytes();
    let sums = sample_sums();
    let sig = sign_base64(&key, sums.as_bytes());

    let manifest = verify_manifest(sums.as_bytes(), &sig, &pubkey).expect("合法签名应通过");

    assert_eq!(manifest.tag, "v2.1.0");
    assert_eq!(manifest.version, "2.1.0");
    assert_eq!(manifest.commit, COMMIT);
    assert_eq!(manifest.entries.len(), 2);
    assert_eq!(
        manifest.entries[0].name,
        "quetzalcoatl-2.1.0-linux-x64.tar.gz"
    );
    assert_eq!(manifest.entries[0].sha256, sha256_hex(b"linux bytes"));
    assert_eq!(
        manifest.entries[1].name,
        "quetzalcoatl-2.1.0-windows-x64-Setup.exe"
    );
}

#[test]
fn verify_manifest_rejects_tampered_content() {
    let key = synthetic_key();
    let pubkey = key.verifying_key().to_bytes();
    let sums = sample_sums();
    let sig = sign_base64(&key, sums.as_bytes());
    let tampered = sums.replace(&sha256_hex(b"linux bytes"), &sha256_hex(b"evil bytes"));

    let err = verify_manifest(tampered.as_bytes(), &sig, &pubkey).expect_err("篡改必须失败");

    assert_eq!(err, InstallError::Signature);
}

#[test]
fn verify_manifest_rejects_signature_from_another_key() {
    let key = synthetic_key();
    let other = SigningKey::from_bytes(&[9u8; 32]);
    let sums = sample_sums();
    let sig = sign_base64(&other, sums.as_bytes());

    let err = verify_manifest(sums.as_bytes(), &sig, &key.verifying_key().to_bytes())
        .expect_err("他人签名必须失败");

    assert_eq!(err, InstallError::Signature);
}

#[test]
fn verify_manifest_rejects_undecodable_signature() {
    let key = synthetic_key();
    let sums = sample_sums();

    let err = verify_manifest(
        sums.as_bytes(),
        "not base64 !!",
        &key.verifying_key().to_bytes(),
    )
    .expect_err("非法 base64 必须失败");

    assert_eq!(err, InstallError::Signature);
}

#[test]
fn verify_manifest_rejects_malformed_lines_only_after_signature_passes() {
    let key = synthetic_key();
    let pubkey = key.verifying_key().to_bytes();
    let bad = format!("{COMMIT}  not-a-digest-line\ncommit {COMMIT} v2.1.0\n");
    let sig = sign_base64(&key, bad.as_bytes());

    let err = verify_manifest(bad.as_bytes(), &sig, &pubkey).expect_err("畸形行必须失败");

    assert!(matches!(err, InstallError::Manifest(_)), "得到 {err:?}");
}

#[test]
fn verify_manifest_requires_commit_line() {
    let key = synthetic_key();
    let pubkey = key.verifying_key().to_bytes();
    let no_commit = format!(
        "{}  quetzalcoatl-2.1.0-linux-x64.tar.gz\n",
        sha256_hex(b"linux bytes")
    );
    let sig = sign_base64(&key, no_commit.as_bytes());

    let err =
        verify_manifest(no_commit.as_bytes(), &sig, &pubkey).expect_err("缺少 commit 行必须失败");

    assert!(matches!(err, InstallError::Manifest(_)), "得到 {err:?}");
}

#[test]
fn verify_manifest_rejects_path_traversal_and_foreign_names() {
    let key = synthetic_key();
    let pubkey = key.verifying_key().to_bytes();
    let digest = sha256_hex(b"x");
    for name in [
        "../quetzalcoatl-evil",
        "quetzalcoatl-a/../../b",
        "README.md",
    ] {
        let sums = format!("{digest}  {name}\ncommit {COMMIT} v2.1.0\n");
        let sig = sign_base64(&key, sums.as_bytes());

        let err = verify_manifest(sums.as_bytes(), &sig, &pubkey).expect_err("非法资产名必须失败");

        assert!(
            matches!(err, InstallError::Manifest(_)),
            "{name}: 得到 {err:?}"
        );
    }
}

// ---------------------------------------------------------------- 文件摘要

#[test]
fn verify_file_accepts_matching_digest_and_rejects_wrong_one() {
    let dir = scratch("digest");
    let path = dir.join("quetzalcoatl-2.1.0-linux-x64.tar.gz");
    fs::write(&path, b"linux bytes").expect("写入测试文件");

    verify_file(&path, &sha256_hex(b"linux bytes")).expect("正确摘要应通过");

    let err = verify_file(&path, &sha256_hex(b"other")).expect_err("错误摘要必须失败");
    assert_eq!(
        err,
        InstallError::Digest {
            name: "quetzalcoatl-2.1.0-linux-x64.tar.gz".to_owned()
        }
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn verify_file_reports_missing_file_as_io_error() {
    let dir = scratch("missing");
    let err = verify_file(&dir.join("nope"), &sha256_hex(b"x")).expect_err("缺失文件必须失败");
    assert!(matches!(err, InstallError::Io(_)), "得到 {err:?}");
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- 镜像顺序下载

#[test]
fn fetch_uses_next_mirror_when_first_digest_is_wrong() {
    let dir = scratch("fetch-mirror");
    let dest = dir.join("quetzalcoatl-2.1.0-linux-x64.tar.gz");
    let good = b"linux bytes".to_vec();
    let urls = vec![
        "https://first.example/asset".to_owned(),
        "https://second.example/asset".to_owned(),
    ];
    let mut asked = Vec::new();
    let used = fetch_first_verified(&urls, &dest, &sha256_hex(&good), &mut |url: &str| {
        asked.push(url.to_owned());
        if url.contains("first") {
            Ok(b"tampered".to_vec())
        } else {
            Ok(good.clone())
        }
    })
    .expect("第二个镜像应通过校验");

    assert_eq!(used, "https://second.example/asset");
    assert_eq!(asked, urls);
    assert_eq!(fs::read(&dest).expect("读取结果"), good);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn fetch_continues_past_transport_errors() {
    let dir = scratch("fetch-transport");
    let dest = dir.join("asset");
    let good = b"good".to_vec();
    let urls = vec![
        "https://down.example/a".to_owned(),
        "https://up.example/a".to_owned(),
    ];

    let used = fetch_first_verified(&urls, &dest, &sha256_hex(&good), &mut |url: &str| {
        if url.contains("down") {
            Err(InstallError::Io("connection reset".to_owned()))
        } else {
            Ok(good.clone())
        }
    })
    .expect("传输失败后应切换镜像");

    assert_eq!(used, "https://up.example/a");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn fetch_never_leaves_unverified_bytes_when_every_source_fails() {
    let dir = scratch("fetch-none");
    let dest = dir.join("asset");
    let urls = vec![
        "https://a.example/x".to_owned(),
        "https://b.example/x".to_owned(),
    ];

    let err = fetch_first_verified(&urls, &dest, &sha256_hex(b"expected"), &mut |_: &str| {
        Ok(b"unexpected".to_vec())
    })
    .expect_err("全部镜像摘要不符必须失败");

    assert!(matches!(err, InstallError::Digest { .. }), "得到 {err:?}");
    assert!(!dest.exists(), "未校验的字节不得落到目标路径");
    let leftovers: Vec<_> = fs::read_dir(&dir).expect("列目录").collect();
    assert!(leftovers.is_empty(), "不得残留临时文件: {leftovers:?}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn fetch_without_sources_is_an_error() {
    let dir = scratch("fetch-empty");
    let err = fetch_first_verified(
        &[],
        &dir.join("asset"),
        &sha256_hex(b"x"),
        &mut |_: &str| Ok(Vec::new()),
    )
    .expect_err("无镜像必须失败");
    assert!(matches!(err, InstallError::Io(_)), "得到 {err:?}");
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- 回执

fn sample_receipt(entry: Entry, daemon_task: Option<&str>, dsh_profile: Option<&str>) -> Receipt {
    Receipt {
        version: "2.1.0".to_owned(),
        entry,
        install_root: PathBuf::from("/home/u/AppData/Local/Quetzalcoatl.App"),
        data_root: PathBuf::from("/home/u/AppData/Local/Quetzalcoatl"),
        daemon_task: daemon_task.map(str::to_owned),
        dsh_profile: dsh_profile.map(str::to_owned),
        qz_bin: None,
        installed_at: "2026-12-01T10:00:00+08:00".to_owned(),
    }
}

#[test]
fn receipt_round_trips_every_field() {
    let dir = scratch("receipt");
    let path = dir.join("install").join("receipt.json");
    let original = sample_receipt(Entry::Both, Some("Quetzalcoatl Daemon"), Some("work"));

    write_receipt(&path, &original).expect("写入回执");
    let read = read_receipt(&path).expect("读取回执").expect("应存在");

    assert_eq!(read, original);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn receipt_round_trips_none_options_and_all_entry_kinds() {
    let dir = scratch("receipt-none");
    for entry in [Entry::Installer, Entry::DshBootstrap, Entry::Both] {
        let path = dir.join(format!("{entry:?}.json"));
        let original = sample_receipt(entry, None, None);
        write_receipt(&path, &original).expect("写入回执");
        assert_eq!(read_receipt(&path).expect("读取").expect("存在"), original);
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn read_receipt_returns_none_when_absent() {
    let dir = scratch("receipt-absent");
    let got = read_receipt(&dir.join("receipt.json")).expect("缺失不是错误");
    assert!(got.is_none());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn write_receipt_leaves_no_temporary_file_behind() {
    let dir = scratch("receipt-atomic");
    let path = dir.join("receipt.json");
    write_receipt(&path, &sample_receipt(Entry::Installer, None, None)).expect("写入回执");
    let names: Vec<String> = fs::read_dir(&dir)
        .expect("列目录")
        .map(|e| {
            e.expect("目录项")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, vec!["receipt.json".to_owned()]);
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- 目录布局

#[test]
fn windows_layout_separates_program_and_data_under_localappdata() {
    let local = Path::new("/home/u/AppData/Local");
    let layout = windows_layout(local);

    assert_ne!(layout.program_root, layout.data_root);
    assert!(layout.program_root.starts_with(local));
    assert!(layout.data_root.starts_with(local));
    assert_eq!(layout.program_root, local.join("Quetzalcoatl.App"));
    assert_eq!(layout.data_root, local.join("Quetzalcoatl"));
    assert_eq!(
        layout.receipt_path,
        local
            .join("Quetzalcoatl")
            .join("install")
            .join("receipt.json")
    );
}

#[test]
fn linux_layout_keeps_data_in_quetzalcoatl_home_default() {
    let home = Path::new("/home/u");
    let layout = linux_layout(home);

    assert_ne!(layout.program_root, layout.data_root);
    assert_eq!(layout.data_root, home.join(".quetzalcoatl"));
    assert!(layout.receipt_path.starts_with(&layout.data_root));
    assert!(
        layout.receipt_path.ends_with("install/receipt.json")
            || layout.receipt_path.ends_with(r"install\receipt.json")
    );
}

// ---------------------------------------------------------------- 公钥一致性

#[test]
fn release_pubkey_matches_install_script() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install.sh");
    let text = fs::read_to_string(&script).expect("读取 scripts/install.sh");
    let line = text
        .lines()
        .find(|l| l.starts_with("RELEASE_PUBKEY=\""))
        .expect("install.sh 必须声明 RELEASE_PUBKEY");
    let value = line
        .trim_start_matches("RELEASE_PUBKEY=\"")
        .trim_end_matches('"');
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(value)
        .expect("RELEASE_PUBKEY 必须是 base64url");

    assert_eq!(decoded.as_slice(), RELEASE_PUBKEY_RAW.as_slice());
}

// ---------------------------------------------------------------- 非 Windows 的计划任务

#[cfg(not(windows))]
#[test]
fn logon_task_is_unsupported_off_windows() {
    use quetzalcoatl_install::{register_logon_task, remove_logon_task};
    let exe = Path::new("/usr/bin/true");
    assert_eq!(
        register_logon_task("QuetzalcoatlTest", exe, &["daemon"]),
        Err(InstallError::Unsupported)
    );
    assert_eq!(
        remove_logon_task("QuetzalcoatlTest"),
        Err(InstallError::Unsupported)
    );
}

#[test]
fn install_error_has_human_readable_display() {
    let samples = [
        InstallError::Signature,
        InstallError::Digest {
            name: "quetzalcoatl-x".to_owned(),
        },
        InstallError::Io("disk full".to_owned()),
        InstallError::Unsupported,
        InstallError::Manifest("missing commit".to_owned()),
    ];
    for e in samples {
        assert!(!e.to_string().is_empty(), "{e:?}");
    }
}

#[test]
fn verify_manifest_for_rejects_a_replayed_older_tag() {
    use quetzalcoatl_install::verify_manifest_for;
    let key = synthetic_key();
    let sums = sample_sums();
    let sig = sign_base64(&key, sums.as_bytes());
    let pubkey: [u8; 32] = key.verifying_key().to_bytes();
    assert!(verify_manifest_for(sums.as_bytes(), &sig, &pubkey, Some("v9.9.9")).is_err());
    let parsed = verify_manifest_for(sums.as_bytes(), &sig, &pubkey, Some("v2.1.0"))
        .expect("正确 tag 必须通过");
    assert_eq!(parsed.version, "2.1.0");
}

#[test]
fn linux_layout_keeps_program_inside_bin() {
    use quetzalcoatl_install::linux_layout;
    let home = Path::new("/home/someone");
    let layout = linux_layout(home);
    assert_eq!(layout.program_root, home.join(".local").join("bin"));
    assert_ne!(layout.program_root, layout.data_root);
}

#[test]
fn manifest_rejects_windows_reserved_names() {
    use ed25519_dalek::Signer as _;
    use quetzalcoatl_install::verify_manifest;
    let key = synthetic_key();
    for bad in [
        "quetzalcoatl-x:evil ".trim_end(),
        "quetzalcoatl-x.",
        "quetzalcoatl-a|b",
    ] {
        let sums = format!(
            "{}  {}\ncommit {} v2.1.0\n",
            sha256_hex(b"x"),
            bad,
            "a".repeat(40)
        );
        let sig = sign_base64(&key, sums.as_bytes());
        let pubkey: [u8; 32] = key.verifying_key().to_bytes();
        assert!(
            verify_manifest(sums.as_bytes(), &sig, &pubkey).is_err(),
            "{bad} 必须被拒绝"
        );
        let _ = key.sign(b"");
    }
}

#[test]
fn receipt_rejects_nested_program_and_data_roots() {
    let dir = scratch("receipt-nested");
    let path = dir.join("receipt.json");
    let mut receipt = sample_receipt(Entry::Installer, None, None);
    receipt.install_root = dir.join("program");
    receipt.data_root = receipt.install_root.join("data");
    // 写入不做校验（调用方决定布局），读取必须拒绝嵌套布局。
    write_receipt(&path, &receipt).expect("write");
    assert!(read_receipt(&path).is_err());
}

#[test]
fn receipt_rejects_unknown_fields() {
    let dir = scratch("receipt-unknown");
    let path = dir.join("receipt.json");
    let mut value =
        serde_json::to_value(sample_receipt(Entry::Installer, None, None)).expect("json");
    value["surprise"] = serde_json::json!(true);
    std::fs::write(&path, serde_json::to_vec(&value).expect("json")).expect("write");
    assert!(read_receipt(&path).is_err());
}

#[test]
fn linux_units_cover_daemon_and_tray_without_touching_systemctl() {
    let dir = scratch("linux-units");
    let daemon = dir.join("bin dir").join("quetzalcoatld");
    let tray = dir.join("bin dir").join("quetzalcoatl-tray");
    let units = quetzalcoatl_install::write_linux_user_units(&dir, &dir, &daemon, Some(&tray))
        .expect("写 unit");
    assert_eq!(units.len(), 2);
    let service = std::fs::read_to_string(dir.join("systemd/user/quetzalcoatld.service"))
        .expect("daemon unit");
    assert!(service.contains("Restart=on-failure"));
    assert!(service.contains("WantedBy=default.target"));
    assert!(service.contains("Environment=QUETZALCOATL_HOME="));
    assert!(
        dir.join("systemd/user/default.target.wants/quetzalcoatld.service")
            .exists()
    );
    assert!(
        dir.join("systemd/user/default.target.wants/quetzalcoatl-tray.service")
            .exists()
    );
    assert!(service.contains("\\\"") || service.contains("bin dir"));
    assert!(service.contains("Description=GleanIt local daemon"));
    let tray_service = std::fs::read_to_string(dir.join("systemd/user/quetzalcoatl-tray.service"))
        .expect("tray unit");
    assert!(tray_service.contains("[Unit]\nDescription=GleanIt native system tray\nConditionEnvironment=DBUS_SESSION_BUS_ADDRESS"));
    assert!(tray_service.contains("Environment=QUETZALCOATL_HOME="));
}
