//! 安装回执 `receipt.json`。
//!
//! 回执记录“这套安装是谁装的、装在哪儿、由哪个自启任务托管、接入了哪个 dsh profile”。
//! 两个入口（安装器、dsh 首启引导）都写同一份回执，测试据此判断磁盘结果是否一致。
//! 写入采用“临时文件 + 原子改名”，避免掉电或被杀进程留下半截 JSON。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::InstallError;

/// 安装由哪个入口发起。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entry {
    /// Windows Velopack `Setup.exe` 或 Linux `install.sh`。
    Installer,
    /// dsh 适配包首次启动时的后台引导。
    DshBootstrap,
    /// 先由安装器安装，随后在 dsh 中补挂适配包。
    Both,
}

/// 已落盘的安装回执。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// 安装的版本号，例如 `2.1.0`。
    pub version: String,
    /// 发起安装的入口。
    pub entry: Entry,
    /// 程序目录（Windows 为 `%LOCALAPPDATA%\Quetzalcoatl.App`）。
    pub install_root: PathBuf,
    /// 数据目录（即 `QUETZALCOATL_HOME`），与程序目录分开。
    pub data_root: PathBuf,
    /// 托管守护进程的自启任务名；Linux 上为 `None`。
    pub daemon_task: Option<String>,
    /// 适配包所在的 dsh profile；未接入时为 `None`。
    pub dsh_profile: Option<String>,
    /// 安装完成时刻，RFC 3339 文本。
    pub installed_at: String,
}

/// 原子地写入回执，父目录不存在时创建。
///
/// # Errors
/// 目录创建、临时文件写入或改名失败返回 [`InstallError::Io`]。
pub fn write_receipt(path: &Path, receipt: &Receipt) -> Result<(), InstallError> {
    let parent = path
        .parent()
        .ok_or_else(|| InstallError::Io(format!("{} 没有父目录", path.display())))?;
    fs::create_dir_all(parent)
        .map_err(|e| InstallError::Io(format!("{}: {e}", parent.display())))?;

    let body = serde_json::to_vec_pretty(receipt)
        .map_err(|e| InstallError::Io(format!("回执序列化失败: {e}")))?;
    let partial = partial_path(path);
    fs::write(&partial, &body)
        .map_err(|e| InstallError::Io(format!("{}: {e}", partial.display())))?;
    if let Err(e) = fs::rename(&partial, path) {
        let _ = fs::remove_file(&partial);
        return Err(InstallError::Io(format!("{}: {e}", path.display())));
    }
    Ok(())
}

/// 读取回执；文件不存在时返回 `Ok(None)`，损坏时返回错误而不是静默当作没装。
///
/// # Errors
/// 读取失败或内容不是合法回执返回 [`InstallError::Io`]。
pub fn read_receipt(path: &Path) -> Result<Option<Receipt>, InstallError> {
    let body = match fs::read(path) {
        Ok(body) => body,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(InstallError::Io(format!("{}: {e}", path.display()))),
    };
    let receipt = serde_json::from_slice(&body)
        .map_err(|e| InstallError::Io(format!("{} 不是合法回执: {e}", path.display())))?;
    Ok(Some(receipt))
}

fn partial_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".partial");
    PathBuf::from(name)
}
