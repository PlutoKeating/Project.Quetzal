use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 托盘能执行的全部动作。退出只结束托盘进程，守护进程保持原状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenGovernance,
    StartDaemon,
    StopDaemon,
    #[allow(dead_code)]
    QuitTray,
}

pub const DISPLAY_NAME: &str = "GleanIt";

pub fn status_text(online: bool) -> String {
    if online {
        format!("{DISPLAY_NAME} · 守护进程正在运行")
    } else {
        format!("{DISPLAY_NAME} · 守护进程未运行")
    }
}

/// 托盘和 `qz` 同目录：安装后的 `current/bin` 或 Velopack 的 `current`。
pub fn sibling_qz() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法确定托盘路径: {e}"))?;
    let dir = exe.parent().ok_or_else(|| String::from("托盘没有父目录"))?;
    Ok(dir.join(if cfg!(windows) { "qz.exe" } else { "qz" }))
}

pub fn run_qz(qz: &Path, args: &[&str]) -> Result<(), String> {
    let mut command = Command::new(qz);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let status = command
        .status()
        .map_err(|e| format!("无法运行 {}: {e}", qz.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} 返回 {status}", qz.display()))
    }
}

pub fn perform(action: TrayAction, qz: &Path) -> Result<(), String> {
    match action {
        TrayAction::OpenGovernance => run_qz(qz, &["open"]),
        TrayAction::StartDaemon => run_qz(qz, &["up"]),
        TrayAction::StopDaemon => run_qz(qz, &["down"]),
        TrayAction::QuitTray => Ok(()),
    }
}

pub fn daemon_online(qz: &Path) -> bool {
    let mut command = Command::new(qz);
    command
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(output) = command.output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    serde_json::from_slice::<serde_json::Value>(&output.stdout)
        .ok()
        .and_then(|value| value.get("pid").and_then(serde_json::Value::as_u64))
        .is_some_and(|pid| pid > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_explicit_in_both_states() {
        assert!(status_text(true).contains("正在运行"));
        assert!(status_text(false).contains("未运行"));
    }

    #[test]
    fn quitting_the_tray_never_touches_the_daemon() {
        let missing = Path::new("/definitely/not/qz");
        assert_eq!(perform(TrayAction::QuitTray, missing), Ok(()));
    }

    #[test]
    fn a_missing_qz_is_an_error_not_a_fake_success() {
        let missing = Path::new("/definitely/not/qz");
        assert!(perform(TrayAction::StartDaemon, missing).is_err());
        assert!(!daemon_online(missing));
    }
}
