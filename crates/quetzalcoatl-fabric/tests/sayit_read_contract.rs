#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! SayIt 只读接口 v1 的变更流与快照字节契约：
//! 五类变更与未知 op 的解码、410 游标过旧、401/403、快照原始字节与 sha 校验、
//! 32 MiB 硬上限（不截断）以及快照 404 的可重试性。

use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use quetzalcoatl_fabric::sayit::{
    SNAPSHOT_MAX_BYTES, SayItChange, SayItChangesPage, SayItClient, SayItReadError,
    verify_snapshot_sha256,
};
use quetzalcoatl_types::QuetzalcoatlError;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

type TestResult = std::result::Result<(), Box<dyn Error + Send + Sync>>;

const TOKEN: &str = "sayit_pat_test";

struct MockResponse {
    status: u16,
    body: Vec<u8>,
    declared_length: Option<usize>,
    chunked: bool,
}

impl MockResponse {
    fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            body: body.as_bytes().to_vec(),
            declared_length: None,
            chunked: false,
        }
    }

    fn raw(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            body,
            declared_length: None,
            chunked: false,
        }
    }

    fn declared_length(mut self, length: usize) -> Self {
        self.declared_length = Some(length);
        self
    }

    fn chunked(mut self) -> Self {
        self.chunked = true;
        self
    }
}

type Handler = Arc<dyn Fn(&str) -> MockResponse + Send + Sync + 'static>;

async fn start_mock(handler: Handler) -> std::io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                let _ = serve_conn(stream, handler).await;
            });
        }
    });
    Ok(format!("http://{addr}"))
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        410 => "Gone",
        _ => "OK",
    }
}

async fn serve_conn(mut stream: TcpStream, handler: Handler) -> std::io::Result<()> {
    let mut head = Vec::new();
    let mut buf = [0_u8; 1024];
    loop {
        let n = stream.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        head.extend_from_slice(&buf[..n]);
        if head.windows(4).any(|w| w == b"\r\n\r\n") || head.len() > 64 * 1024 {
            break;
        }
    }
    let request = String::from_utf8_lossy(&head);
    let target = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let resp = handler(&target);

    let mut out = format!(
        "HTTP/1.1 {} {}\r\nConnection: close\r\n",
        resp.status,
        reason(resp.status)
    );
    if resp.chunked {
        out.push_str("Transfer-Encoding: chunked\r\n\r\n");
        stream.write_all(out.as_bytes()).await?;
        let size = format!("{:x}", resp.body.len());
        stream.write_all(size.as_bytes()).await?;
        stream.write_all(b"\r\n").await?;
        stream.write_all(&resp.body).await?;
        stream.write_all(b"\r\n0\r\n\r\n").await?;
    } else {
        let length = resp.declared_length.unwrap_or(resp.body.len());
        out.push_str(&format!("Content-Length: {length}\r\n\r\n"));
        stream.write_all(out.as_bytes()).await?;
        stream.write_all(&resp.body).await?;
    }
    stream.shutdown().await
}

fn sha_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().fold(String::new(), |mut acc, byte| {
        acc.push_str(&format!("{byte:02x}"));
        acc
    })
}

