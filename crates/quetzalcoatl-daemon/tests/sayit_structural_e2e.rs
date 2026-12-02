#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! SayIt v2.1 结构快照的端到端验收：变更流 → 静态编译夹具 → 图投影 → 旧文本迁移。
//!
//! 覆盖设计的 QA-6 / QA-7：多父归属、篇章、条目、时间与逻辑边可查询；新版失效旧投影
//! 且独立批注保留；长章节完整；删除清投影但保留独立记忆；`after=0` 不复活正文；
//! 旧 Markdown 只在结构导入完整成功后清退，用户改写过的保留；墓碑与游标跨重启仍在。

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use quetzalcoatl_crypto::{
    AccountRootKey, DeviceIdentity, EpochKey, EpochKeyRing, hex_decode_fixed, hex_encode,
};
use quetzalcoatl_daemon::{DaemonConfig, DaemonHandle, IpcClient, IpcRequest, QuetzalcoatlDaemon};
use quetzalcoatl_ewave::{
    Authority, Conscience, ConscienceManifest, FocusConfig, GraphOptions, MemoryEntry, MemoryKind,
    Mutability, ObserveOptions, ProvenanceRecord, SerpentineGraph, SourceDependency, journal,
};
use quetzalcoatl_spine::{RusqliteWalStore, SpineEngine};
use quetzalcoatl_types::{AgentId, DeviceId, Epoch, HlcTimestamp};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

type TestResult = Result<(), Box<dyn Error>>;

const USER_HASH: &str = "abc123";
const SLICE_ID: &str = "2026-W49";
const SESSION: &str = "s_mp_2026w49";
const NOW_MS: u64 = 1_795_800_000_000;
const COMPILED_AT: u64 = 1_795_700_000_000;
const DUE_AT: u64 = 1_797_811_200_000;

const LEGACY_ALPHA_TEXT: &str = "旧 Markdown：alpha 的整篇记录";
const LEGACY_REWRITTEN_TEXT: &str = "旧 Markdown：alpha 里我改写过的那段";
const LEGACY_GHOST_TEXT: &str = "旧 Markdown：已经不在 SayIt 里的记录";
const LEGACY_FOREIGN_TEXT: &str = "旧 Markdown：别的工具写下的";
const OWNER_NOTE_TEXT: &str = "我自己的批注";
const OWNER_SUCCESSOR_TEXT: &str = "我改写过的 alpha 要点";
const SYS_ALPHA_TEXT: &str = "系统派生的 alpha 摘要";
const USER_ALPHA_TEXT: &str = "我记得 alpha 的要点";
const SYS_OTHER_TEXT: &str = "其他项目的摘要";
const SYS_MEM_ONLY_TEXT: &str = "只依赖一个没有图的来源";
const SYS_CROSS_A_TEXT: &str = "依赖来源 A 的摘要";
const SYS_CROSS_B_TEXT: &str = "依赖来源 B 的摘要";
const LEGACY_LATE_TEXT: &str = "迟到的旧 Markdown 正文";

fn fixture_bytes() -> &'static [u8] {
    include_bytes!("fixtures/sayit/v2_1/multi_parent_edge_snapshot.json")
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn register(state: &Arc<Mutex<FakeSayIt>>, bytes: &[u8]) -> Result<String, Box<dyn Error>> {
    let sha = sha256_hex(bytes);
    lock(state)?.snapshots.insert(sha.clone(), bytes.to_vec());
    Ok(sha)
}

// ---------------------------------------------------------------- 假 SayIt 服务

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
    cursors: Vec<u64>,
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
        return (
            "200 OK".to_owned(),
            json_payload(&json!({
                "user_hash": USER_HASH,
                "account": "SayIt abc123",
                "head_rev": guard.head_rev,
            })),
        );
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
        return (
            "200 OK".to_owned(),
            json_payload(&json!({
                "changes": page,
                "next": next,
                "head_rev": guard.head_rev,
            })),
        );
    }
    if let Some(sha) = target.strip_prefix("/v1/snapshots/") {
        guard.snapshot_requests.push(sha.to_owned());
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
        guard.cursors.push(rev);
        return ("200 OK".to_owned(), json_payload(&json!({ "rev": rev })));
    }
    error_response(404, "Not Found", "not_found")
}

fn sealed(rev: u64, sha: &str) -> Value {
    json!({
        "op": "sealed", "rev": rev, "user_hash": USER_HASH,
        "slice_id": SLICE_ID, "session_id": SESSION,
        "snapshot_sha256": sha, "compiled_at": COMPILED_AT,
    })
}

