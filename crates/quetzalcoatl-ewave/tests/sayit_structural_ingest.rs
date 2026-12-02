#![forbid(unsafe_code)]

//! SayIt v2.1 结构快照的准入、幂等合入与旧投影替换契约。
//!
//! 这些测试只驱动真实实现：快照用图原语按 SayIt `compile.ts` 的层级构造，
//! 合入走 `SerpentineGraph::ingest_sayit_subtree`，不另写影子逻辑。

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

use quetzalcoatl_ewave::{
    AttachOptions, BranchOptions, EdgeKind, EwaveSnapshot, GraphNode, GraphOptions, LinkOptions,
    LogicPolarity, MergeOptions, NodeId, NodeKind, ObserveOptions, SayItIngestContext,
    SayItIngestStatus, SayItSessionRecord, SerpentineGraph, TemporalInput, validate_sayit_snapshot,
};
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const SESSION_ID: &str = "ses_structural_01";
const SLICE_ID: &str = "2026-W49";
const AT_MS: u64 = 1_795_700_000_000;
const NOW_MS: u64 = 1_795_800_000_000;
const COMPILED_AT_MS: u64 = 1_795_700_500_000;
const SOURCE_KEY: &str = "qz_sayit_source";

struct Built {
    snapshot: EwaveSnapshot,
    project_a: NodeId,
    project_b: NodeId,
    record: NodeId,
    sections: Vec<NodeId>,
    items: Vec<NodeId>,
}

fn node_data(role: &str, session_id: &str) -> Value {
    json!({ "role": role, "sessionId": session_id })
}

