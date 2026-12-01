//! dsh 首启引导解包后调用 `qz install` 的契约：回执必须带 qz_bin，且路径真实存在。

use std::fs;
use std::process::Command;

#[test]
fn qz_install_writes_a_receipt_with_the_qz_binary() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!("qz-install-receipt-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    let runtime = root.join("runtime");
    fs::create_dir_all(runtime.join("bin"))?;
    fs::write(runtime.join("bin").join("qz"), b"")?;
    let output = Command::new(env!("CARGO_BIN_EXE_qz"))
        .args([
            "install",
            "--runtime-root",
            runtime.to_str().ok_or("runtime path")?,
            "--version",
            "2.1.2",
            "--entry",
            "dsh-bootstrap",
            "--home",
            home.to_str().ok_or("home path")?,
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(home.join("install/receipt.json"))?)?;
    assert_eq!(receipt["version"], "2.1.2");
    assert_eq!(receipt["entry"], "dsh_bootstrap");
    assert_eq!(receipt["install_root"], runtime.to_string_lossy().as_ref());
    let qz = receipt["qz_bin"].as_str().ok_or("qz_bin missing")?;
    assert!(std::path::Path::new(qz).is_file(), "{qz}");
    // 安装入口必须真正启动守护进程，而不只是写回执。
    let status = Command::new(env!("CARGO_BIN_EXE_qz"))
        .args(["status", "--json", "--home", home.to_str().ok_or("home")?])
        .output()?;
    let status_json: serde_json::Value = serde_json::from_slice(&status.stdout)?;
    assert!(
        status_json["pid"].as_u64().unwrap_or(0) > 0,
        "{status_json}"
    );
    let _ = Command::new(env!("CARGO_BIN_EXE_qz"))
        .args(["down", "--home", home.to_str().ok_or("home")?])
        .output();
    let _ = fs::remove_dir_all(&root);
    Ok(())
}