fn edited(rev: u64, sha: &str) -> Value {
    json!({
        "op": "edited", "rev": rev, "user_hash": USER_HASH,
        "slice_id": SLICE_ID, "session_id": SESSION,
        "snapshot_sha256": sha, "compiled_at": COMPILED_AT + rev,
    })
}

fn deleted_for(session: &str, rev: u64) -> Value {
    json!({
        "op": "deleted", "rev": rev, "user_hash": USER_HASH,
        "slice_id": SLICE_ID, "session_id": session,
    })
}

fn deleted(rev: u64) -> Value {
    deleted_for(SESSION, rev)
}

// ---------------------------------------------------------------- 家目录夹具

fn sayit_dependency(object_id: &str) -> SourceDependency {
    SourceDependency {
        product: String::from("sayit"),
        account_hash: Some(String::from(USER_HASH)),
        object_id: String::from(object_id),
        revision: 1,
        snapshot_sha256: None,
    }
}

fn memory(
    id: &str,
    text: &str,
    written_by: &str,
    sources: &[&str],
    supersedes: Option<&str>,
    dependencies: Vec<SourceDependency>,
) -> MemoryEntry {
    MemoryEntry {
        id: String::from(id),
        kind: MemoryKind::Fact,
        topic: None,
        content: String::from(text),
        about: Vec::new(),
        salience: 0.5,
        evidence_count: 1,
        constant: false,
        untrusted: false,
        muted: false,
        pressure_flags: Vec::new(),
        authority: Authority::Memory,
        mutability: Mutability::memory_free(),
        valid_from_ms: NOW_MS,
        invalid_at_ms: None,
        triggers: Vec::new(),
        provenance: ProvenanceRecord {
            written_by: String::from(written_by),
            at_ms: NOW_MS,
            source_event_ids: sources.iter().map(|s| String::from(*s)).collect(),
            model: None,
            supersedes: supersedes.map(String::from),
            dependencies,
        },
    }
}

fn seed_conscience() -> Result<Conscience, Box<dyn Error>> {
    let root = AccountRootKey::from_bytes([0x42u8; 32]);
    let manifest = ConscienceManifest::sign_with_root(&root, &[], &[], NOW_MS)?;
    let alpha_source = format!("sayit:{SESSION}");
    Ok(Conscience {
        schema_version: String::from("ewave-conscience/v1"),
        root_directives: Vec::new(),
        operator_directives: Vec::new(),
        manifest,
        identity: Vec::new(),
        values: Vec::new(),
        relationships: Vec::new(),
        memories: vec![
            memory(
                "legacy-alpha",
                LEGACY_ALPHA_TEXT,
                "sayit",
                &[alpha_source.as_str()],
                None,
                Vec::new(),
            ),
            memory(
                "legacy-rewritten",
                LEGACY_REWRITTEN_TEXT,
                "sayit",
                &[alpha_source.as_str()],
                None,
                Vec::new(),
            ),
            memory(
                "legacy-ghost",
                LEGACY_GHOST_TEXT,
                "sayit",
                &["sayit:ses_ghost"],
                None,
                Vec::new(),
            ),
            memory(
                "legacy-foreign",
                LEGACY_FOREIGN_TEXT,
                "importer",
                &[alpha_source.as_str()],
                None,
                Vec::new(),
            ),
            memory(
                "owner-successor",
                OWNER_SUCCESSOR_TEXT,
                "owner",
                &[alpha_source.as_str()],
                Some("legacy-rewritten"),
                Vec::new(),
            ),
            memory(
                "owner-note",
                OWNER_NOTE_TEXT,
                "owner",
                &["host:claude-code/one"],
                None,
                Vec::new(),
            ),
            memory(
                "sys-alpha",
                SYS_ALPHA_TEXT,
                "agent_reflection",
                &["arbiter:alpha"],
                None,
                vec![sayit_dependency(SESSION)],
            ),
            memory(
                "user-alpha",
                USER_ALPHA_TEXT,
                "owner",
                &["host:claude-code/two"],
                None,
                vec![sayit_dependency(SESSION)],
            ),
            memory(
                "sys-other",
                SYS_OTHER_TEXT,
                "agent_reflection",
                &["arbiter:other"],
                None,
                vec![SourceDependency {
                    product: String::from("notes"),
                    account_hash: None,
                    object_id: String::from("note-1"),
                    revision: 1,
                    snapshot_sha256: None,
                }],
            ),
            memory(
                "sys-mem-only",
                SYS_MEM_ONLY_TEXT,
                "agent_reflection",
                &["arbiter:mem-only"],
                None,
                vec![sayit_dependency("ses_mem_only")],
            ),
            memory(
                "sys-cross-a",
                SYS_CROSS_A_TEXT,
                "agent_reflection",
                &["arbiter:cross-a"],
                None,
                vec![sayit_dependency("ses_cross_a")],
            ),
            memory(
                "sys-cross-b",
                SYS_CROSS_B_TEXT,
                "agent_reflection",
                &["arbiter:cross-b"],
                None,
                vec![sayit_dependency("ses_cross_b")],
            ),
        ],
        focus: FocusConfig::default(),
        grants_given: Vec::new(),
        grants_received: Vec::new(),
        episodes: Vec::new(),
        peer_links: BTreeMap::new(),
        pending_disclosures: Vec::new(),
    })
}

