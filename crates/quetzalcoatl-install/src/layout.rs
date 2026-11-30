//! 平台目录布局。
//!
//! 程序目录会被升级整体替换，数据目录保存用户的海；两者必须分开，卸载程序不得删除数据。
//! 回执统一放在数据目录的 `install/receipt.json`，这样程序目录换版本后回执仍在。

use std::path::{Path, PathBuf};

/// 一次安装涉及的三个路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// 程序目录：可被升级整体替换。
    pub program_root: PathBuf,
    /// 数据目录：即 `QUETZALCOATL_HOME`。
    pub data_root: PathBuf,
    /// 安装回执的完整路径。
    pub receipt_path: PathBuf,
}

impl Layout {
    fn new(program_root: PathBuf, data_root: PathBuf) -> Self {
        let receipt_path = data_root.join("install").join("receipt.json");
        Self {
            program_root,
            data_root,
            receipt_path,
        }
    }
}

/// Windows 布局：程序 `%LOCALAPPDATA%\Quetzalcoatl.App`，数据 `%LOCALAPPDATA%\Quetzalcoatl`。
///
/// `local_app_data` 由调用方给出，便于测试与在非 Windows 上验证约定。
#[must_use]
pub fn windows_layout(local_app_data: &Path) -> Layout {
    Layout::new(
        local_app_data.join("Quetzalcoatl.App"),
        local_app_data.join("Quetzalcoatl"),
    )
}

/// Linux 布局：程序在 `$HOME/.local/bin`，数据在 `$HOME/.quetzalcoatl`。
///
/// 只把 `bin` 当作可整体替换的程序目录；`$HOME/.local` 还放着其它应用的 `share` 与 `bin`，
/// 绝不能因升级被整体清空。这与 `scripts/install.sh` 只替换 `$PREFIX/bin` 的行为一致。
#[must_use]
pub fn linux_layout(home: &Path) -> Layout {
    Layout::new(home.join(".local").join("bin"), home.join(".quetzalcoatl"))
}
