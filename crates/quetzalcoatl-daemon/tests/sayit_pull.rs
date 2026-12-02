#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! SayIt 结构快照主拉取链路：变更流 → 快照字节 → 幂等合入 → 原子落盘 → 游标。
//!
//! 假 SayIt 服务提供 `/v1/me`、`/v1/changes`、`/v1/snapshots/:sha` 与游标上报，
//! 并按需注入 410、404、哈希不符、快照 500、游标上报失败与本地写盘失败。

mod common;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use quetzalcoatl_daemon::{DaemonConfig, DaemonHandle, IpcClient, IpcRequest, QuetzalcoatlDaemon};
use quetzalcoatl_ewave::{BranchOptions, GraphOptions, ObserveOptions, SerpentineGraph};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

type TestResult = Result<(), Box<dyn Error>>;

const USER_HASH: &str = "abc123";
const SLICE_ID: &str = "2026-W49";
const COMPILED_AT: u64 = 1_795_700_000_000;

#[derive(Default)]
struct FakeSayIt {
    /// 当前全部变更（按 rev 升序）：(rev, 变更)。
    changes: Vec<(u64, Value)>,
    /// sha → 快照原始字节。
    snapshots: BTreeMap<String, Vec<u8>>,
    head_rev: u64,
    /// `after > 0 && after < floor` 时返回 410 cursor_too_old。
    floor: u64,
    snapshot_requests: Vec<String>,
    cursor_attempts: Vec<u64>,
    cursors: Vec<u64>,
    /// 命中这个 sha 时返回 500。
    fail_snapshot_sha: Option<String>,
    /// 命中这个 sha 时返回另一份字节（用于制造哈希不符）。
    override_snapshot: Option<(String, Vec<u8>)>,
    /// 还要让接下来 N 次游标上报失败。
    fail_cursor_puts: usize,
}

fn lock(state: &Arc<Mutex<FakeSayIt>>) -> Result<MutexGuard<'_, FakeSayIt>, Box<dyn Error>> {
    state
        .lock()
        .map_err(|_| Box::<dyn Error>::from(std::io::Error::other("SayIt 假服务锁中毒")))
}

fn serve(state: Arc<Mutex<FakeSayIt>>) -> Result<String, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let mut content_length = 0usize;
            let mut authorized = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line == "\r\n" || line.is_empty() {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    content_length = v.trim().parse().unwrap_or(0);
                }
                if lower.starts_with("authorization: bearer token-ok") {
                    authorized = true;
                }
            }
            let mut body = vec![0u8; content_length];
            let _ = reader.read_exact(&mut body);
            let mut parts = request_line.split_whitespace();
            let method = parts.next().unwrap_or_default().to_owned();
            let target = parts.next().unwrap_or_default().to_owned();
            let (status, payload) = if !authorized {
                error_response(401, "Unauthorized", "unauthorized")
            } else {
                route(&state, &method, &target, &body)
            };
            let mut stream = reader.into_inner();
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                payload.len()
            );
            let _ = stream.write_all(&payload);
        }
    });
    Ok(format!("http://{addr}"))
}

fn json_payload(value: &Value) -> Vec<u8> {
    value.to_string().into_bytes()
}

fn error_response(status: u16, reason: &str, code: &str) -> (String, Vec<u8>) {
    (
        format!("{status} {reason}"),
        json_payload(&json!({ "error": code })),
    )
}