#[tokio::test]
async fn changes_decodes_five_ops_and_unknown() -> TestResult {
    let body = r#"{
        "changes": [
            { "rev": 18391, "op": "sealed",  "user_hash": "uh", "slice_id": "2026-11-28", "session_id": "s1", "snapshot_sha256": "aa", "compiled_at": 1795852800000 },
            { "rev": 18395, "op": "edited",  "user_hash": "uh", "slice_id": "2026-11-28", "session_id": "s2", "snapshot_sha256": "bb", "compiled_at": 1795853100000 },
            { "rev": 18400, "op": "deleted", "user_hash": "uh", "slice_id": "2026-11-27", "session_id": "s3", "snapshot_sha256": null, "compiled_at": null },
            { "rev": 18402, "op": "vocab_put", "term": "耶加雪菲", "aliases": ["咖啡"], "source": "edit" },
            { "rev": 18410, "op": "vocab_deleted", "term": "耶加雪菲" },
            { "rev": 18411, "op": "future_op", "payload": { "x": 1 } }
        ],
        "head_rev": 18423,
        "next": 18423
    }"#;
    let handler: Handler = Arc::new(|_target| MockResponse::json(200, body));
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let page: SayItChangesPage = client.changes(0, 100).await?;
    assert_eq!(page.head_rev, 18423);
    assert_eq!(page.next, 18423);
    assert_eq!(page.changes.len(), 6);
    assert_eq!(
        page.changes[0],
        SayItChange::Sealed {
            rev: 18391,
            user_hash: String::from("uh"),
            slice_id: String::from("2026-11-28"),
            session_id: String::from("s1"),
            snapshot_sha256: String::from("aa"),
            compiled_at: 1_795_852_800_000,
        }
    );
    assert_eq!(
        page.changes[1],
        SayItChange::Edited {
            rev: 18395,
            user_hash: String::from("uh"),
            slice_id: String::from("2026-11-28"),
            session_id: String::from("s2"),
            snapshot_sha256: String::from("bb"),
            compiled_at: 1_795_853_100_000,
        }
    );
    assert_eq!(
        page.changes[2],
        SayItChange::Deleted {
            rev: 18400,
            user_hash: String::from("uh"),
            slice_id: String::from("2026-11-27"),
            session_id: String::from("s3"),
        }
    );
    assert_eq!(
        page.changes[3],
        SayItChange::VocabPut {
            rev: 18402,
            term: String::from("耶加雪菲"),
            aliases: vec![String::from("咖啡")],
            source: String::from("edit"),
        }
    );
    assert_eq!(
        page.changes[4],
        SayItChange::VocabDeleted {
            rev: 18410,
            term: String::from("耶加雪菲"),
        }
    );
    assert_eq!(page.changes[5], SayItChange::Unknown);
    Ok(())
}

#[tokio::test]
async fn changes_410_cursor_too_old_maps_to_cursor_too_old() -> TestResult {
    let handler: Handler = Arc::new(|_target| {
        MockResponse::json(
            410,
            r#"{"error":"cursor_too_old","message":"这个位置之前的删除记录已经清理"}"#,
        )
    });
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let result = client.changes(7, 100).await;
    assert!(
        matches!(result, Err(SayItReadError::CursorTooOld)),
        "410 cursor_too_old 必须映射为 CursorTooOld"
    );
    Ok(())
}

