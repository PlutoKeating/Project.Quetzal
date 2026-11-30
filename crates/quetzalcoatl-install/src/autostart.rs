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
        let runner = task_run_command(exe, args)?;
        let output = std::process::Command::new("schtasks")
            .args([
                "/Create", "/SC", "ONLOGON", "/TN", name, "/TR", &runner, "/RL", "LIMITED", "/F",
            ])
            .output()
            .map_err(|e| InstallError::Io(format!("无法运行 schtasks: {e}")))?;
        if output.status.success() {
            return Ok(());
        }
        Err(InstallError::Io(format!(
            "schtasks /Create 返回 {}：{}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )))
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
        let output = std::process::Command::new("schtasks")
            .args(["/Delete", "/TN", name, "/F"])
            .output()
            .map_err(|e| InstallError::Io(format!("无法运行 schtasks: {e}")))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        // 任务本就不存在时视为成功，卸载可以重复执行；其它错误必须暴露，
        // 否则会留下一个指向已删除 exe 的登录任务。
        let missing = stderr.contains("cannot find")
            || stderr.contains("找不到")
            || stderr.contains("does not exist");
        if missing {
            return Ok(());
        }
        Err(InstallError::Io(format!(
            "schtasks /Delete 返回 {}：{}",
            output.status,
            stderr.trim()
        )))
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Err(InstallError::Unsupported)
    }
}

/// 计划任务的 `/TR` 参数：可执行文件与参数拼成一条命令行，含空格的路径加引号。
#[cfg(windows)]
fn task_run_command(exe: &Path, args: &[&str]) -> Result<String, InstallError> {
    let exe = exe
        .to_str()
        .ok_or_else(|| InstallError::Io("程序路径不是合法 UTF-8".to_owned()))?;
    let mut command = quote_for_task(exe)?;
    for arg in args {
        command.push(' ');
        command.push_str(&quote_for_task(arg)?);
    }
    Ok(command)
}

/// `schtasks /TR` 只接受一条命令行字符串。这里不接受引号与控制字符，
/// 并始终加引号，避免含空格或尾部反斜杠的路径被拆开。
#[cfg(windows)]
fn quote_for_task(value: &str) -> Result<String, InstallError> {
    if value.is_empty() {
        return Err(InstallError::Io("计划任务参数不能为空".to_owned()));
    }
    if value.contains('"') || value.chars().any(char::is_control) {
        return Err(InstallError::Io(format!("计划任务参数含非法字符: {value}")));
    }
    let mut escaped = value.replace('\\', "\\\\");
    // 去掉多余的双写：只对结尾的反斜杠做转义，中间的保留原样。
    escaped = value.to_owned();
    if escaped.ends_with('\\') {
        escaped.push('\\');
    }
    Ok(format!("\"{escaped}\""))
}
