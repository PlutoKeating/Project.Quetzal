#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

//! 真实的 Windows 计划任务用例：注册、查询、删除一个临时任务。
//! 默认忽略；CI 的 `windows-rust` 任务以 `cargo test -p quetzalcoatl-install -- --ignored windows_task` 运行。

use std::path::Path;
use std::process::Command;

use quetzalcoatl_install::{register_logon_task, remove_logon_task};

#[test]
#[ignore = "需要 Windows 计划任务服务；CI 以 --ignored windows_task 运行"]
fn windows_task_register_query_remove() {
    if !cfg!(windows) {
        // 非 Windows 上没有 schtasks；这里只确认非 Windows 的桩返回 Unsupported。
        assert_eq!(
            register_logon_task("QuetzalcoatlInstallProbe", Path::new("/bin/true"), &[]),
            Err(quetzalcoatl_install::InstallError::Unsupported)
        );
        return;
    }

    let name = format!("QuetzalcoatlInstallTest-{}", std::process::id());
    let comspec =
        std::env::var("COMSPEC").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".to_owned());
    let exe = Path::new(&comspec);

    register_logon_task(&name, exe, &["/c", "exit", "0"]).expect("注册计划任务");

    let query = Command::new("schtasks")
        .args(["/Query", "/TN", &name])
        .output()
        .expect("运行 schtasks /Query");
    assert!(query.status.success(), "注册后应能查询到任务");

    remove_logon_task(&name).expect("删除计划任务");

    let after = Command::new("schtasks")
        .args(["/Query", "/TN", &name])
        .output()
        .expect("运行 schtasks /Query");
    assert!(!after.status.success(), "删除后不应再能查询到任务");

    // 删除不存在的任务必须是幂等的（卸载可以重复执行）。
    remove_logon_task(&name).expect("重复删除应当成功");
}