fn seed_graph() -> Result<SerpentineGraph, Box<dyn Error>> {
    let mut graph = SerpentineGraph::new(GraphOptions {
        name: Some(String::from("gleanit-home")),
        auto_split: false,
        ..GraphOptions::default()
    })?;
    graph.observe(
        json!({ "note": "independent" }),
        ObserveOptions {
            id: Some(String::from("user_note")),
            text: Some(String::from(OWNER_NOTE_TEXT)),
            ..ObserveOptions::default()
        },
    )?;
    Ok(graph)
}

/// 预写一份旧版家目录：良知里有 SayIt 旧文本记忆，图里有一条独立批注。
fn seed_home(home: &Path) -> TestResult {
    fs::create_dir_all(home.join("identity"))?;
    let conscience = seed_conscience()?;
    let graph_json = seed_graph()?.to_json_v2()?;
    let keys = json!({
        "root_key_hex": hex_encode(&[0x42u8; 32]),
        "root_key_sealed": null,
        "root_pubkey_hex": null,
        "ed25519_seed_hex": hex_encode(&[0x07u8; 32]),
        "xwing_seed_hex": hex_encode(&[0x09u8; 32]),
        "epoch1_key_hex": hex_encode(&[0x0bu8; 32]),
    });
    let state = json!({
        "agent_id": AgentId::new_v4(),
        "device_id": DeviceId::new_v4(),
        "graph_json_v2": graph_json,
        "conscience": conscience,
    });
    fs::write(
        home.join("identity/keys.json"),
        serde_json::to_vec_pretty(&keys)?,
    )?;
    fs::write(
        home.join("identity/sovereign_state.json"),
        serde_json::to_vec_pretty(&state)?,
    )?;
    Ok(())
}

/// 守护进程停下后追加一条旧版 SayIt 记忆（同时写进良知与图），模拟升级前流入的往事。
fn append_legacy_memory(home: &Path, id: &str, text: &str) -> TestResult {
    let keys: Value = serde_json::from_slice(&fs::read(home.join("identity/keys.json"))?)?;
    let mut state: Value =
        serde_json::from_slice(&fs::read(home.join("identity/sovereign_state.json"))?)?;
    let root = AccountRootKey::from_bytes(hex_decode_fixed::<32>(
        "root_key_hex",
        keys["root_key_hex"].as_str().ok_or("缺少根密钥")?,
    )?);
    let ed_seed = hex_decode_fixed::<32>(
        "ed25519_seed_hex",
        keys["ed25519_seed_hex"].as_str().ok_or("缺少设备种子")?,
    )?;
    let xwing_seed = hex_decode_fixed::<32>(
        "xwing_seed_hex",
        keys["xwing_seed_hex"].as_str().ok_or("缺少 X-Wing 种子")?,
    )?;
    let epoch1 = hex_decode_fixed::<32>(
        "epoch1_key_hex",
        keys["epoch1_key_hex"].as_str().ok_or("缺少纪元密钥")?,
    )?;
    let agent: AgentId = serde_json::from_value(state["agent_id"].clone())?;
    let device_id: DeviceId = serde_json::from_value(state["device_id"].clone())?;
    let device = DeviceIdentity::from_seeds(device_id, ed_seed, xwing_seed)?;
    let mut ring = EpochKeyRing::new_genesis(agent, &root, device.public_record())?;
    ring.insert_epoch_key(Epoch::new(1), EpochKey::from_bytes(epoch1));
    let store = RusqliteWalStore::open(&home.join("spine/spine.sqlite"))?;
    let hlc = HlcTimestamp::from_parts(NOW_MS, 0, device.device_id().hlc_node_tag());
    let mut spine = SpineEngine::new(agent, device, ring, hlc, store)?;
    let mut conscience = journal::replay(&mut spine)?.ok_or("脊柱里没有良知基线")?;
    let before = conscience.clone();
    let alpha_source = format!("sayit:{SESSION}");
    conscience.memories.push(memory(
        id,
        text,
        "sayit",
        &[alpha_source.as_str()],
        None,
        Vec::new(),
    ));
    journal::commit(
        &mut spine,
        Some(&before),
        &conscience,
        "system",
        1,
        "测试追加旧文本",
        NOW_MS,
    )?;
    drop(spine);

    let graph_raw = state["graph_json_v2"]
        .as_str()
        .ok_or("主权状态缺少 graph_json_v2")?;
    let mut graph = SerpentineGraph::from_json_v2(graph_raw)?;
    graph.observe(
        json!({ "memory_id": id }),
        ObserveOptions {
            id: Some(String::from(id)),
            text: Some(String::from(text)),
            ..ObserveOptions::default()
        },
    )?;
    state["graph_json_v2"] = json!(graph.to_json_v2()?);
    fs::write(
        home.join("identity/sovereign_state.json"),
        serde_json::to_vec_pretty(&state)?,
    )?;
    Ok(())
}

