//! SayIt 对外只读接口 v1 的客户端：按修订号增量取记录、上报游标。
//!
//! 只读；全部接口里唯一的写是上报游标，不写任何内容。

use quetzalcoatl_crypto::hex_encode;
use quetzalcoatl_types::{QuetzalcoatlError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::endpoint::build_rustls_client_config;

/// 官方 SayIt 的地址。
pub const SAYIT_BASE_URL: &str = "https://sayit.plutokeating.beer";

/// 单份快照的硬上限。超过就报错，绝不截断。
pub const SNAPSHOT_MAX_BYTES: usize = 32 * 1024 * 1024;

/// 变更流一页（`GET /v1/changes`）。`next` 是下一次请求用的 `after`，不要用最后一条的 `rev`。
///
/// `next` 与 `head_rev` 是分页控制字段：契约要求每个 200 响应都带它们。缺任意一个都按
/// 协议错误处理，避免把“没拿到 head”误当成“已经到 head”而提前清理或推进游标。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayItChangesPage {
    #[serde(default)]
    pub changes: Vec<SayItChange>,
    pub next: u64,
    pub head_rev: u64,
}

/// 一条变更。不认识的 `op` 落到 `Unknown`，消费方跳过。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SayItChange {
    Sealed {
        rev: u64,
        user_hash: String,
        slice_id: String,
        session_id: String,
        snapshot_sha256: String,
        compiled_at: u64,
    },
    Edited {
        rev: u64,
        user_hash: String,
        slice_id: String,
        session_id: String,
        snapshot_sha256: String,
        compiled_at: u64,
    },
    Deleted {
        rev: u64,
        user_hash: String,
        slice_id: String,
        session_id: String,
    },
    VocabPut {
        rev: u64,
        term: String,
        aliases: Vec<String>,
        source: String,
    },
    VocabDeleted {
        rev: u64,
        term: String,
    },
    #[serde(other)]
    Unknown,
}

/// 变更流与快照读取的错误。非 `410 cursor_too_old` 仍走既有 `QuetzalcoatlError` 体系。
#[derive(Debug)]
pub enum SayItReadError {
    CursorTooOld,
    SnapshotNotFound,
    SnapshotTooLarge { bytes: usize, limit: usize },
    Other(QuetzalcoatlError),
}

impl std::fmt::Display for SayItReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CursorTooOld => f.write_str(
                "SayIt 变更流游标早于已清理位置（cursor_too_old）：从 after=0 重新拉一遍当前全量",
            ),
            Self::SnapshotNotFound => f.write_str(
                "SayIt 快照不存在（可能已被新版取代或不在令牌范围内）：继续读变更流，稍后可重试",
            ),
            Self::SnapshotTooLarge { bytes, limit } => write!(
                f,
                "SayIt 快照超过 {limit} 字节上限（实际 {bytes} 字节，不截断）"
            ),
            Self::Other(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SayItReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Other(e) => Some(e),
            _ => None,
        }
    }
}

impl From<SayItReadError> for QuetzalcoatlError {
    fn from(error: SayItReadError) -> Self {
        match error {
            SayItReadError::Other(e) => e,
            other => Self::StorageError {
                detail: other.to_string(),
            },
        }
    }
}

/// 校验快照字节的 sha256。接受大小写十六进制，不接受长度或内容不符。
pub fn verify_snapshot_sha256(expected: &str, bytes: &[u8]) -> Result<()> {
    let expected = expected.trim();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(QuetzalcoatlError::IntegrityViolation {
            detail: format!("快照 sha256 不是 64 位十六进制（长度 {}）", expected.len()),
        });
    }
    let actual = hex_encode(&Sha256::digest(bytes));
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(QuetzalcoatlError::IntegrityViolation {
            detail: format!("快照字节的 sha256 与地址不符（期望 {expected}，实际 {actual}）"),
        })
    }
}

/// 变更流一页的 JSON 上限与快照上限同量级；正常一页远小于它。
const CHANGES_MAX_BYTES: usize = SNAPSHOT_MAX_BYTES;

struct HttpBytes {
    status: u16,
    body: Vec<u8>,
}

enum GetBytesFailure {
    TooLarge { bytes: usize, limit: usize },
    Other(QuetzalcoatlError),
}

fn error_code(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|code| code.as_str())
                .map(str::to_owned)
        })
}

