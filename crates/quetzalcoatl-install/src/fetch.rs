//! 按镜像顺序获取资产，且只接受通过 SHA-256 核对的字节。
//!
//! 顺序由调用方给出（安装器约定为 GitHub Release，再镜像站）。任何一个源的传输错误或摘要不符
//! 都只会切换到下一个源；所有源都失败时目标路径不会出现未校验的文件，临时文件也会被清理。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::InstallError;
use crate::manifest::file_sha256;
use sha2::{Digest, Sha256};

/// 依次调用 `get` 取得每个 URL 的字节，写入临时文件并核对摘要；第一个通过核对的源被原子地移动到 `dest`。
///
/// 返回通过核对的 URL。`get` 的错误与摘要不符一样只触发切换到下一个源。
/// 只有本地写盘失败（例如磁盘满）会立即返回，因为换镜像无法解决它。
///
/// # Errors
/// `urls` 为空返回 [`InstallError::Io`]；所有源都失败时返回最后一次失败的原因。
pub fn fetch_first_verified(
    urls: &[String],
    dest: &Path,
    expected_sha256: &str,
    get: &mut dyn FnMut(&str) -> Result<Vec<u8>, InstallError>,
) -> Result<String, InstallError> {
    if urls.is_empty() {
        return Err(InstallError::Io("没有可用的下载源".to_owned()));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| InstallError::Io(format!("{}: {e}", parent.display())))?;
    }
    let partial = partial_path(dest);
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dest.display().to_string());

    let mut last: Option<InstallError> = None;
    for url in urls {
        let bytes = match get(url) {
            Ok(bytes) => bytes,
            Err(e) => {
                last = Some(e);
                continue;
            }
        };
        if let Err(e) = fs::write(&partial, &bytes) {
            let _ = fs::remove_file(&partial);
            return Err(InstallError::Io(format!("{}: {e}", partial.display())));
        }
        match file_sha256(&partial) {
            Ok(got) if got.eq_ignore_ascii_case(expected_sha256) => {
                if let Err(e) = fs::rename(&partial, dest) {
                    let _ = fs::remove_file(&partial);
                    return Err(InstallError::Io(format!("{}: {e}", dest.display())));
                }
                return Ok(url.clone());
            }
            Ok(_) => {
                let _ = fs::remove_file(&partial);
                last = Some(InstallError::Digest { name: name.clone() });
            }
            Err(e) => {
                let _ = fs::remove_file(&partial);
                last = Some(e);
            }
        }
    }
    Err(last.unwrap_or_else(|| InstallError::Io("没有可用的下载源".to_owned())))
}

/// 单个资产允许的最大字节数。发布资产都在几十 MB 量级；超过这个上限说明对方在灌数据。
pub const MAX_ASSET_BYTES: u64 = 512 * 1024 * 1024;

/// 通过 HTTPS（系统证书）按镜像顺序下载并校验，是 [`fetch_first_verified`] 的生产实现。
///
/// 与 [`fetch_first_verified`] 不同，这里边下边写边算摘要：不会把整个资产读进内存，
/// 也不会在核对之前把未验证的字节写到最终路径。仅接受 `https://`。
///
/// # Errors
/// 所有源都失败时返回最后一次失败的原因；本地写盘失败（如磁盘满）立即返回。
pub fn download_verified(
    urls: &[String],
    dest: &Path,
    expected_sha256: &str,
) -> Result<String, InstallError> {
    if urls.is_empty() {
        return Err(InstallError::Io("没有可用的下载源".to_owned()));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| InstallError::Io(format!("{}: {e}", parent.display())))?;
    }
    let client = http_client()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| InstallError::Io(format!("无法启动下载运行时: {e}")))?;
    let partial = partial_path(dest);
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dest.display().to_string());

    let mut last: Option<InstallError> = None;
    for url in urls {
        if !url.starts_with("https://") {
            last = Some(InstallError::Io(format!("{url}: 只接受 https 下载源")));
            continue;
        }
        let _ = fs::remove_file(&partial);
        match runtime.block_on(http_download(&client, url, &partial, expected_sha256)) {
            Ok(()) => {
                if let Err(e) = fs::rename(&partial, dest) {
                    let _ = fs::remove_file(&partial);
                    return Err(InstallError::Io(format!("{}: {e}", dest.display())));
                }
                return Ok(url.clone());
            }
            Err(e) => {
                let _ = fs::remove_file(&partial);
                last = Some(match e {
                    InstallError::Digest { .. } => InstallError::Digest { name: name.clone() },
                    other => other,
                });
            }
        }
    }
    Err(last.unwrap_or_else(|| InstallError::Io("没有可用的下载源".to_owned())))
}

fn partial_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".partial");
    PathBuf::from(name)
}

fn http_client() -> Result<reqwest::Client, InstallError> {
    let mut roots = rustls::RootCertStore::empty();
    for cert in rustls_native_certs::load_native_certs().certs {
        let _ = roots.add(cert);
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| InstallError::Io(format!("TLS 协议版本配置失败: {e}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        // 只跟随 https 的有限跳转；GitHub Release 会用一次跳转到对象存储。
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 || attempt.url().scheme() != "https" {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| InstallError::Io(format!("无法构造 HTTP 客户端: {e}")))
}

async fn http_download(
    client: &reqwest::Client,
    url: &str,
    partial: &Path,
    expected_sha256: &str,
) -> Result<(), InstallError> {
    use std::io::Write as _;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| InstallError::Io(format!("{url}: {e}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(InstallError::Io(format!("{url}: HTTP {status}")));
    }
    if let Some(len) = resp.content_length()
        && len > MAX_ASSET_BYTES
    {
        return Err(InstallError::Io(format!(
            "{url}: 内容长度 {len} 超过上限 {MAX_ASSET_BYTES}"
        )));
    }
    let mut file = fs::File::create(partial)
        .map_err(|e| InstallError::Io(format!("{}: {e}", partial.display())))?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut resp = resp;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| InstallError::Io(format!("{url}: {e}")))?
    {
        total = total.saturating_add(chunk.len() as u64);
        if total > MAX_ASSET_BYTES {
            return Err(InstallError::Io(format!(
                "{url}: 内容超过上限 {MAX_ASSET_BYTES}"
            )));
        }
        file.write_all(&chunk)
            .map_err(|e| InstallError::Io(format!("{}: {e}", partial.display())))?;
        hasher.update(&chunk);
    }
    file.sync_all()
        .map_err(|e| InstallError::Io(format!("{}: {e}", partial.display())))?;
    let got: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !got.eq_ignore_ascii_case(expected_sha256) {
        return Err(InstallError::Digest {
            name: url.to_owned(),
        });
    }
    Ok(())
}