fn time_input(slice_id: &str) -> TemporalInput {
    TemporalInput {
        at: Some(AT_MS),
        slice_id: Some(String::from(slice_id)),
        ..TemporalInput::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn build_snapshot(
    project_a_label: &str,
    project_b_label: &str,
    record_label: &str,
    section_texts: &[String],
    item_texts: &[String],
    slice_id: &str,
    emb_model_id: &str,
    emb_dim: usize,
    include_links: bool,
) -> TestResult<Built> {
    let mut graph = SerpentineGraph::new(GraphOptions {
        name: Some(format!("sayit:{SESSION_ID}")),
        emb_model_id: String::from(emb_model_id),
        emb_dim,
        auto_split: false,
        ..GraphOptions::default()
    })?;

    let project_a = graph.add_branch(BranchOptions {
        id: Some(String::from("p_a")),
        label: Some(String::from(project_a_label)),
        text: Some(format!("{project_a_label}项目")),
        data: Some(node_data("project", SESSION_ID)),
        time: Some(time_input(slice_id)),
        ..BranchOptions::default()
    })?;
    let project_b = graph.add_branch(BranchOptions {
        id: Some(String::from("p_b")),
        label: Some(String::from(project_b_label)),
        text: Some(format!("{project_b_label}项目")),
        data: Some(node_data("project", SESSION_ID)),
        time: Some(time_input(slice_id)),
        ..BranchOptions::default()
    })?;
    let record = graph.add_branch(BranchOptions {
        id: Some(String::from("r_rec")),
        label: Some(String::from(record_label)),
        text: Some(String::from("记录一句话说明")),
        data: Some(node_data("record", SESSION_ID)),
        parent: Some(project_a.id.clone()),
        time: Some(time_input(slice_id)),
        ..BranchOptions::default()
    })?;
    graph.attach(
        &record.id,
        &project_b.id,
        AttachOptions {
            primary: false,
            weight: Some(0.5),
            relation: Some(String::from("also_belongs_to")),
            meta: BTreeMap::new(),
        },
    )?;

    let mut sections = Vec::new();
    for (idx, text) in section_texts.iter().enumerate() {
        let section = graph.add_branch(BranchOptions {
            id: Some(format!("c_{idx}")),
            label: Some(format!("第{}篇", idx + 1)),
            text: Some(text.clone()),
            data: Some(node_data("section", SESSION_ID)),
            parent: Some(record.id.clone()),
            time: Some(time_input(slice_id)),
            ..BranchOptions::default()
        })?;
        sections.push(section.id);
    }

    let mut items = Vec::new();
    for (idx, text) in item_texts.iter().enumerate() {
        let parent = if sections.is_empty() {
            record.id.clone()
        } else {
            sections[idx % sections.len()].clone()
        };
        let item = graph.add(
            node_data("fact", SESSION_ID),
            ObserveOptions {
                id: Some(format!("n_{idx}")),
                text: Some(text.clone()),
                parent: Some(parent),
                time: Some(time_input(slice_id)),
                ..ObserveOptions::default()
            },
        )?;
        items.push(item.id);
    }

    if include_links && items.len() >= 2 {
        graph.link(
            &items[0],
            &items[1],
            LinkOptions {
                weight: 0.7,
                polarity: LogicPolarity::Negative,
                relation: Some(String::from("contradicts")),
                meta: BTreeMap::new(),
            },
        )?;
    }
    if include_links && items.len() >= 3 {
        graph.link(
            &items[1],
            &items[2],
            LinkOptions {
                weight: 0.9,
                polarity: LogicPolarity::Positive,
                relation: Some(String::from("supports")),
                meta: BTreeMap::new(),
            },
        )?;
    }

    let mut snapshot = graph.to_snapshot_with_emb_meta();
    snapshot
        .meta
        .get_or_insert_with(BTreeMap::new)
        .insert(String::from("handoff_version"), json!("2.1"));

    Ok(Built {
        snapshot,
        project_a: project_a.id,
        project_b: project_b.id,
        record: record.id,
        sections,
        items,
    })
}

fn default_built() -> TestResult<Built> {
    build_snapshot(
        "工作",
        "生活",
        "周记",
        &[String::from("第一篇正文"), String::from("第二篇正文")],
        &[
            String::from("条目一"),
            String::from("条目二"),
            String::from("条目三"),
        ],
        SLICE_ID,
        "sayit-embed-64d-v1",
        64,
        true,
    )
}

fn main_graph() -> TestResult<SerpentineGraph> {
    Ok(SerpentineGraph::new(GraphOptions {
        name: Some(String::from("gleanit-main")),
        auto_split: false,
        ..GraphOptions::default()
    })?)
}

fn ingest_context(snapshot_sha256: &str, change_rev: u64) -> SayItIngestContext {
    SayItIngestContext {
        sayit_user_hash: String::from("u_structural_hash"),
        slice_id: String::from(SLICE_ID),
        session_id: String::from(SESSION_ID),
        snapshot_sha256: String::from(snapshot_sha256),
        change_rev,
        compiled_at_ms: Some(COMPILED_AT_MS),
        now_ms: NOW_MS,
        merge_options: MergeOptions::default(),
    }
}

fn meta_map(snapshot: &mut EwaveSnapshot) -> &mut BTreeMap<String, Value> {
    snapshot.meta.get_or_insert_with(BTreeMap::new)
}

fn other_node<'a>(
    snapshot: &'a mut EwaveSnapshot,
    role: &str,
) -> TestResult<&'a mut quetzalcoatl_ewave::NodeSnapshot> {
    snapshot
        .nodes
        .iter_mut()
        .find(|n| n.data.get("role").and_then(Value::as_str) == Some(role))
        .ok_or_else(|| format!("快照缺少 {role} 节点").into())
}

fn set_role(snapshot: &mut EwaveSnapshot, role: &str, new_role: &str) -> TestResult {
    let node = other_node(snapshot, role)?;
    *node.data.get_mut("role").ok_or("节点缺少 role")? = json!(new_role);
    Ok(())
}

fn set_session(snapshot: &mut EwaveSnapshot, role: &str, session: &str) -> TestResult {
    let node = other_node(snapshot, role)?;
    *node.data.get_mut("sessionId").ok_or("节点缺少 sessionId")? = json!(session);
    Ok(())
}

fn source_of(meta: &BTreeMap<String, Value>) -> TestResult<&Value> {
    meta.get(SOURCE_KEY)
        .ok_or_else(|| format!("缺少 {SOURCE_KEY}").into())
}

fn assert_node_source(node: &GraphNode, rev: u64) -> TestResult {
    let source = source_of(&node.meta)?;
    assert_eq!(
        source.get("change_rev").and_then(Value::as_u64),
        Some(rev),
        "节点 {} 的来源修订错误",
        node.id
    );
    assert_eq!(
        source.get("session_id").and_then(Value::as_str),
        Some(SESSION_ID)
    );
    assert_eq!(
        source.get("slice_id").and_then(Value::as_str),
        Some(SLICE_ID)
    );
    Ok(())
}