fn start(home: &Path) -> Result<(DaemonHandle, IpcClient), Box<dyn Error>> {
    let mut cfg = DaemonConfig::new(home.to_path_buf());
    cfg.fabric = None;
    let daemon = QuetzalcoatlDaemon::start(cfg)?;
    let client = IpcClient::from_runtime_info(daemon.runtime_info(), daemon.ipc_token().to_owned());
    Ok((daemon, client))
}

fn pull_report(client: &IpcClient) -> Result<Value, Box<dyn Error>> {
    let response = serde_json::to_value(client.call(&IpcRequest::SayItPull)?)?;
    assert_eq!(response["kind"], "say_it_pull", "{response}");
    Ok(response["data"].clone())
}

fn pull_error(client: &IpcClient) -> Result<String, Box<dyn Error>> {
    let response = serde_json::to_value(client.call(&IpcRequest::SayItPull)?)?;
    assert_eq!(response["kind"], "error", "{response}");
    Ok(String::from(
        response["data"]["detail"].as_str().unwrap_or_default(),
    ))
}

fn memory_items(client: &IpcClient) -> Result<Vec<Value>, Box<dyn Error>> {
    let response = serde_json::to_value(client.call(&IpcRequest::SeaMemories {
        query: None,
        state: Some(String::from("all")),
        cursor: None,
        limit: Some(100),
    })?)?;
    assert_eq!(response["kind"], "sea_memories", "{response}");
    Ok(response["data"]["items"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

fn memory_texts(client: &IpcClient) -> Result<Vec<String>, Box<dyn Error>> {
    Ok(memory_items(client)?
        .iter()
        .filter_map(|item| item["text"].as_str().map(String::from))
        .collect())
}

fn memory_ids(client: &IpcClient) -> Result<Vec<String>, Box<dyn Error>> {
    Ok(memory_items(client)?
        .iter()
        .filter_map(|item| item["id"].as_str().map(String::from))
        .collect())
}

/// 报告三桶的优先级与最终良知一致：erased 不在良知里，kept / needs 一定在；
/// 三桶两两不相交。
fn assert_report_matches_final_state(
    report: &Value,
    client: &IpcClient,
) -> Result<(), Box<dyn Error>> {
    let erased = string_list(&report["deletion"]["erased"]);
    let kept = string_list(&report["deletion"]["kept"]);
    let needs = string_list(&report["deletion"]["needs_confirmation"]);
    let existing: BTreeSet<String> = memory_ids(client)?.into_iter().collect();
    for id in &erased {
        assert!(
            !existing.contains(id),
            "erased 编号不得仍在良知里: {id} / {report}"
        );
        assert!(!kept.contains(id), "编号同时出现在 erased 与 kept: {id}");
        assert!(!needs.contains(id), "编号同时出现在 erased 与 needs: {id}");
    }
    for id in &kept {
        assert!(existing.contains(id), "kept 编号必须仍在良知里: {id}");
        assert!(!needs.contains(id), "编号同时出现在 kept 与 needs: {id}");
    }
    for id in &needs {
        assert!(
            existing.contains(id),
            "needs_confirmation 编号必须仍在良知里: {id}"
        );
    }
    Ok(())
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

fn node_with_role<'a>(graph: &'a Value, role: &str) -> Option<&'a Value> {
    graph["nodes"]
        .as_array()?
        .iter()
        .find(|node| node["data"]["role"].as_str() == Some(role))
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

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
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

// ---------------------------------------------------------------- 验收

#[test]
fn static_v2_1_fixture_keeps_structure_and_independent_annotations() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let bytes = fixture_bytes();
    let fixture: Value = serde_json::from_slice(bytes)?;
    let long_section = fixture["nodes"]
        .as_array()
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|node| node["id"] == "c_mp2026w49_0")
                .and_then(|node| node["text"].as_str())
        })
        .ok_or("夹具缺少长章节")?;
    assert!(
        long_section.chars().count() > 4_000,
        "夹具里的长章节必须超过 4000 字符"
    );
    let fixture_root_label = fixture["nodes"].as_array().and_then(|nodes| {
        nodes
            .iter()
            .find(|node| node["kind"] == "root")
            .and_then(|node| node["label"].as_str())
    });
    assert_eq!(
        fixture_root_label,
        Some("操作系统大作业的选题"),
        "compileRecord 会把记录标题写进根节点标签"
    );

    let sha = register(&state, bytes)?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed(1, &sha))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let first = pull_report(&client)?;
    assert_eq!(first["added"], 1, "{first}");
    assert_eq!(first["cursor"], 1, "{first}");
    assert_eq!(first["legacy_retained"], 2, "{first}");
    assert_eq!(
        first["deletion"],
        json!({ "erased": [], "kept": [], "needs_confirmation": [] }),
        "纯结构导入不应伪造来源删除报告: {first}"
    );

    let graph = graph_json(&home)?;
    let record = node_with_role(&graph, "record").ok_or("缺少记录分支")?;
    assert_eq!(
        record["label"].as_str(),
        Some("操作系统大作业的选题"),
        "记录标签"
    );
    assert_eq!(
        record["meta"]["qz_sayit_source"]["session_id"].as_str(),
        Some(SESSION),
        "来源标记必须落在节点上"
    );
    let parents = record["parents"].as_array().ok_or("记录缺少父节点")?;
    assert!(parents.len() >= 2, "记录必须保留多父归属: {parents:?}");
    let project_labels: Vec<&str> = graph["nodes"]
        .as_array()
        .map(|nodes| {
            nodes
                .iter()
                .filter(|node| node["data"]["role"] == "project")
                .filter_map(|node| node["label"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        project_labels.contains(&"操作系统课程大作业"),
        "{project_labels:?}"
    );
    assert!(
        project_labels.contains(&"做点不一样的"),
        "{project_labels:?}"
    );
    let secondary_parent_edge = graph["edges"]
        .as_array()
        .and_then(|edges| {
            edges.iter().find(|edge| {
                edge["kind"] == "hierarchy"
                    && edge["weight"].as_f64() == Some(0.5)
                    && edge["to"].as_str() == record["id"].as_str()
            })
        })
        .ok_or("缺少 0.5 权重的次级父边")?;
    assert!(
        secondary_parent_edge["relation"].is_null(),
        "compileRecord 的默认次级父边不带 relation"
    );

    let section = node_with_text(&graph, long_section).ok_or("长章节必须完整存在")?;
    assert!(node_is_valid(section), "长章节必须有效");
    let items: Vec<&str> = section["children"]
        .as_array()
        .map(|children| children.iter().filter_map(|id| id.as_str()).collect())
        .unwrap_or_default();
    assert!(items.len() >= 3, "章节下应挂条目: {items:?}");

    let deadline = node_with_text(&graph, "交报告").ok_or("缺少事项条目")?;
    assert_eq!(
        deadline["data"]["role"].as_str(),
        Some("deadline"),
        "事项角色"
    );
    assert_eq!(deadline["data"]["dueAt"].as_u64(), Some(DUE_AT), "截止时间");
    assert_eq!(
        deadline["time"]["at"].as_u64(),
        Some(COMPILED_AT),
        "记录时间"
    );
    assert_eq!(
        deadline["time"]["sliceId"].as_str(),
        Some(SLICE_ID),
        "时间切片"
    );

    let edges = graph["edges"].as_array().ok_or("图缺少边")?;
    let undermines = edges
        .iter()
        .find(|edge| edge["relation"].as_str() == Some("undermines"))
        .ok_or("缺少 undermines 边")?;
    assert_eq!(undermines["kind"].as_str(), Some("link"));
    assert_eq!(undermines["polarity"].as_i64(), Some(-1));
    let supports = edges
        .iter()
        .find(|edge| edge["relation"].as_str() == Some("supports"))
        .ok_or("缺少 supports 边")?;
    assert_eq!(supports["polarity"].as_i64(), Some(1));

    let annotation = node_with_text(&graph, OWNER_NOTE_TEXT).ok_or("独立批注应保留")?;
    assert!(node_is_valid(annotation));
    assert!(
        memory_texts(&client)?.iter().any(|t| t == OWNER_NOTE_TEXT),
        "独立记忆也应保留"
    );

    // 新版快照：同一会话、不同 sha。旧投影失效，新投影有效，独立批注不动。
    let mut updated: Value = serde_json::from_slice(bytes)?;
    let new_long_section = long_section.replace("文件系统最稳", "文件系统最新版");
    if let Some(nodes) = updated["nodes"].as_array_mut() {
        for node in nodes {
            if node["id"] == "c_mp2026w49_0" {
                node["text"] = json!(new_long_section);
            }
        }
    }
    let updated_bytes = serde_json::to_vec(&updated)?;
    let updated_sha = register(&state, &updated_bytes)?;
    {
        let mut fake = lock(&state)?;
        fake.changes.push((2, edited(2, &updated_sha)));
        fake.head_rev = 2;
    }
    let second = pull_report(&client)?;
    assert_eq!(second["updated"], 1, "{second}");
    assert_eq!(second["cursor"], 2, "{second}");

    let graph = graph_json(&home)?;
    let old_section = node_with_text(&graph, long_section).ok_or("旧章节应留作历史")?;
    assert!(!node_is_valid(old_section), "旧投影必须失效");
    let new_section = node_with_text(&graph, &new_long_section).ok_or("新章节必须存在")?;
    assert!(node_is_valid(new_section), "新投影必须有效");
    let annotation = node_with_text(&graph, OWNER_NOTE_TEXT).ok_or("独立批注应保留")?;
    assert!(node_is_valid(annotation), "来源更新不得动独立批注");

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn legacy_markdown_is_retired_only_after_a_complete_structural_import() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let sha = sha256_hex(fixture_bytes());
    {
        let mut fake = lock(&state)?;
        // 变更流已存在，但快照还没写好：这次导入不完整。
        fake.changes = vec![(1, sealed(1, &sha))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;

    let detail = pull_error(&client)?;
    assert!(detail.contains("快照"), "必须报告快照缺失: {detail}");
    let before = memory_texts(&client)?;
    assert!(
        before.iter().any(|text| text == LEGACY_ALPHA_TEXT),
        "结构导入完整成功前不得清退旧 Markdown"
    );

    register(&state, fixture_bytes())?;
    let report = pull_report(&client)?;
    assert_eq!(report["added"], 1, "{report}");
    assert_eq!(report["cursor"], 1, "{report}");
    assert_eq!(report["legacy_retained"], 2, "{report}");
    let after = memory_texts(&client)?;
    assert!(
        !after.iter().any(|text| text == LEGACY_ALPHA_TEXT),
        "来源所有权可证明的旧文本必须清退: {after:?}"
    );
    assert!(
        after.iter().any(|text| text == LEGACY_REWRITTEN_TEXT),
        "用户改写过的旧文本保留作历史"
    );
    assert!(
        after.iter().any(|text| text == LEGACY_GHOST_TEXT),
        "对不上结构来源的旧文本保留并计入 legacy_retained"
    );
    assert!(
        after.iter().any(|text| text == LEGACY_FOREIGN_TEXT),
        "别的工具写下的记忆不当作 SayIt 来源独占"
    );

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn legacy_retained_is_reported_without_any_projection() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let report = pull_report(&client)?;
    assert_eq!(report["connected"], true, "{report}");
    assert_eq!(report["cursor"], 0, "{report}");
    assert_eq!(
        report["legacy_retained"], 3,
        "没有结构投影时也要统计仍保留的 SayIt 旧文本: {report}"
    );
    assert_eq!(
        report["deletion"],
        json!({ "erased": [], "kept": [], "needs_confirmation": [] }),
        "{report}"
    );
    assert!(
        memory_texts(&client)?
            .iter()
            .any(|text| text == LEGACY_ALPHA_TEXT),
        "没有结构投影前不得清退旧 Markdown"
    );

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn deletion_report_does_not_hide_memory_only_erasure() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    {
        let mut fake = lock(&state)?;
        // 这个来源没有图投影，只有依赖它的派生往事。
        fake.changes = vec![(2, deleted_for("ses_mem_only", 2))];
        fake.head_rev = 2;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let report = pull_report(&client)?;
    assert_eq!(report["cursor"], 2, "{report}");
    assert_eq!(
        report["erased"], 1,
        "只销毁派生往事也必须算一次删除，不能报 0: {report}"
    );
    let erased = string_list(&report["deletion"]["erased"]);
    assert!(
        erased.iter().any(|id| id == "sys-mem-only"),
        "删除报告不能因为只有往事被删就报 0: {report}"
    );
    assert!(
        !memory_texts(&client)?
            .iter()
            .any(|text| text == SYS_MEM_ONLY_TEXT),
        "依赖该来源的派生往事必须销毁"
    );
    assert_report_matches_final_state(&report, &client)?;

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn cross_source_deletions_remove_later_erasures_from_kept() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    {
        let mut fake = lock(&state)?;
        // 一次拉取删两个来源：A 的 plan 会把依赖 B 的往事列为 kept，随后 B 再把它销毁。
        fake.changes = vec![
            (2, deleted_for("ses_cross_a", 2)),
            (3, deleted_for("ses_cross_b", 3)),
        ];
        fake.head_rev = 3;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let report = pull_report(&client)?;
    assert_eq!(report["erased"], 2, "{report}");
    let erased = string_list(&report["deletion"]["erased"]);
    let kept = string_list(&report["deletion"]["kept"]);
    assert!(erased.iter().any(|id| id == "sys-cross-a"), "{report}");
    assert!(erased.iter().any(|id| id == "sys-cross-b"), "{report}");
    assert!(
        !kept
            .iter()
            .any(|id| id == "sys-cross-a" || id == "sys-cross-b"),
        "后一个来源销毁的往事必须从 kept 里划掉: {report}"
    );
    assert_report_matches_final_state(&report, &client)?;
    let texts = memory_texts(&client)?;
    assert!(!texts.iter().any(|text| text == SYS_CROSS_A_TEXT));
    assert!(!texts.iter().any(|text| text == SYS_CROSS_B_TEXT));

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn import_and_delete_in_one_pull_reconciles_legacy_kept() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let sha = register(&state, fixture_bytes())?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![
            (1, sealed(1, &sha)),
            (2, deleted_for("ses_unrelated_delete", 2)),
        ];
        fake.head_rev = 2;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let report = pull_report(&client)?;
    assert_eq!(report["added"], 1, "{report}");
    assert_eq!(report["legacy_retained"], 2, "{report}");
    let kept = string_list(&report["deletion"]["kept"]);
    assert!(
        !kept.iter().any(|id| id == "legacy-alpha"),
        "同一次拉取里结构导入清退的旧文本不得留在 kept: {report}"
    );
    assert!(
        !memory_texts(&client)?
            .iter()
            .any(|text| text == LEGACY_ALPHA_TEXT),
        "结构导入完整成功后旧文本必须清退"
    );
    assert_report_matches_final_state(&report, &client)?;

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn retirement_graph_save_failure_keeps_old_text_and_retry_finishes() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let sha = register(&state, fixture_bytes())?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed(1, &sha))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let first = pull_report(&client)?;
    assert_eq!(first["legacy_retained"], 2, "{first}");
    drop(daemon);

    append_legacy_memory(&home, "legacy-late", LEGACY_LATE_TEXT)?;
    let (daemon, client) = start(&home)?;
    let marker = home.join("identity/sovereign_state.json.fail");
    fs::write(&marker, b"injected")?;

    let detail = pull_error(&client)?;
    assert!(
        detail.contains("注入的写盘失败"),
        "清退落盘失败必须整次报错: {detail}"
    );
    assert_eq!(connection(&home)?["cursor"], 1, "清退失败不得推进游标");
    assert!(
        graph_text(&home)?.contains(LEGACY_LATE_TEXT),
        "图保存失败时旧正文必须还在磁盘上"
    );
    assert!(
        memory_texts(&client)?
            .iter()
            .any(|text| text == LEGACY_LATE_TEXT),
        "清退失败不得提前删掉往事"
    );

    let _ = fs::remove_file(&marker);
    let retried = pull_report(&client)?;
    assert_eq!(retried["legacy_retained"], 2, "{retried}");
    assert!(
        !graph_text(&home)?.contains(LEGACY_LATE_TEXT),
        "重试成功后图里不得残留旧正文"
    );
    assert!(
        !memory_texts(&client)?
            .iter()
            .any(|text| text == LEGACY_LATE_TEXT),
        "重试成功后往事应清退"
    );

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn deletion_clears_projection_keeps_independent_annotations_and_does_not_resurrect() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let sha = register(&state, fixture_bytes())?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed(1, &sha))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let first = pull_report(&client)?;
    assert_eq!(first["cursor"], 1, "{first}");

    let fixture: Value = serde_json::from_slice(fixture_bytes())?;
    let long_section = fixture["nodes"]
        .as_array()
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|node| node["id"] == "c_mp2026w49_0")
                .and_then(|node| node["text"].as_str())
        })
        .ok_or("夹具缺少长章节")?;

    {
        let mut fake = lock(&state)?;
        fake.changes.push((2, deleted(2)));
        fake.head_rev = 2;
    }
    let removed = pull_report(&client)?;
    assert_eq!(removed["erased"], 1, "{removed}");
    assert_eq!(removed["cursor"], 2, "{removed}");
    let erased_memory_ids = string_list(&removed["deletion"]["erased"]);
    let kept_memory_ids = string_list(&removed["deletion"]["kept"]);
    let need_confirmation = string_list(&removed["deletion"]["needs_confirmation"]);
    assert!(
        erased_memory_ids.iter().any(|id| id == "sys-alpha"),
        "删除报告必须列出系统派生销毁的往事: {removed}"
    );
    assert!(
        kept_memory_ids.iter().any(|id| id == "owner-note"),
        "删除报告必须列出保留的独立记忆: {removed}"
    );
    assert!(
        kept_memory_ids.iter().any(|id| id == "sys-other"),
        "删除报告必须列出保留的其他来源记忆: {removed}"
    );
    assert!(
        need_confirmation.iter().any(|id| id == "user-alpha"),
        "删除报告必须列出手写依赖的待确认记忆: {removed}"
    );
    assert!(
        projection_sessions(&connection(&home)?).is_empty(),
        "删除后投影应清空"
    );

    let graph = graph_json(&home)?;
    assert!(
        !graph_text(&home)?.contains(long_section),
        "删除后不得残留来源正文"
    );
    let annotation = node_with_text(&graph, OWNER_NOTE_TEXT).ok_or("独立批注应保留")?;
    assert!(node_is_valid(annotation), "来源删除不得动独立批注");
    assert!(has_tombstone(&graph, SESSION), "删除必须留无正文墓碑");

    let memories = memory_texts(&client)?;
    assert!(
        !memories.iter().any(|text| text == SYS_ALPHA_TEXT),
        "系统派生且只依赖该来源的记忆必须销毁: {memories:?}"
    );
    assert!(
        memories.iter().any(|text| text == USER_ALPHA_TEXT),
        "本人写下、显式引用该来源的记忆进入待确认，不能自动销毁"
    );
    assert!(
        memories.iter().any(|text| text == OWNER_NOTE_TEXT),
        "不依赖该来源的记忆保留"
    );
    assert!(
        memories.iter().any(|text| text == SYS_OTHER_TEXT),
        "依赖别的来源的记忆保留"
    );
    assert_report_matches_final_state(&removed, &client)?;

    // 410 重建只回放旧的 sealed 行，删除行已被清理：墓碑必须挡住复活。
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed(1, &sha))];
        fake.head_rev = 1;
    }
    let rebuilt = pull_report(&client)?;
    assert_eq!(rebuilt["rebuilt"], true, "{rebuilt}");
    assert_eq!(rebuilt["cursor"], 1, "{rebuilt}");
    assert!(
        !graph_text(&home)?.contains(long_section),
        "after=0 重建不得复活已删除正文"
    );
    assert!(
        has_tombstone(&graph_json(&home)?, SESSION),
        "重建后墓碑仍在"
    );
    assert_eq!(
        lock(&state)?
            .snapshot_requests
            .iter()
            .filter(|s| **s == sha)
            .count(),
        1,
        "墓碑来源不应在重建中再次下载快照"
    );

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}

