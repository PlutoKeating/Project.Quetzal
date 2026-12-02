#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

//! 公开命令行只显示产品名 GleanIt；`qz`、`quetzalcoatld` 与 `QUETZALCOATL_HOME` 保持兼容。

use std::process::Command;

fn stdout_of(bin: &str, args: &[&str]) -> String {
    let output = Command::new(bin).args(args).output().expect("运行命令行");
    assert!(output.status.success(), "{} {:?} 退出失败", bin, args);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn qz_version_banner_uses_gleanit() {
    let banner = stdout_of(env!("CARGO_BIN_EXE_qz"), &["--version"]);
    assert!(banner.contains("qz (GleanIt CLI)"), "{banner}");
    assert!(!banner.contains("Quetzalcoatl"), "{banner}");
}

#[test]
fn quetzalcoatld_help_names_gleanit_home_and_keeps_the_env_var() {
    let help = stdout_of(env!("CARGO_BIN_EXE_quetzalcoatld"), &["--help"]);
    assert!(help.contains("GleanIt home directory"), "{help}");
    assert!(help.contains("QUETZALCOATL_HOME"), "{help}");
    assert!(!help.contains("Quetzalcoatl home directory"), "{help}");
}

#[test]
fn host_connect_copy_uses_gleanit_when_detaching_and_trusting_hooks() {
    let source = include_str!("../src/bin/qz.rs");
    for required in [
        "不再有 GleanIt 的任何东西",
        "profile 里不再有 GleanIt",
        "信任 GleanIt 的钩子",
    ] {
        assert!(source.contains(required), "缺少 `{required}`");
    }
    assert!(!source.contains("不再有 Quetzalcoatl"));
    assert!(!source.contains("信任 Quetzalcoatl"));
}
