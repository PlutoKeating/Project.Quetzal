#![forbid(unsafe_code)]
//! Quetzalcoatl 安装核心。
//!
//! 被两个入口调用：Windows 的 Velopack `Setup.exe` 首启与 dsh 适配包的首启引导。
//! 职责只有四件事：用内置发布公钥验签 `SHA256SUMS`、按镜像顺序下载并逐个核对摘要、
//! 读写安装回执 `receipt.json`、登记 Windows 自启任务。布局函数给出两个平台的目录约定。

mod autostart;
mod fetch;
mod layout;
mod manifest;
mod receipt;
mod systemd;

use std::fmt;

pub use autostart::{register_logon_task, remove_logon_task};
pub use fetch::{download_verified, fetch_first_verified};
pub use layout::{Layout, linux_layout, windows_layout};
pub use manifest::{Manifest, ManifestEntry, verify_file, verify_manifest, verify_manifest_for};
pub use receipt::{Entry, Receipt, read_receipt, write_receipt};
pub use systemd::{
    install_linux_user_services, remove_linux_user_services, write_linux_user_units,
};

/// 发布签名公钥（Ed25519 原始 32 字节）。与 `scripts/install.sh` 中 `RELEASE_PUBKEY`
/// 的 base64url 解码结果逐字节相同；测试 `release_pubkey_matches_install_script` 比对两处。
pub const RELEASE_PUBKEY_RAW: [u8; 32] = [
    0x41, 0xb5, 0x8b, 0xcc, 0x2d, 0x72, 0x84, 0xe5, 0xab, 0xa0, 0xb4, 0xc7, 0xb4, 0x78, 0x80, 0x02,
    0xf5, 0x56, 0xab, 0x55, 0x2d, 0x58, 0x38, 0x90, 0x3f, 0xef, 0x83, 0xf7, 0x01, 0xda, 0x2d, 0x4f,
];

/// 安装核心的错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    /// `SHA256SUMS` 的签名不是由发布公钥对该内容给出的（或签名本身无法解码）。
    Signature,
    /// 文件摘要与清单不符。`name` 为资产文件名。
    Digest { name: String },
    /// 文件系统、网络或外部命令失败。
    Io(String),
    /// 当前平台不支持该操作（例如非 Windows 上登记计划任务）。
    Unsupported,
    /// 清单内容格式不合法（签名已通过之后才会报告）。
    Manifest(String),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signature => write!(f, "SHA256SUMS 签名校验失败"),
            Self::Digest { name } => write!(f, "{name} 的 SHA-256 与签名清单不符"),
            Self::Io(detail) => write!(f, "安装 I/O 失败: {detail}"),
            Self::Unsupported => write!(f, "当前平台不支持该安装操作"),
            Self::Manifest(detail) => write!(f, "签名清单格式错误: {detail}"),
        }
    }
}

impl std::error::Error for InstallError {}