fn route(
    state: &Arc<Mutex<FakeSayIt>>,
    method: &str,
    target: &str,
    body: &[u8],
) -> (String, Vec<u8>) {
    let mut guard = match state.lock() {
        Ok(guard) => guard,
        Err(_) => return error_response(500, "Internal Server Error", "lock_poisoned"),
    };
    if target == "/v1/me" {
        let payload = json!({
            "user_hash": USER_HASH,
            "account": "SayIt abc123",
            "head_rev": guard.head_rev,
        });
        return ("200 OK".to_owned(), json_payload(&payload));
    }
    if let Some(query) = target.strip_prefix("/v1/changes?") {
        let after: u64 = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("after="))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if after > 0 && after < guard.floor {
            return error_response(410, "Gone", "cursor_too_old");
        }
        let limit: usize = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("limit="))
            .and_then(|v| v.parse().ok())
            .unwrap_or(200);
        let matching: Vec<Value> = guard
            .changes
            .iter()
            .filter(|(rev, _)| *rev > after)
            .map(|(_, change)| change.clone())
            .collect();
        let more = matching.len() > limit;
        let page: Vec<Value> = matching.into_iter().take(limit).collect();
        let last_rev = page
            .last()
            .and_then(|change| change["rev"].as_u64())
            .unwrap_or(after);
        let next = if more {
            last_rev
        } else {
            guard.head_rev.max(last_rev)
        };
        let payload = json!({
            "changes": page,
            "next": next,
            "head_rev": guard.head_rev,
        });
        return ("200 OK".to_owned(), json_payload(&payload));
    }
    if let Some(sha) = target.strip_prefix("/v1/snapshots/") {
        guard.snapshot_requests.push(sha.to_owned());
        if guard.fail_snapshot_sha.as_deref() == Some(sha) {
            return error_response(500, "Internal Server Error", "snapshot_failed");
        }
        if let Some((override_sha, bytes)) = &guard.override_snapshot
            && override_sha == sha
        {
            return ("200 OK".to_owned(), bytes.clone());
        }
        if let Some(bytes) = guard.snapshots.get(sha) {
            return ("200 OK".to_owned(), bytes.clone());
        }
        return error_response(404, "Not Found", "snapshot_not_found");
    }
    if method == "PUT" && target.starts_with("/v1/consumers/") {
        let rev = serde_json::from_slice::<Value>(body)
            .ok()
            .and_then(|value| value["rev"].as_u64())
            .unwrap_or(0);
        guard.cursor_attempts.push(rev);
        if guard.fail_cursor_puts > 0 {
            guard.fail_cursor_puts -= 1;
            return error_response(500, "Internal Server Error", "cursor_failed");
        }
        guard.cursors.push(rev);
        return ("200 OK".to_owned(), json_payload(&json!({ "rev": rev })));
    }
    error_response(404, "Not Found", "not_found")
}

fn sealed(session: &str, rev: u64, sha: &str) -> Value {
    json!({
        "op": "sealed", "rev": rev, "user_hash": USER_HASH,
        "slice_id": SLICE_ID, "session_id": session,
        "snapshot_sha256": sha, "compiled_at": COMPILED_AT,
    })
}

fn edited(session: &str, rev: u64, sha: &str) -> Value {
    json!({
        "op": "edited", "rev": rev, "user_hash": USER_HASH,
        "slice_id": SLICE_ID, "session_id": session,
        "snapshot_sha256": sha, "compiled_at": COMPILED_AT + rev,
    })
}