fn status_detail(status: u16, body: &[u8]) -> String {
    match error_code(body) {
        Some(code) => format!("{status} {code}"),
        None => format!("{status}"),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayItAccount {
    #[serde(default)]
    pub user_hash: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub head_rev: u64,
}

/// 一条记录（或它的删除标记）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayItRecord {
    pub id: String,
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub title: Option<String>,
    /// 采集时刻：SayIt 给的是毫秒时间戳（Markdown 头里才是 ISO 字符串），两种都收。
    #[serde(default)]
    pub captured_at: Option<serde_json::Value>,
    #[serde(default)]
    pub markdown: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayItRecordPage {
    #[serde(default)]
    pub records: Vec<SayItRecord>,
    #[serde(default)]
    pub next: u64,
    #[serde(default)]
    pub more: bool,
    #[serde(default)]
    pub head_rev: u64,
}

pub struct SayItClient {
    http: reqwest::Client,
    base_url: String,
    token: String,
}

fn net(what: &str, e: impl std::fmt::Display) -> QuetzalcoatlError {
    QuetzalcoatlError::StorageError {
        detail: format!("SayIt {what} 失败: {e}"),
    }
}

impl SayItClient {
    pub fn new(base_url: &str, token: &str) -> Result<Self> {
        let tls = build_rustls_client_config(&[])?;
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| net("客户端初始化", e))?;
        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
            token: token.trim().to_owned(),
        })
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T> {
        let resp = self
            .http
            .get(format!("{}{path}", self.base_url))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| net("请求", e))?;
        let status = resp.status();
        let body = resp.bytes().await.map_err(|e| net("读取应答", e))?;
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(QuetzalcoatlError::CredentialRejected {
                detail: String::from("SayIt 不认这个令牌（可能已吊销）：在 SayIt 里重新创建一个。"),
            });
        }
        if !status.is_success() {
            return Err(net(
                "请求",
                format!("{status} {}", String::from_utf8_lossy(&body)),
            ));
        }
        serde_json::from_slice(&body).map_err(|e| net("解析应答", e))
    }

    /// 取原始字节：先看 `content-length`，再按实际读到的长度查上限。超过直接报错，不截断。
    async fn get_bytes(
        &self,
        path: &str,
        max_bytes: usize,
    ) -> std::result::Result<HttpBytes, GetBytesFailure> {
        let mut resp = self
            .http
            .get(format!("{}{path}", self.base_url))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| GetBytesFailure::Other(net("请求", e)))?;
        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(GetBytesFailure::Other(
                QuetzalcoatlError::CredentialRejected {
                    detail: String::from(
                        "SayIt 不认这个令牌（可能已吊销）：在 SayIt 里重新创建一个。",
                    ),
                },
            ));
        }
        if let Some(declared) = resp.content_length()
            && declared > max_bytes as u64
        {
            return Err(GetBytesFailure::TooLarge {
                bytes: usize::try_from(declared).unwrap_or(usize::MAX),
                limit: max_bytes,
            });
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| GetBytesFailure::Other(net("读取应答", e)))?
        {
            let next = body.len().saturating_add(chunk.len());
            if next > max_bytes {
                return Err(GetBytesFailure::TooLarge {
                    bytes: next,
                    limit: max_bytes,
                });
            }
            body.extend_from_slice(&chunk);
        }
        Ok(HttpBytes { status, body })
    }

    /// 按 `rev` 增量取变更。`next` 是下一次的 `after`。
    pub async fn changes(
        &self,
        after: u64,
        limit: u32,
    ) -> std::result::Result<SayItChangesPage, SayItReadError> {
        let path = format!("/v1/changes?after={after}&limit={limit}");
        let raw = match self.get_bytes(&path, CHANGES_MAX_BYTES).await {
            Ok(raw) => raw,
            Err(GetBytesFailure::TooLarge { bytes, limit }) => {
                return Err(SayItReadError::Other(QuetzalcoatlError::StorageError {
                    detail: format!(
                        "SayIt 变更流响应超过 {limit} 字节上限（实际 {bytes}，不截断）"
                    ),
                }));
            }
            Err(GetBytesFailure::Other(e)) => return Err(SayItReadError::Other(e)),
        };
        if raw.status == 410 {
            if error_code(&raw.body).as_deref() == Some("cursor_too_old") {
                return Err(SayItReadError::CursorTooOld);
            }
            return Err(SayItReadError::Other(net(
                "变更流",
                status_detail(raw.status, &raw.body),
            )));
        }
        if raw.status != 200 {
            return Err(SayItReadError::Other(net(
                "变更流",
                status_detail(raw.status, &raw.body),
            )));
        }
        serde_json::from_slice(&raw.body).map_err(|e| SayItReadError::Other(net("解析变更流", e)))
    }

    /// 取快照原始字节；成功后逐字节校验地址里的 sha256。
    pub async fn snapshot(&self, sha: &str) -> std::result::Result<Vec<u8>, SayItReadError> {
        let path = format!("/v1/snapshots/{sha}");
        let raw = match self.get_bytes(&path, SNAPSHOT_MAX_BYTES).await {
            Ok(raw) => raw,
            Err(GetBytesFailure::TooLarge { bytes, limit }) => {
                return Err(SayItReadError::SnapshotTooLarge { bytes, limit });
            }
            Err(GetBytesFailure::Other(e)) => return Err(SayItReadError::Other(e)),
        };
        if raw.status == 404 {
            return Err(SayItReadError::SnapshotNotFound);
        }
        if raw.status != 200 {
            return Err(SayItReadError::Other(net(
                "快照",
                status_detail(raw.status, &raw.body),
            )));
        }
        verify_snapshot_sha256(sha, &raw.body).map_err(SayItReadError::Other)?;
        Ok(raw.body)
    }

    pub async fn me(&self) -> Result<SayItAccount> {
        self.get_json("/v1/me").await
    }

    pub async fn records(&self, after: u64, limit: u32) -> Result<SayItRecordPage> {
        self.get_json(&format!("/v1/records?after={after}&limit={limit}"))
            .await
    }

    /// 已经合并并落盘之后才调用。
    pub async fn put_cursor(&self, consumer_id: &str, rev: u64) -> Result<()> {
        let resp = self
            .http
            .put(format!(
                "{}/v1/consumers/{consumer_id}/cursor",
                self.base_url
            ))
            .bearer_auth(&self.token)
            .json(&serde_json::json!({ "rev": rev }))
            .send()
            .await
            .map_err(|e| net("上报游标", e))?;
        if !resp.status().is_success() {
            return Err(net("上报游标", resp.status()));
        }
        Ok(())
    }
}
