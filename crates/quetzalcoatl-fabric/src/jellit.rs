//! Narrow HTTP surface of the JellIt edge behavior contract. No mutation or `/now` method.
use quetzalcoatl_types::{QuetzalcoatlError, Result};
use sha2::{Digest, Sha256};

const EDGE: &str = "https://jellit.plutokeating.beer/v1/behavior";
const MAX_BYTES: usize = 32 * 1024 * 1024;

pub struct BehaviorClient(reqwest::Client);

pub enum Reply {
    Json(Vec<u8>),
    AuthRequired,
    AccountGone,
    CursorGone,
    MissingReceipt,
}

fn failure(reason: &str) -> QuetzalcoatlError {
    QuetzalcoatlError::StorageError {
        detail: format!("JellIt: {reason}"),
    }
}

pub fn deletion_capability(verified_subject: &str) -> String {
    quetzalcoatl_crypto::hex_encode(&Sha256::digest(verified_subject.as_bytes()))
}

impl BehaviorClient {
    pub fn new() -> Result<Self> {
        Ok(Self(
            reqwest::Client::builder()
                .tls_backend_preconfigured(crate::endpoint::build_rustls_client_config(&[])?)
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .map_err(|_| failure("HTTP initialization failed"))?,
        ))
    }

    pub async fn snapshot(&self, token: &str) -> Result<Reply> {
        self.get("snapshot", Some(token)).await
    }

    pub async fn events(&self, token: &str, after: u64, limit: u64) -> Result<Reply> {
        self.get(&format!("events?after={after}&limit={limit}"), Some(token))
            .await
    }

    pub async fn deletion(&self, capability: &str) -> Result<Reply> {
        if capability.len() != 64 || !capability.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(failure("invalid deletion capability"));
        }
        self.get(&format!("deletion/{capability}"), None).await
    }

    async fn get(&self, path: &str, token: Option<&str>) -> Result<Reply> {
        let mut request = self.0.get(format!("{EDGE}/{path}"));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        // Never format request errors (URL can contain the deletion capability).
        let mut response = request.send().await.map_err(|_| failure("read failed"))?;
        let status = response.status().as_u16();
        match status {
            401 | 403 if token.is_some() => return Ok(Reply::AuthRequired),
            404 if token.is_none() => return Ok(Reply::MissingReceipt),
            200 | 410 => (),
            _ => return Err(failure(&format!("HTTP {status}"))),
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| failure("incomplete response"))?
        {
            if chunk.len() > MAX_BYTES - bytes.len() {
                return Err(failure("response too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        if status == 200 {
            return Ok(Reply::Json(bytes));
        }
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| failure("unknown 410"))?;
        match value.get("detail").and_then(|v| v.as_str()) {
            Some("cursor too old") if path.starts_with("events?") => Ok(Reply::CursorGone),
            Some("account deleted") if token.is_some() => Ok(Reply::AccountGone),
            _ => Err(failure("unknown 410")),
        }
    }
}