fn parse_edge_key(key: &str) -> Option<(&str, &str, EdgeKind)> {
    let (kind, rest) = key.split_once(':')?;
    let (from, to) = rest.split_once('>')?;
    let edge_kind = match kind {
        "hierarchy" => EdgeKind::Hierarchy,
        "link" => EdgeKind::Link,
        _ => return None,
    };
    Some((from, to, edge_kind))
}

fn assert_added_edges_have_source(
    graph: &SerpentineGraph,
    keys: &[String],
    rev: u64,
) -> TestResult {
    assert!(!keys.is_empty(), "合入必须记录独占边");
    for key in keys {
        let (from, to, kind) = parse_edge_key(key).ok_or_else(|| format!("非法边键 {key}"))?;
        let edge = graph
            .edge(from, to, kind)
            .ok_or_else(|| format!("缺少边 {key}"))?;
        let source = source_of(&edge.meta)?;
        assert_eq!(
            source.get("change_rev").and_then(Value::as_u64),
            Some(rev),
            "边 {key} 的来源修订错误"
        );
    }
    Ok(())
}

fn ledger_record(graph: &SerpentineGraph) -> TestResult<SayItSessionRecord> {
    let snapshot = graph.to_snapshot();
    let root = snapshot
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::Root)
        .ok_or("缺少 root")?;
    let value = root
        .meta
        .get("qz_sayit_records")
        .ok_or("缺少 qz_sayit_records")?;
    let records: Vec<SayItSessionRecord> = serde_json::from_value(value.clone())?;
    records
        .into_iter()
        .find(|r| r.session_id == SESSION_ID)
        .ok_or_else(|| String::from("账本缺少当前会话").into())
}

#[test]
fn validate_accepts_handoff_2_1_and_returns_embedding_meta() -> TestResult {
    let built = default_built()?;
    let meta = validate_sayit_snapshot(&built.snapshot, SESSION_ID)?;
    assert_eq!(meta.emb_model_id, "sayit-embed-64d-v1");
    assert_eq!(meta.emb_dim, 64);

    // handoff 2.1 的 version=1 兼容分支也必须放行。
    let mut legacy_version = built.snapshot.clone();
    legacy_version.version = 1;
    let legacy_meta = validate_sayit_snapshot(&legacy_version, SESSION_ID)?;
    assert_eq!(legacy_meta, meta);
    Ok(())
}

#[test]
fn validate_rejects_bad_format_version_handoff_and_embedding_meta() -> TestResult {
    let built = default_built()?;

    let mut bad_format = built.snapshot.clone();
    bad_format.format = String::from("not-ewave");
    assert!(validate_sayit_snapshot(&bad_format, SESSION_ID).is_err());

    let mut bad_version = built.snapshot.clone();
    bad_version.version = 3;
    assert!(validate_sayit_snapshot(&bad_version, SESSION_ID).is_err());

    let mut missing_handoff = built.snapshot.clone();
    missing_handoff
        .meta
        .get_or_insert_with(BTreeMap::new)
        .remove("handoff_version");
    assert!(validate_sayit_snapshot(&missing_handoff, SESSION_ID).is_err());

    let mut old_handoff = built.snapshot.clone();
    meta_map(&mut old_handoff).insert(String::from("handoff_version"), json!("2.0"));
    assert!(validate_sayit_snapshot(&old_handoff, SESSION_ID).is_err());

    let mut missing_model = built.snapshot.clone();
    missing_model
        .meta
        .get_or_insert_with(BTreeMap::new)
        .remove("emb_model_id");
    assert!(validate_sayit_snapshot(&missing_model, SESSION_ID).is_err());

    let mut empty_model = built.snapshot.clone();
    meta_map(&mut empty_model).insert(String::from("emb_model_id"), json!(""));
    assert!(validate_sayit_snapshot(&empty_model, SESSION_ID).is_err());

    let mut missing_dim = built.snapshot.clone();
    missing_dim
        .meta
        .get_or_insert_with(BTreeMap::new)
        .remove("emb_dim");
    assert!(validate_sayit_snapshot(&missing_dim, SESSION_ID).is_err());

    let mut zero_dim = built.snapshot.clone();
    meta_map(&mut zero_dim).insert(String::from("emb_dim"), json!(0));
    assert!(validate_sayit_snapshot(&zero_dim, SESSION_ID).is_err());

    Ok(())
}