#[tokio::test]
async fn changes_410_with_other_code_is_not_cursor_too_old() -> TestResult {
    let handler: Handler =
        Arc::new(|_target| MockResponse::json(410, r#"{"error":"gone_for_other_reason"}"#));
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let result = client.changes(7, 100).await;
    assert!(
        matches!(
            result,
            Err(SayItReadError::Other(
                QuetzalcoatlError::StorageError { .. }
            ))
        ),
        "410 但不是 cursor_too_old 时必须走既有错误体系"
    );
    Ok(())
}

#[tokio::test]
async fn changes_401_and_403_map_to_credential_rejected() -> TestResult {
    let handler: Handler = Arc::new(|target| {
        if target.contains("after=1&") {
            MockResponse::json(401, r#"{"error":"invalid_token"}"#)
        } else {
            MockResponse::json(403, r#"{"error":"insufficient_scope"}"#)
        }
    });
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    for after in [1_u64, 2_u64] {
        let result = client.changes(after, 100).await;
        assert!(
            matches!(
                result,
                Err(SayItReadError::Other(
                    QuetzalcoatlError::CredentialRejected { .. }
                ))
            ),
            "after={after} 的 401/403 必须映射为 CredentialRejected"
        );
    }
    Ok(())
}

#[tokio::test]
async fn snapshot_returns_exact_bytes_and_accepts_case_insensitive_sha() -> TestResult {
    let body = br#"{"format":"ewave","version":"2.1","nodes":[],"edges":[]}"#.to_vec();
    let sha = sha_hex(&body);
    let expected_path = format!("/v1/snapshots/{sha}");
    let served = body.clone();
    let handler: Handler = Arc::new(move |target| {
        assert_eq!(target, expected_path, "快照请求路径必须带原始 sha");
        MockResponse::raw(200, served.clone())
    });
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let bytes = client.snapshot(&sha).await?;
    assert_eq!(bytes, body, "必须原样返回快照字节");

    verify_snapshot_sha256(&sha.to_uppercase(), &bytes)?;
    Ok(())
}

#[tokio::test]
async fn snapshot_sha_mismatch_is_integrity_violation() -> TestResult {
    let body = br#"{"format":"ewave"}"#.to_vec();
    let wrong_sha = sha_hex(b"a different snapshot");
    let served = body.clone();
    let handler: Handler = Arc::new(move |_target| MockResponse::raw(200, served.clone()));
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let result = client.snapshot(&wrong_sha).await;
    assert!(
        matches!(
            result,
            Err(SayItReadError::Other(
                QuetzalcoatlError::IntegrityViolation { .. }
            ))
        ),
        "字节与地址里的 sha 不符必须报 IntegrityViolation"
    );
    Ok(())
}

#[tokio::test]
async fn verify_snapshot_sha256_rejects_wrong_length_hex() -> TestResult {
    let result = verify_snapshot_sha256("abc123", b"whatever");
    assert!(
        matches!(result, Err(QuetzalcoatlError::IntegrityViolation { .. })),
        "长度不对的 sha 必须报 IntegrityViolation"
    );
    Ok(())
}

#[tokio::test]
async fn snapshot_declared_content_length_over_limit_is_rejected_without_truncation() -> TestResult
{
    let oversized = SNAPSHOT_MAX_BYTES + 1;
    let handler: Handler =
        Arc::new(move |_target| MockResponse::json(200, "").declared_length(oversized));
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let result = client.snapshot(&"0".repeat(64)).await;
    assert!(
        matches!(
            result,
            Err(SayItReadError::SnapshotTooLarge { bytes, limit })
                if bytes == oversized && limit == SNAPSHOT_MAX_BYTES
        ),
        "content-length 超限必须在读取正文前拒绝，且不截断"
    );
    Ok(())
}

#[tokio::test]
async fn snapshot_actual_chunked_body_over_limit_is_rejected_without_truncation() -> TestResult {
    let oversized = SNAPSHOT_MAX_BYTES + 1;
    let handler: Handler =
        Arc::new(move |_target| MockResponse::raw(200, vec![b'x'; oversized]).chunked());
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let result = client.snapshot(&"0".repeat(64)).await;
    assert!(
        matches!(
            result,
            Err(SayItReadError::SnapshotTooLarge { bytes, limit })
                if bytes > limit && limit == SNAPSHOT_MAX_BYTES
        ),
        "没有 content-length 时也必须按实际长度拒绝，且不截断"
    );
    Ok(())
}

#[tokio::test]
async fn snapshot_404_is_retryable() -> TestResult {
    let body = br#"{"format":"ewave","version":"2.1"}"#.to_vec();
    let sha = sha_hex(&body);
    let calls = Arc::new(AtomicUsize::new(0));
    let served = body.clone();
    let counter = Arc::clone(&calls);
    let handler: Handler = Arc::new(move |_target| {
        if counter.fetch_add(1, Ordering::SeqCst) == 0 {
            MockResponse::json(404, r#"{"error":"not_found"}"#)
        } else {
            MockResponse::raw(200, served.clone())
        }
    });
    let base = start_mock(handler).await?;
    let client = SayItClient::new(&base, TOKEN)?;

    let first = client.snapshot(&sha).await;
    assert!(
        matches!(first, Err(SayItReadError::SnapshotNotFound)),
        "404 必须映射为 SnapshotNotFound"
    );

    let second = client.snapshot(&sha).await?;
    assert_eq!(second, body, "404 之后重试应当能拿到快照");
    Ok(())
}
