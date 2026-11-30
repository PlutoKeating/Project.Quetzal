//! `SHA256SUMS` 的解析与 Ed25519 验签，以及单文件摘要核对。
//!
//! 清单格式与 `scripts/gen-sums.sh` 一致：每个资产一行 `<sha256>  <文件名>`（两个空格），
//! 末行 `commit <40 位提交> <tag>`。签名是对清单原始字节的 Ed25519 签名（标准 base64 文本）。
//! 只有签名通过后才解析内容；解析失败不会回退为“未签名也可用”。

use std::fs::File;
use std::io::Read;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::InstallError;

const ASSET_PREFIX: &str = "quetzalcoatl-";

/// 已验签的发布清单。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// 版本号（tag 去掉前导 `v`），例如 `2.1.0`。
    pub version: String,
    /// 发布标签，例如 `v2.1.0`。
    pub tag: String,
    /// 40 位小写十六进制的源码提交。
    pub commit: String,
    /// 资产清单，保持文件中的顺序。
    pub entries: Vec<ManifestEntry>,
}

/// 清单中的一个资产。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    /// 64 位小写十六进制 SHA-256。
    pub sha256: String,
    /// 资产文件名（以 `quetzalcoatl-` 开头，不含路径分隔符）。
    pub name: String,
}

/// 用发布公钥验证 `SHA256SUMS` 的签名，通过后解析为 [`Manifest`]。
///
/// `sig_base64` 为 `SHA256SUMS.sig` 的内容（标准 base64，允许首尾空白）。
/// 使用 `verify_strict`，拒绝小阶点与非规范签名。
///
/// # Errors
/// 签名不可解码或不通过返回 [`InstallError::Signature`]；签名通过但内容格式不合法返回
/// [`InstallError::Manifest`]。
pub fn verify_manifest(
    sums: &[u8],
    sig_base64: &str,
    pubkey: &[u8; 32],
) -> Result<Manifest, InstallError> {
    verify_manifest_for(sums, sig_base64, pubkey, None)
}

/// 与 [`verify_manifest`] 相同，并额外要求清单的 tag 等于 `expected_tag`。
///
/// 两个入口都必须用这个函数：只验签不核对 tag 时，被攻破的镜像可以把一份**旧的**
/// 合法签名清单回放给你，形成降级安装。
///
/// # Errors
/// 除 [`verify_manifest`] 的错误外，tag 不符返回 [`InstallError::Manifest`]。
pub fn verify_manifest_for(
    sums: &[u8],
    sig_base64: &str,
    pubkey: &[u8; 32],
    expected_tag: Option<&str>,
) -> Result<Manifest, InstallError> {
    let key = VerifyingKey::from_bytes(pubkey).map_err(|_| InstallError::Signature)?;
    let sig_bytes = STANDARD
        .decode(sig_base64.trim())
        .map_err(|_| InstallError::Signature)?;
    let sig = Signature::from_slice(&sig_bytes).map_err(|_| InstallError::Signature)?;
    key.verify_strict(sums, &sig)
        .map_err(|_| InstallError::Signature)?;
    let manifest = parse_manifest(sums)?;
    if let Some(expected) = expected_tag
        && manifest.tag != expected
    {
        return Err(manifest_err("清单的 tag 与本次要安装的版本不符"));
    }
    Ok(manifest)
}

fn parse_manifest(sums: &[u8]) -> Result<Manifest, InstallError> {
    let text = std::str::from_utf8(sums)
        .map_err(|_| InstallError::Manifest("清单不是 UTF-8".to_owned()))?;

    let mut entries: Vec<ManifestEntry> = Vec::new();
    let mut commit_line: Option<(String, String)> = None;
    let lines: Vec<&str> = text.lines().collect();

    for (idx, line) in lines.iter().enumerate() {
        if let Some(rest) = line.strip_prefix("commit ") {
            if commit_line.is_some() {
                return Err(manifest_err("出现多条 commit 行"));
            }
            if idx + 1 != lines.len() {
                return Err(manifest_err("commit 行必须位于末行"));
            }
            let mut parts = rest.split(' ');
            let (Some(commit), Some(tag), None) = (parts.next(), parts.next(), parts.next()) else {
                return Err(manifest_err("commit 行格式应为 `commit <sha> <tag>`"));
            };
            if !is_hex(commit, 40) {
                return Err(manifest_err("commit 不是 40 位小写十六进制"));
            }
            if !is_valid_tag(tag) {
                return Err(manifest_err("tag 形如 vX.Y.Z"));
            }
            commit_line = Some((commit.to_owned(), tag.to_owned()));
            continue;
        }

        let Some((digest, name)) = line.split_once("  ") else {
            return Err(manifest_err("资产行应为 `<sha256>  <文件名>`"));
        };
        if !is_hex(digest, 64) {
            return Err(manifest_err("SHA-256 不是 64 位小写十六进制"));
        }
        if !is_valid_asset_name(name) {
            return Err(manifest_err(
                "资产名必须以 quetzalcoatl- 开头且不含路径分隔符",
            ));
        }
        if entries.iter().any(|e| e.name == name) {
            return Err(manifest_err("资产名重复"));
        }
        entries.push(ManifestEntry {
            sha256: digest.to_owned(),
            name: name.to_owned(),
        });
    }

    let Some((commit, tag)) = commit_line else {
        return Err(manifest_err("缺少 commit 行"));
    };
    if entries.is_empty() {
        return Err(manifest_err("清单没有任何资产"));
    }
    let version = tag.trim_start_matches('v').to_owned();
    Ok(Manifest {
        version,
        tag,
        commit,
        entries,
    })
}

fn manifest_err(detail: &str) -> InstallError {
    InstallError::Manifest(detail.to_owned())
}

fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_valid_tag(tag: &str) -> bool {
    match tag.strip_prefix('v') {
        Some(rest) => {
            rest.starts_with(|c: char| c.is_ascii_digit())
                && rest.bytes().all(|b| {
                    b.is_ascii_digit() || b == b'.' || b == b'-' || b.is_ascii_alphabetic()
                })
        }
        None => false,
    }
}

fn is_valid_asset_name(name: &str) -> bool {
    // Windows 把 `:` 解释为 NTFS 数据流，尾部的点与空格会被静默忽略；
    // 这些名字在 Windows 上会与另一个名字指向同一文件，必须拒绝。
    let invalid_windows = name.contains(['<', '>', ':', '"', '|', '?', '*']);
    let trailing = name.ends_with(['.', ' ']);
    name.starts_with(ASSET_PREFIX)
        && name.len() > ASSET_PREFIX.len()
        && !name.contains(['/', '\\', '\0'])
        && !name.chars().any(char::is_control)
        && !invalid_windows
        && !trailing
        && name != ".."
}

/// 计算文件的 SHA-256 并与期望值比较（大小写不敏感）。
///
/// # Errors
/// 摘要不符返回 [`InstallError::Digest`]（`name` 为文件名）；无法读取返回 [`InstallError::Io`]。
pub fn verify_file(path: &Path, expected_sha256: &str) -> Result<(), InstallError> {
    let got = file_sha256(path)?;
    if got.eq_ignore_ascii_case(expected_sha256) {
        return Ok(());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    Err(InstallError::Digest { name })
}

pub(crate) fn file_sha256(path: &Path) -> Result<String, InstallError> {
    let mut file =
        File::open(path).map_err(|e| InstallError::Io(format!("{}: {e}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| InstallError::Io(format!("{}: {e}", path.display())))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