#[test]
fn validate_rejects_record_count_session_mismatch_and_unknown_role() -> TestResult {
    let built = default_built()?;

    let mut no_record = built.snapshot.clone();
    set_role(&mut no_record, "record", "section")?;
    assert!(validate_sayit_snapshot(&no_record, SESSION_ID).is_err());

    let mut two_records = built.snapshot.clone();
    set_role(&mut two_records, "project", "record")?;
    assert!(validate_sayit_snapshot(&two_records, SESSION_ID).is_err());

    let mut wrong_session = built.snapshot.clone();
    set_session(&mut wrong_session, "section", "ses_other")?;
    assert!(validate_sayit_snapshot(&wrong_session, SESSION_ID).is_err());

    let mut unknown_role = built.snapshot.clone();
    set_role(&mut unknown_role, "section", "alien")?;
    assert!(validate_sayit_snapshot(&unknown_role, SESSION_ID).is_err());

    Ok(())
}

#[test]
fn ingest_preserves_projects_record_sections_items_multi_parent_time_and_polarities() -> TestResult
{
    let built = default_built()?;
    let mut graph = main_graph()?;

    let ingest =
        graph.ingest_sayit_subtree(built.snapshot.clone(), ingest_context("sha_v1", 11))?;
    assert_eq!(ingest.status, SayItIngestStatus::IngestedNew);
    let merge = ingest.merge_result.ok_or("首次导入必须返回 MergeResult")?;

    let project_a = merge
        .node_map
        .get(&built.project_a)
        .ok_or("缺少 project_a 映射")?;
    let project_b = merge
        .node_map
        .get(&built.project_b)
        .ok_or("缺少 project_b 映射")?;
    let record_id = merge
        .node_map
        .get(&built.record)
        .ok_or("缺少 record 映射")?;
    assert_ne!(project_a, project_b);

    let record = graph.get(record_id).ok_or("缺少 record 节点")?;
    assert_eq!(record.kind, NodeKind::Branch);
    assert_eq!(
        record.data.get("role").and_then(Value::as_str),
        Some("record")
    );
    assert_eq!(record.label.as_deref(), Some("周记"));
    assert_eq!(record.parents.len(), 2, "记录必须保留两个项目父节点");
    assert_eq!(record.primary_parent.as_deref(), Some(project_a.as_str()));
    assert!(
        (graph
            .edge(project_b, record_id, EdgeKind::Hierarchy)
            .ok_or("缺少次级归属边")?
            .weight
            - 0.5)
            .abs()
            < 1e-12
    );

    for (idx, source_section) in built.sections.iter().enumerate() {
        let mapped = merge
            .node_map
            .get(source_section)
            .ok_or("缺少 section 映射")?;
        let section = graph.get(mapped).ok_or("缺少 section 节点")?;
        assert_eq!(section.kind, NodeKind::Branch);
        assert_eq!(
            section.data.get("role").and_then(Value::as_str),
            Some("section")
        );
        assert_eq!(
            section.text.as_deref(),
            Some(format!("第{}篇正文", ["一", "二"][idx]).as_str())
        );
        assert_eq!(section.time.slice_id, SLICE_ID);
        assert_eq!(section.time.at, AT_MS);
    }

    assert_eq!(built.items.len(), 3);
    for (idx, source_item) in built.items.iter().enumerate() {
        let mapped = merge.node_map.get(source_item).ok_or("缺少 item 映射")?;
        let item = graph.get(mapped).ok_or("缺少 item 节点")?;
        assert_eq!(item.kind, NodeKind::Leaf);
        assert_eq!(item.time.slice_id, SLICE_ID);
        assert_eq!(
            item.text.as_deref(),
            Some(format!("条目{}", ["一", "二", "三"][idx]).as_str())
        );
    }

    let item_0 = merge.node_map.get(&built.items[0]).ok_or("缺少条目一")?;
    let item_1 = merge.node_map.get(&built.items[1]).ok_or("缺少条目二")?;
    let item_2 = merge.node_map.get(&built.items[2]).ok_or("缺少条目三")?;
    let negative = graph
        .edge(item_0, item_1, EdgeKind::Link)
        .ok_or("缺少负向逻辑边")?;
    assert_eq!(negative.polarity, LogicPolarity::Negative);
    assert!((negative.weight - 0.7).abs() < 1e-12);
    assert_eq!(negative.relation.as_deref(), Some("contradicts"));
    let positive = graph
        .edge(item_1, item_2, EdgeKind::Link)
        .ok_or("缺少正向逻辑边")?;
    assert_eq!(positive.polarity, LogicPolarity::Positive);
    assert!((positive.weight - 0.9).abs() < 1e-12);

    for branch in &merge.added_branches {
        let node = graph.get(&branch.id).ok_or("新增分支丢失")?;
        assert_node_source(node, 11)?;
    }
    for leaf in &merge.added_leaves {
        let node = graph.get(&leaf.id).ok_or("新增叶子丢失")?;
        assert_node_source(node, 11)?;
    }
    assert_added_edges_have_source(&graph, &merge.added_edge_keys, 11)?;

    let ledger = ledger_record(&graph)?;
    assert_eq!(ledger.change_rev, 11);
    assert_eq!(ledger.compiled_at_ms, Some(COMPILED_AT_MS));
    assert_eq!(ledger.snapshot_sha256, "sha_v1");
    assert_eq!(
        ledger.exclusive_node_ids.len(),
        merge.added_branches.len() + merge.added_leaves.len()
    );
    assert_eq!(ledger.exclusive_edge_keys, merge.added_edge_keys);

    graph.verify_strict()?;
    Ok(())
}