fn deleted(session: &str, rev: u64) -> Value {
    json!({
        "op": "deleted", "rev": rev, "user_hash": USER_HASH,
        "slice_id": SLICE_ID, "session_id": session,
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 按 SayIt `compile.ts` 的层级构造一份 v2.1 快照，返回 (sha256, 原始字节)。
fn snapshot_for(session: &str, text: &str) -> Result<(String, Vec<u8>), Box<dyn Error>> {
    let mut graph = SerpentineGraph::new(GraphOptions {
        name: Some(format!("sayit:{session}")),
        emb_model_id: String::from("sayit-embed-64d-v1"),
        emb_dim: 64,
        auto_split: false,
        ..GraphOptions::default()
    })?;
    let project = graph.add_branch(BranchOptions {
        id: Some(format!("p_{session}")),
        label: Some(String::from("工作")),
        text: Some(String::from("工作项目")),
        data: Some(json!({ "role": "project", "sessionId": session })),
        ..BranchOptions::default()
    })?;
    let record = graph.add_branch(BranchOptions {
        id: Some(format!("r_{session}")),
        label: Some(String::from("记录")),
        text: Some(String::from("记录说明")),
        data: Some(json!({ "role": "record", "sessionId": session })),
        parent: Some(project.id),
        ..BranchOptions::default()
    })?;
    let section = graph.add_branch(BranchOptions {
        id: Some(format!("s_{session}")),
        label: Some(String::from("第一篇")),
        text: Some(String::from("章节正文")),
        data: Some(json!({ "role": "section", "sessionId": session })),
        parent: Some(record.id),
        ..BranchOptions::default()
    })?;
    graph.add(
        json!({ "role": "fact", "sessionId": session }),
        ObserveOptions {
            id: Some(format!("i_{session}")),
            text: Some(String::from(text)),
            parent: Some(section.id),
            ..ObserveOptions::default()
        },
    )?;
    let mut snapshot = graph.to_snapshot_with_emb_meta();
    snapshot
        .meta
        .get_or_insert_with(BTreeMap::new)
        .insert(String::from("handoff_version"), json!("2.1"));
    let bytes = serde_json::to_vec(&snapshot)?;
    let sha = sha256_hex(&bytes);
    Ok((sha, bytes))
}

fn register(snapshot: &(String, Vec<u8>), state: &Arc<Mutex<FakeSayIt>>) -> TestResult {
    lock(state)?
        .snapshots
        .insert(snapshot.0.clone(), snapshot.1.clone());
    Ok(())
}

fn start(home: &Path) -> Result<(DaemonHandle, IpcClient), Box<dyn Error>> {
    let mut cfg = DaemonConfig::new(home.to_path_buf());
    cfg.fabric = None;
    let daemon = QuetzalcoatlDaemon::start(cfg)?;
    let client = IpcClient::from_runtime_info(daemon.runtime_info(), daemon.ipc_token().to_owned());
    Ok((daemon, client))
}

fn pull_raw(client: &IpcClient) -> Result<Value, Box<dyn Error>> {
    Ok(serde_json::to_value(client.call(&IpcRequest::SayItPull)?)?)
}

fn pull_report(client: &IpcClient) -> Result<Value, Box<dyn Error>> {
    let response = pull_raw(client)?;
    assert_eq!(response["kind"], "say_it_pull", "{response}");
    Ok(response["data"].clone())
}

fn pull_error(client: &IpcClient) -> Result<String, Box<dyn Error>> {
    let response = pull_raw(client)?;
    assert_eq!(response["kind"], "error", "{response}");
    let detail = response["data"]["detail"].as_str().unwrap_or_default();
    Ok(String::from(detail))
}

fn connection(home: &Path) -> Result<Value, Box<dyn Error>> {
    Ok(serde_json::from_slice(&fs::read(
        home.join("sayit/connection.json"),
    )?)?)
}

fn graph_json(home: &Path) -> Result<Value, Box<dyn Error>> {
    let state: Value =
        serde_json::from_slice(&fs::read(home.join("identity/sovereign_state.json"))?)?;
    let raw = state["graph_json_v2"]
        .as_str()
        .ok_or_else(|| Box::<dyn Error>::from("主权状态缺少 graph_json_v2"))?;
    Ok(serde_json::from_str(raw)?)
}

fn graph_text(home: &Path) -> Result<String, Box<dyn Error>> {
    Ok(serde_json::to_string(&graph_json(home)?)?)
}

fn text_count(home: &Path, needle: &str) -> Result<usize, Box<dyn Error>> {
    Ok(graph_text(home)?.matches(needle).count())
}

fn node_with_text<'a>(graph: &'a Value, text: &str) -> Option<&'a Value> {
    graph["nodes"]
        .as_array()?
        .iter()
        .find(|node| node["text"].as_str() == Some(text))
}

fn node_is_valid(node: &Value) -> bool {
    node["time"]["invalidAt"].is_null()
}

fn has_tombstone(graph: &Value, session: &str) -> bool {
    graph["nodes"].as_array().is_some_and(|nodes| {
        nodes.iter().any(|node| {
            node["kind"] == "root"
                && node["meta"]["qz_sayit_tombstones"]
                    .as_array()
                    .is_some_and(|tombstones| {
                        tombstones.iter().any(|tombstone| {
                            tombstone["key"]["session_id"].as_str() == Some(session)
                        })
                    })
        })
    })
}

fn projection_state(conn: &Value, session: &str) -> Option<(String, u64)> {
    conn["projections"].as_array()?.iter().find_map(|entry| {
        if entry["key"]["session_id"].as_str() != Some(session) {
            return None;
        }
        Some((
            entry["state"]["snapshot_sha256"].as_str()?.to_owned(),
            entry["state"]["rev"].as_u64()?,
        ))
    })
}

fn projection_sessions(conn: &Value) -> Vec<String> {
    conn["projections"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["key"]["session_id"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn sealed_edited_deleted_replace_projection_and_persist_cursor() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let v1 = snapshot_for("ses_a", "第一版正文")?;
    register(&v1, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed("ses_a", 1, &v1.0))];
        fake.head_rev = 1;
    }
    let account = quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    assert_eq!(account, "SayIt abc123");
    let (daemon, client) = start(&home)?;

    let first = pull_report(&client)?;
    assert_eq!(first["connected"], true, "{first}");
    assert_eq!(first["added"], 1, "{first}");
    assert_eq!(first["updated"], 0, "{first}");
    assert_eq!(first["erased"], 0, "{first}");
    assert_eq!(first["cursor"], 1, "{first}");
    assert_eq!(first["rebuilt"], false, "{first}");
    assert!(
        graph_text(&home)?.contains("第一版正文"),
        "首次拉取必须把结构正文合进图"
    );
    let conn = connection(&home)?;
    assert_eq!(conn["cursor"], 1, "{conn}");
    assert_eq!(
        projection_state(&conn, "ses_a"),
        Some((v1.0.clone(), 1)),
        "{conn}"
    );
    assert_eq!(lock(&state)?.cursors, vec![1]);

    let v2 = snapshot_for("ses_a", "第二版正文")?;
    register(&v2, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes.push((2, edited("ses_a", 2, &v2.0)));
        fake.head_rev = 2;
    }
    let second = pull_report(&client)?;
    assert_eq!(second["updated"], 1, "{second}");
    assert_eq!(second["added"], 0, "{second}");
    assert_eq!(second["cursor"], 2, "{second}");
    let graph = graph_json(&home)?;
    let new_node = node_with_text(&graph, "第二版正文").ok_or("缺少新版正文")?;
    assert!(node_is_valid(new_node), "新版正文必须有效");
    let old_node = node_with_text(&graph, "第一版正文").ok_or("旧版历史应保留")?;
    assert!(!node_is_valid(old_node), "旧版正文必须失效");
    let conn = connection(&home)?;
    assert_eq!(
        projection_state(&conn, "ses_a"),
        Some((v2.0.clone(), 2)),
        "{conn}"
    );
    assert_eq!(lock(&state)?.cursors, vec![1, 2]);

    {
        let mut fake = lock(&state)?;
        fake.changes.push((3, deleted("ses_a", 3)));
        fake.head_rev = 3;
    }
    let third = pull_report(&client)?;
    assert_eq!(third["erased"], 1, "{third}");
    assert_eq!(third["cursor"], 3, "{third}");
    let text = graph_text(&home)?;
    assert!(!text.contains("第一版正文"), "删除后不得残留旧正文: {text}");
    assert!(!text.contains("第二版正文"), "删除后不得残留新正文: {text}");
    assert!(
        has_tombstone(&graph_json(&home)?, "ses_a"),
        "删除必须留墓碑"
    );
    let conn = connection(&home)?;
    assert_eq!(projection_state(&conn, "ses_a"), None, "{conn}");
    assert_eq!(conn["cursor"], 3, "{conn}");
    assert_eq!(lock(&state)?.cursors, vec![1, 2, 3]);

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn multiple_revisions_in_one_page_apply_only_the_last() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let old = snapshot_for("ses_multi", "旧正文")?;
    let new = snapshot_for("ses_multi", "新正文")?;
    register(&old, &state)?;
    register(&new, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![
            (1, sealed("ses_multi", 1, &old.0)),
            (2, edited("ses_multi", 2, &new.0)),
        ];
        fake.head_rev = 2;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let report = pull_report(&client)?;
    assert_eq!(report["added"], 1, "同页只应合入最后修订: {report}");
    assert_eq!(report["cursor"], 2, "{report}");
    assert_eq!(
        lock(&state)?.snapshot_requests,
        vec![new.0.clone()],
        "较早修订的快照不应被下载"
    );
    let graph = graph_json(&home)?;
    assert!(node_with_text(&graph, "新正文").is_some());
    assert!(node_with_text(&graph, "旧正文").is_none());

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn remote_cursor_failure_is_retried_without_new_changes() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let v1 = snapshot_for("ses_cursor", "游标重试正文")?;
    register(&v1, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed("ses_cursor", 1, &v1.0))];
        fake.head_rev = 1;
        fake.fail_cursor_puts = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let first = pull_report(&client)?;
    assert_eq!(first["added"], 1, "{first}");
    assert_eq!(first["cursor"], 1, "{first}");
    assert_eq!(connection(&home)?["cursor"], 1, "本地游标已落盘");
    {
        let fake = lock(&state)?;
        assert_eq!(fake.cursors, Vec::<u64>::new(), "第一次远端上报失败");
        assert_eq!(fake.cursor_attempts, vec![1]);
    }

    let second = pull_report(&client)?;
    assert_eq!(second["cursor"], 1, "{second}");
    {
        let fake = lock(&state)?;
        assert_eq!(fake.cursor_attempts, vec![1, 1], "无新变更也要重试远端游标");
        assert_eq!(fake.cursors, vec![1]);
        assert_eq!(
            fake.snapshot_requests,
            vec![v1.0.clone()],
            "游标已落盘，不应重复下载同一快照"
        );
    }

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn hash_mismatch_does_not_touch_graph_or_cursor() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let v1 = snapshot_for("ses_bad", "不该进来的正文")?;
    register(&v1, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed("ses_bad", 1, &v1.0))];
        fake.head_rev = 1;
        fake.override_snapshot = Some((v1.0.clone(), b"not the snapshot".to_vec()));
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let detail = pull_error(&client)?;
    assert!(
        detail.contains("sha256") || detail.contains("Integrity"),
        "必须报告哈希不符: {detail}"
    );
    assert_eq!(connection(&home)?["cursor"], 0, "失败不得推进游标");
    assert!(projection_state(&connection(&home)?, "ses_bad").is_none());
    assert!(!graph_text(&home)?.contains("不该进来的正文"));
    assert_eq!(lock(&state)?.cursors, Vec::<u64>::new());

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn missing_snapshot_does_not_advance_cursor_and_can_retry() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let v1 = snapshot_for("ses_404", "稍后补上的正文")?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed("ses_404", 1, &v1.0))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let detail = pull_error(&client)?;
    assert!(detail.contains("快照"), "必须说明快照缺失: {detail}");
    assert_eq!(connection(&home)?["cursor"], 0, "404 不得推进游标");

    register(&v1, &state)?;
    let report = pull_report(&client)?;
    assert_eq!(report["added"], 1, "{report}");
    assert_eq!(report["cursor"], 1, "{report}");
    assert!(graph_text(&home)?.contains("稍后补上的正文"));
    assert_eq!(lock(&state)?.cursors, vec![1]);

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn cursor_too_old_rebuilds_from_zero_and_clears_missing_projections() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let a1 = snapshot_for("ses_a", "A旧正文")?;
    let b = snapshot_for("ses_b", "B正文")?;
    register(&a1, &state)?;
    register(&b, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![
            (1, sealed("ses_a", 1, &a1.0)),
            (2, sealed("ses_b", 2, &b.0)),
        ];
        fake.head_rev = 2;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let first = pull_report(&client)?;
    assert_eq!(first["added"], 2, "{first}");
    assert_eq!(first["cursor"], 2, "{first}");
    let conn = connection(&home)?;
    assert_eq!(projection_sessions(&conn), vec!["ses_a", "ses_b"]);

    let a2 = snapshot_for("ses_a", "A新正文")?;
    register(&a2, &state)?;
    {
        let mut fake = lock(&state)?;
        // 清理窗口吞掉了 B 的全部行，A 只剩最新一条修订。
        fake.changes = vec![
            (1, sealed("ses_a", 1, &a1.0)),
            (3, edited("ses_a", 3, &a2.0)),
        ];
        fake.head_rev = 3;
        fake.floor = 3;
    }
    let rebuilt = pull_report(&client)?;
    assert_eq!(rebuilt["rebuilt"], true, "{rebuilt}");
    assert_eq!(rebuilt["updated"], 1, "{rebuilt}");
    assert_eq!(rebuilt["erased"], 1, "{rebuilt}");
    assert_eq!(rebuilt["cursor"], 3, "{rebuilt}");
    let conn = connection(&home)?;
    assert_eq!(projection_sessions(&conn), vec!["ses_a"], "{conn}");
    assert_eq!(
        projection_state(&conn, "ses_a"),
        Some((a2.0.clone(), 3)),
        "{conn}"
    );
    let graph = graph_json(&home)?;
    assert!(node_with_text(&graph, "A新正文").is_some());
    assert!(
        node_with_text(&graph, "B正文").is_none(),
        "410 重建时没出现的来源必须当作已删除"
    );
    assert!(has_tombstone(&graph, "ses_b"));

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn cursor_too_old_rebuild_does_not_resurrect_deleted_text() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let secret = snapshot_for("ses_deleted", "秘密正文")?;
    let other = snapshot_for("ses_alive", "保留正文")?;
    register(&secret, &state)?;
    register(&other, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![
            (1, sealed("ses_deleted", 1, &secret.0)),
            (2, sealed("ses_alive", 2, &other.0)),
        ];
        fake.head_rev = 2;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let first = pull_report(&client)?;
    assert_eq!(first["added"], 2, "{first}");

    {
        let mut fake = lock(&state)?;
        fake.changes.push((3, deleted("ses_deleted", 3)));
        fake.head_rev = 3;
    }
    let deleted_report = pull_report(&client)?;
    assert_eq!(deleted_report["erased"], 1, "{deleted_report}");
    assert!(!graph_text(&home)?.contains("秘密正文"));

    let replacement = snapshot_for("ses_alive", "保留正文新版")?;
    register(&replacement, &state)?;
    {
        let mut fake = lock(&state)?;
        // 删除记录被清理，只剩更早的 sealed 行；墓碑必须挡住复活。
        fake.changes = vec![
            (1, sealed("ses_deleted", 1, &secret.0)),
            (4, edited("ses_alive", 4, &replacement.0)),
        ];
        fake.head_rev = 4;
        fake.floor = 4;
    }
    let rebuilt = pull_report(&client)?;
    assert_eq!(rebuilt["rebuilt"], true, "{rebuilt}");
    assert_eq!(rebuilt["cursor"], 4, "{rebuilt}");
    let graph = graph_json(&home)?;
    assert!(
        !graph_text(&home)?.contains("秘密正文"),
        "410 重建不得复活已删除正文"
    );
    assert!(has_tombstone(&graph, "ses_deleted"));
    let requests = lock(&state)?.snapshot_requests.clone();
    assert_eq!(
        requests.iter().filter(|sha| **sha == secret.0).count(),
        1,
        "墓碑来源在重建中不应再次下载快照: {requests:?}"
    );

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn changes_newer_than_the_rebuild_head_are_not_lost() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let a = snapshot_for("ses_head", "重建时正文")?;
    register(&a, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed("ses_head", 1, &a.0))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let first = pull_report(&client)?;
    assert_eq!(first["cursor"], 1, "{first}");

    {
        let mut fake = lock(&state)?;
        fake.floor = 2;
        fake.head_rev = 2;
    }
    let rebuilt = pull_report(&client)?;
    assert_eq!(rebuilt["rebuilt"], true, "{rebuilt}");
    assert_eq!(rebuilt["cursor"], 2, "{rebuilt}");

    let b = snapshot_for("ses_after", "重建后新正文")?;
    register(&b, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes.push((3, sealed("ses_after", 3, &b.0)));
        fake.head_rev = 3;
    }
    let after = pull_report(&client)?;
    assert_eq!(after["added"], 1, "重建 head 之后的变更不得漏掉: {after}");
    assert_eq!(after["cursor"], 3, "{after}");
    assert!(graph_text(&home)?.contains("重建后新正文"));

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn unknown_and_vocab_changes_do_not_block_the_cursor() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    {
        let mut fake = lock(&state)?;
        fake.changes = vec![
            (
                1,
                json!({ "op": "vocab_put", "rev": 1, "term": "咖啡", "aliases": [], "source": "user" }),
            ),
            (
                2,
                json!({ "op": "future_op", "rev": 2, "payload": "ignored" }),
            ),
        ];
        fake.head_rev = 2;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let first = pull_report(&client)?;
    assert_eq!(first["added"], 0, "{first}");
    assert_eq!(first["cursor"], 2, "未知与词表变更不得阻塞游标: {first}");
    assert_eq!(lock(&state)?.snapshot_requests, Vec::<String>::new());

    let v = snapshot_for("ses_vocab", "词表之后的正文")?;
    register(&v, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes.push((3, sealed("ses_vocab", 3, &v.0)));
        fake.head_rev = 3;
    }
    let second = pull_report(&client)?;
    assert_eq!(second["added"], 1, "{second}");
    assert_eq!(second["cursor"], 3, "{second}");

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn graph_save_failure_keeps_cursor_and_retry_does_not_double_apply() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let v1 = snapshot_for("ses_graphfail", "只应出现一次")?;
    register(&v1, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed("ses_graphfail", 1, &v1.0))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let identity_dir = home.join("identity");
    fs::set_permissions(&identity_dir, fs::Permissions::from_mode(0o500))?;
    let detail = pull_error(&client);
    // 先恢复权限，保证断言失败时也能清理临时目录。
    fs::set_permissions(&identity_dir, fs::Permissions::from_mode(0o700))?;
    let detail = detail?;
    assert!(
        detail.contains("写入文件") || detail.contains("写入") || detail.contains("保存"),
        "必须报告图保存失败: {detail}"
    );
    assert_eq!(connection(&home)?["cursor"], 0, "图保存失败不得推进游标");
    assert_eq!(lock(&state)?.cursors, Vec::<u64>::new());

    let retry = pull_report(&client)?;
    assert_eq!(retry["added"], 1, "{retry}");
    assert_eq!(retry["cursor"], 1, "{retry}");
    assert_eq!(
        text_count(&home, "只应出现一次")?,
        1,
        "重试不得重复合入同一快照"
    );
    assert_eq!(lock(&state)?.cursors, vec![1]);

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[cfg(unix)]
#[test]
fn connection_save_failure_keeps_cursor_and_retry_is_idempotent() -> TestResult {
    let root = common::temp_root("sayit")?;
    let home = root.join("h");
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let v1 = snapshot_for("ses_connfail", "连接写失败正文")?;
    register(&v1, &state)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed("ses_connfail", 1, &v1.0))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let sayit_dir = home.join("sayit");
    fs::set_permissions(&sayit_dir, fs::Permissions::from_mode(0o500))?;
    let detail = pull_error(&client);
    // 先恢复权限，保证断言失败时也能清理临时目录。
    fs::set_permissions(&sayit_dir, fs::Permissions::from_mode(0o700))?;
    let detail = detail?;
    assert!(
        detail.contains("写入文件") || detail.contains("写入") || detail.contains("连接"),
        "必须报告连接文件保存失败: {detail}"
    );
    assert_eq!(
        connection(&home)?["cursor"],
        0,
        "连接保存失败时游标不得推进"
    );
    assert_eq!(lock(&state)?.cursors, Vec::<u64>::new());
    assert!(
        graph_text(&home)?.contains("连接写失败正文"),
        "图必须先于连接成功落盘"
    );

    let retry = pull_report(&client)?;
    assert_eq!(retry["added"], 0, "重试应看到既有投影: {retry}");
    assert_eq!(retry["cursor"], 1, "{retry}");
    assert_eq!(text_count(&home, "连接写失败正文")?, 1, "重试不得重复合入");
    let conn = connection(&home)?;
    assert_eq!(
        projection_state(&conn, "ses_connfail"),
        Some((v1.0.clone(), 1)),
        "{conn}"
    );
    assert_eq!(lock(&state)?.cursors, vec![1]);

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}