#[test]
fn tombstones_and_cursor_survive_a_restart() -> TestResult {
    let root = common::temp_root("sayit_e2e")?;
    let home = root.join("h");
    seed_home(&home)?;
    let state = Arc::new(Mutex::new(FakeSayIt::default()));
    let base = serve(Arc::clone(&state))?;

    let sha = register(&state, fixture_bytes())?;
    {
        let mut fake = lock(&state)?;
        fake.changes = vec![(1, sealed(1, &sha))];
        fake.head_rev = 1;
    }
    quetzalcoatl_daemon::sayit_pull::connect(&home, Some(&base), "token-ok")?;
    let (daemon, client) = start(&home)?;
    let first = pull_report(&client)?;
    assert_eq!(first["cursor"], 1, "{first}");
    {
        let mut fake = lock(&state)?;
        fake.changes.push((2, deleted(2)));
        fake.head_rev = 2;
    }
    let report = pull_report(&client)?;
    assert_eq!(report["erased"], 1, "{report}");
    assert_eq!(report["cursor"], 2, "{report}");
    drop(daemon);

    let (daemon, client) = start(&home)?;
    assert_eq!(connection(&home)?["cursor"], 2, "游标必须跨重启保留");
    let graph = graph_json(&home)?;
    assert!(has_tombstone(&graph, SESSION), "墓碑必须跨重启保留");
    assert!(
        !graph_text(&home)?.contains("操作系统大作业的选题"),
        "删除后正文不得因重启回来"
    );
    let again = pull_report(&client)?;
    assert_eq!(again["cursor"], 2, "{again}");
    assert_eq!(again["erased"], 0, "{again}");

    drop(daemon);
    let _ = fs::remove_dir_all(&root);
    Ok(())
}