#[test]
fn same_snapshot_sha_is_strictly_idempotent() -> TestResult {
    let built = default_built()?;
    let mut graph = main_graph()?;

    let first =
        graph.ingest_sayit_subtree(built.snapshot.clone(), ingest_context("sha_same", 21))?;
    assert_eq!(first.status, SayItIngestStatus::IngestedNew);
    let nodes_after_first = graph.size();
    let edges_after_first = graph.edges_for(None, None, None).len();

    let second = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_same", 21))?;
    assert_eq!(second.status, SayItIngestStatus::DuplicateNoOp);
    assert!(second.merge_result.is_none());
    assert!(second.invalidated_node_ids.is_empty());
    assert_eq!(graph.size(), nodes_after_first);
    assert_eq!(graph.edges_for(None, None, None).len(), edges_after_first);

    graph.verify_strict()?;
    Ok(())
}

#[test]
fn new_snapshot_sha_invalidates_old_exclusive_projection_but_keeps_shared_branch() -> TestResult {
    let mut graph = main_graph()?;
    let shared = graph.add_branch(BranchOptions {
        id: Some(String::from("shared_project")),
        label: Some(String::from("工作")),
        text: Some(String::from("用户自己的项目分支")),
        data: Some(json!({ "role": "project" })),
        time: Some(time_input(SLICE_ID)),
        ..BranchOptions::default()
    })?;
    let user_note = graph.add(
        json!({ "role": "fact" }),
        ObserveOptions {
            id: Some(String::from("user_note")),
            text: Some(String::from("本人独立批注")),
            parent: Some(shared.id.clone()),
            time: Some(time_input(SLICE_ID)),
            ..ObserveOptions::default()
        },
    )?;

    let v1 = default_built()?;
    let ingest_v1 = graph.ingest_sayit_subtree(v1.snapshot, ingest_context("sha_v1", 31))?;
    assert_eq!(ingest_v1.status, SayItIngestStatus::IngestedNew);
    let merge_v1 = ingest_v1.merge_result.ok_or("v1 缺少 MergeResult")?;
    assert_eq!(
        merge_v1.node_map.get(&v1.project_a),
        Some(&shared.id),
        "同标签同粒度项目分支应复用主图既有分支"
    );
    let old_record = merge_v1
        .node_map
        .get(&v1.record)
        .ok_or("缺少旧 record")?
        .clone();
    let old_sections: Vec<NodeId> = v1
        .sections
        .iter()
        .map(|id| merge_v1.node_map.get(id).cloned().unwrap_or_default())
        .collect();
    assert!(old_sections.iter().all(|id| !id.is_empty()));
    let old_items: Vec<NodeId> = v1
        .items
        .iter()
        .map(|id| merge_v1.node_map.get(id).cloned().unwrap_or_default())
        .collect();
    assert!(old_items.iter().all(|id| !id.is_empty()));
    assert!(
        graph
            .edge(&old_items[0], &old_items[1], EdgeKind::Link)
            .is_some()
    );

    let v2 = build_snapshot(
        "健康",
        "旅行",
        "周记",
        &[String::from("第一篇新正文"), String::from("第二篇新正文")],
        &[String::from("新条目一"), String::from("新条目二")],
        SLICE_ID,
        "sayit-embed-64d-v1",
        64,
        true,
    )?;
    let ingest_v2 = graph.ingest_sayit_subtree(v2.snapshot, ingest_context("sha_v2", 32))?;
    assert_eq!(ingest_v2.status, SayItIngestStatus::RefiledUpdated);

    for old in [&old_record]
        .into_iter()
        .chain(old_sections.iter())
        .chain(old_items.iter())
    {
        assert!(
            ingest_v2.invalidated_node_ids.contains(old),
            "旧独占节点 {old} 必须被双时态失效"
        );
        assert!(
            !graph.get(old).ok_or("旧节点应保留历史")?.is_valid(),
            "旧独占节点 {old} 必须已失效"
        );
    }

    assert!(
        graph
            .edge(&old_items[0], &old_items[1], EdgeKind::Link)
            .is_none(),
        "旧来源的逻辑边必须移除"
    );
    assert_eq!(
        graph
            .get(&old_record)
            .ok_or("旧记录仍应保留")?
            .parents
            .as_slice(),
        std::slice::from_ref(&shared.id),
        "旧记录的次级归属边必须移除，主归属历史保留"
    );

    assert!(
        graph.get(&shared.id).ok_or("共享分支丢失")?.is_valid(),
        "共享项目分支不得因来源重编译而失效"
    );
    assert!(
        graph.get(&user_note.id).ok_or("用户批注丢失")?.is_valid(),
        "用户独立批注必须保持有效"
    );

    let merge_v2 = ingest_v2.merge_result.ok_or("v2 缺少 MergeResult")?;
    let new_record = merge_v2.node_map.get(&v2.record).ok_or("缺少新 record")?;
    assert_ne!(new_record, &old_record, "新记录不得并入已失效的旧投影");
    assert!(
        graph.get(new_record).ok_or("新记录丢失")?.is_valid(),
        "新记录必须有效"
    );
    for (idx, source_section) in v2.sections.iter().enumerate() {
        let mapped = merge_v2
            .node_map
            .get(source_section)
            .ok_or("缺少新 section")?;
        assert_ne!(mapped, &old_sections[idx], "同标签篇章不得并入旧失效投影");
        assert!(graph.get(mapped).ok_or("新篇章丢失")?.is_valid());
    }
    for branch in &merge_v2.added_branches {
        assert_node_source(graph.get(&branch.id).ok_or("新分支丢失")?, 32)?;
    }
    for leaf in &merge_v2.added_leaves {
        assert_node_source(graph.get(&leaf.id).ok_or("新叶子丢失")?, 32)?;
    }

    graph.verify_strict()?;
    Ok(())
}

