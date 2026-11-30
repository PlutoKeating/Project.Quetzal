//! Windows 登录自启任务。
//!
//! 守护进程用“登录触发、当前用户、有限权限”的计划任务托管，而不是 Windows 服务：
//! 服务运行在 Session 0，无法与用户会话交互，也不对应当前用户的 HKCU 与 `%LOCALAPPDATA%`。
//! 非 Windows 平台返回 [`InstallError::Unsupported`]，Linux 由 `install.sh` 写 systemd user unit。

use std::path::Path;

use crate::InstallError;

/// 注册登录时启动的计划任务；同名任务已存在时覆盖。
///
/// # Errors
/// 非 Windows 返回 [`InstallError::Unsupported`]；`schtasks` 启动失败或返回非零时返回
/// [`InstallError::Io`]。
pub fn register_logon_task(name: &str, exe: &Path, args: &[&str]) -> Result<(), InstallError> {
    #[cfg(windows)]
    {
        let runner = task_run_command(exe, args);
        let status = std::process::Command::new("schtasks")
            .args([
                "/Create", "/SC", "ONLOGON", "/TN", name, "/TR", &runner, "/RL", "LIMITED", "/F",
            ])
            .status()
            .map_err(|e| InstallError::Io(format!("无法运行 schtasks: {e}")))?;
        if status.success() {
            return Ok(());
        }
        Err(InstallError::Io(format!("schtasks /Create 返回 {status}")))
    }
    #[cfg(not(windows))]
    {
        let _ = (name, exe, args);
        Err(InstallError::Unsupported)
    }
}

/// 删除计划任务；任务本就不存在时视为成功，保证卸载可以重复执行。
///
/// # Errors
/// 非 Windows 返回 [`InstallError::Unsupported`]；仅在无法启动 `schtasks` 时返回错误。
pub fn remove_logon_task(name: &str) -> Result<(), InstallError> {
    #[cfg(windows)]
    {
        std::process::Command::new("schtasks")
            .args(["/Delete", "/TN", name, "/F"])
            .status()
            .map_err(|e| InstallError::Io(format!("无法运行 schtasks: {e}")))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Err(InstallError::Unsupported)
    }
}

/// 计划任务的 `/TR` 参数：可执行文件与参数拼成一条命令行，含空格的路径加引号。
#[cfg(windows)]
fn task_run_command(exe: &Path, args: &[&str]) -> String {
    let mut command = quote_for_task(&exe.display().to_string());
    for arg in args {
        command.push(' ');
        command.push_str(&quote_for_task(arg));
    }
    command
}

#[cfg(windows)]
fn quote_for_task(value: &str) -> String {
    if value.contains([' ', '\t']) && !value.contains('"') {
        format!("\"{value}\"")
    } else {
        value.to_owned()
    }
}