#[test]
fn same_label_user_record_branch_is_not_merged_and_source_text_is_kept() -> TestResult {
    let mut graph = main_graph()?;
    let user_project = graph.add_branch(BranchOptions {
        id: Some(String::from("user_project")),
        label: Some(String::from("工作")),
        text: Some(String::from("用户自己的项目分支")),
        data: Some(json!({ "role": "project" })),
        time: Some(time_input(SLICE_ID)),
        ..BranchOptions::default()
    })?;
    let user_record = graph.add_branch(BranchOptions {
        id: Some(String::from("user_record")),
        label: Some(String::from("周记")),
        text: Some(String::from("用户自己写的记录正文")),
        parent: Some(user_project.id.clone()),
        data: Some(json!({ "role": "record" })),
        time: Some(time_input(SLICE_ID)),
        ..BranchOptions::default()
    })?;

    let built = default_built()?;
    let ingest =
        graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_user_label", 71))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;

    assert_eq!(
        merge.node_map.get(&built.project_a),
        Some(&user_project.id),
        "项目分支允许跨会话共享，仍需复用用户项目"
    );
    let source_record = merge
        .node_map
        .get(&built.record)
        .ok_or("缺少来源记录映射")?;
    assert_ne!(
        source_record, &user_record.id,
        "同标签但无 sessionId 的用户记录分支不得吞并来源记录"
    );
    assert_eq!(
        graph
            .get(source_record)
            .ok_or("来源记录丢失")?
            .text
            .as_deref(),
        Some("记录一句话说明"),
        "来源记录正文不得因同名用户分支而静默丢失"
    );
    assert_eq!(
        graph
            .get(&user_record.id)
            .ok_or("用户记录丢失")?
            .text
            .as_deref(),
        Some("用户自己写的记录正文"),
        "用户自己的正文必须原样保留"
    );
    assert!(
        graph.get(&user_record.id).ok_or("用户记录丢失")?.is_valid(),
        "用户记录分支不得被来源重编译失效"
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn ledger_accumulates_exclusive_nodes_and_edges_across_revisions() -> TestResult {
    let mut graph = main_graph()?;
    let v1 = default_built()?;
    let ingest_v1 =
        graph.ingest_sayit_subtree(v1.snapshot, ingest_context("sha_cumulative_v1", 81))?;
    let merge_v1 = ingest_v1.merge_result.ok_or("v1 缺少 MergeResult")?;
    let v1_node_ids: Vec<NodeId> = merge_v1
        .added_branches
        .iter()
        .chain(merge_v1.added_leaves.iter())
        .map(|node| node.id.clone())
        .collect();
    let v1_edge_keys = merge_v1.added_edge_keys.clone();
    let ledger_v1 = ledger_record(&graph)?;
    assert_eq!(
        ledger_v1
            .exclusive_node_ids
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .len(),
        ledger_v1.exclusive_node_ids.len(),
        "首版账本不得重复"
    );

    let v2 = build_snapshot(
        "健康",
        "旅行",
        "周记",
        &[String::from("第一篇新正文")],
        &[String::from("新条目一")],
        SLICE_ID,
        "sayit-embed-64d-v1",
        64,
        true,
    )?;
    let ingest_v2 =
        graph.ingest_sayit_subtree(v2.snapshot, ingest_context("sha_cumulative_v2", 82))?;
    let merge_v2 = ingest_v2.merge_result.ok_or("v2 缺少 MergeResult")?;
    let v2_node_ids: Vec<NodeId> = merge_v2
        .added_branches
        .iter()
        .chain(merge_v2.added_leaves.iter())
        .map(|node| node.id.clone())
        .collect();
    let v2_edge_keys = merge_v2.added_edge_keys.clone();

    let ledger_v2 = ledger_record(&graph)?;
    for id in v1_node_ids.iter().chain(v2_node_ids.iter()) {
        assert!(
            ledger_v2.exclusive_node_ids.contains(id),
            "两版来源节点 {id} 都必须留在累计账本中"
        );
    }
    for key in v1_edge_keys.iter().chain(v2_edge_keys.iter()) {
        assert!(
            ledger_v2.exclusive_edge_keys.contains(key),
            "两版来源边 {key} 都必须留在累计账本中"
        );
    }
    let node_set: BTreeSet<&NodeId> = ledger_v2.exclusive_node_ids.iter().collect();
    assert_eq!(
        node_set.len(),
        ledger_v2.exclusive_node_ids.len(),
        "累计节点集合不得重复"
    );
    let edge_set: BTreeSet<&String> = ledger_v2.exclusive_edge_keys.iter().collect();
    assert_eq!(
        edge_set.len(),
        ledger_v2.exclusive_edge_keys.len(),
        "累计边集合不得重复"
    );

    // 旧版逻辑边已从图里移除，但账本仍保留键供 Task 3 枚举。
    let old_edge_key = v1_edge_keys
        .iter()
        .find(|key| key.starts_with("link:"))
        .ok_or("v1 缺少逻辑边键")?;
    assert!(
        ledger_v2.exclusive_edge_keys.contains(old_edge_key),
        "已删除的旧来源边键必须继续留在账本"
    );

    // 确定性：同 sha 幂等重放不改变累计账本。
    let ledger_before_replay = ledger_v2.clone();
    let replay = graph.ingest_sayit_subtree(
        build_snapshot(
            "健康",
            "旅行",
            "周记",
            &[String::from("第一篇新正文")],
            &[String::from("新条目一")],
            SLICE_ID,
            "sayit-embed-64d-v1",
            64,
            true,
        )?
        .snapshot,
        ingest_context("sha_cumulative_v2", 82),
    )?;
    assert_eq!(replay.status, SayItIngestStatus::DuplicateNoOp);
    assert_eq!(ledger_record(&graph)?, ledger_before_replay);

    graph.verify_strict()?;
    Ok(())
}

#[test]
fn refile_removes_invalidated_offline_nodes_from_pending_reembed() -> TestResult {
    let mut graph = main_graph()?;
    graph.set_embedder_online(false);

    let v1 = default_built()?;
    let ingest_v1 =
        graph.ingest_sayit_subtree(v1.snapshot, ingest_context("sha_pending_v1", 91))?;
    let merge_v1 = ingest_v1.merge_result.ok_or("v1 缺少 MergeResult")?;
    let old_node_ids: Vec<NodeId> = merge_v1
        .added_branches
        .iter()
        .chain(merge_v1.added_leaves.iter())
        .map(|node| node.id.clone())
        .collect();
    assert!(
        old_node_ids
            .iter()
            .all(|id| graph.pending_reembed_ids().contains(id)),
        "离线首版节点应全部进入待重算队列"
    );

    let v2 = build_snapshot(
        "健康",
        "旅行",
        "周记",
        &[String::from("第一篇新正文")],
        &[String::from("新条目一")],
        SLICE_ID,
        "sayit-embed-64d-v1",
        64,
        true,
    )?;
    let ingest_v2 =
        graph.ingest_sayit_subtree(v2.snapshot, ingest_context("sha_pending_v2", 92))?;
    assert_eq!(ingest_v2.status, SayItIngestStatus::RefiledUpdated);
    assert!(
        old_node_ids
            .iter()
            .all(|id| !graph.pending_reembed_ids().contains(id)),
        "失效的旧版节点必须从待重算队列移除"
    );
    assert!(
        !graph.pending_reembed_ids().is_empty(),
        "新版离线节点仍应等待补算"
    );
    assert_eq!(graph.verify(), Vec::<String>::new());

    graph.set_embedder_online(true);
    let count = graph.reembed_pending()?;
    assert!(count >= 1);
    assert!(graph.pending_reembed_ids().is_empty());
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn section_text_longer_than_4000_chars_is_preserved_verbatim() -> TestResult {
    let long_text = "超长章节".repeat(1_100);
    assert!(long_text.chars().count() > 4_000);
    let built = build_snapshot(
        "工作",
        "生活",
        "长文记录",
        std::slice::from_ref(&long_text),
        &[String::from("条目")],
        SLICE_ID,
        "sayit-embed-64d-v1",
        64,
        false,
    )?;
    let mut graph = main_graph()?;
    let ingest = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_long", 41))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;
    let section_id = merge
        .node_map
        .get(&built.sections[0])
        .ok_or("缺少 section")?;
    let section = graph.get(section_id).ok_or("缺少 section 节点")?;
    assert_eq!(section.text.as_deref(), Some(long_text.as_str()));
    assert_eq!(
        section.text.as_ref().map_or(0, |s| s.chars().count()),
        long_text.chars().count()
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn foreign_8d_vectors_are_stripped_and_queued_for_reembed_without_dimension_error() -> TestResult {
    let built = build_snapshot(
        "工作",
        "生活",
        "异源记录",
        &[String::from("异源篇章")],
        &[String::from("异源条目")],
        SLICE_ID,
        "sayit-foreign-8d-v1",
        8,
        false,
    )?;
    let mut graph = main_graph()?;
    graph.set_embedder_online(false);

    let ingest = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_8d", 51))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;
    assert!(merge.alignment.used_offline_lexical_fallback);
    assert!(!merge.queued_reembed_ids.is_empty());
    let section_id = merge
        .node_map
        .get(&built.sections[0])
        .ok_or("缺少 section")?;
    assert!(
        graph
            .get(section_id)
            .ok_or("缺少 section 节点")?
            .embedding
            .is_none(),
        "离线异源向量应先剥离而不是触发维度错误"
    );
    assert!(!graph.pending_reembed_ids().is_empty());
    graph.verify_strict()?;

    graph.set_embedder_online(true);
    let count = graph.reembed_pending()?;
    assert!(count >= 1);
    assert!(graph.pending_reembed_ids().is_empty());
    assert_eq!(
        graph
            .get(section_id)
            .ok_or("缺少 section 节点")?
            .embedding
            .as_ref()
            .map(Vec::len),
        Some(64)
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn rejected_snapshot_leaves_graph_bytes_unchanged() -> TestResult {
    let mut graph = main_graph()?;
    graph.add_branch(BranchOptions {
        id: Some(String::from("existing")),
        label: Some(String::from("既有分支")),
        text: Some(String::from("既有正文")),
        data: Some(json!({ "role": "project" })),
        ..BranchOptions::default()
    })?;
    let before = graph.to_json_v2()?;

    let built = default_built()?;
    let mut invalid = built.snapshot;
    set_session(&mut invalid, "section", "ses_other")?;
    let result = graph.ingest_sayit_subtree(invalid, ingest_context("sha_bad", 61));
    assert!(result.is_err(), "会话不匹配的快照必须拒绝");
    assert_eq!(graph.to_json_v2()?, before, "拒绝后图必须逐字节不变");
    graph.verify_strict()?;
    Ok(())
}
