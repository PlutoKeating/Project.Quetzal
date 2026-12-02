#![forbid(unsafe_code)]

//! SayIt 来源删除、墓碑与 provenance 依赖契约。
//!
//! 删除只清来源账本里可证明属于该来源的节点与边；共享项目分支、用户独立批注与
//! 无依赖的记忆保留。墓碑只留标识、快照哈希与删除时刻，不再携带任何正文。

use std::collections::BTreeMap;
use std::error::Error;

use quetzalcoatl_crypto::AccountRootKey;
use quetzalcoatl_ewave::{
    AttachOptions, Authority, BranchOptions, Conscience, ConscienceManifest, EdgeKind,
    EwaveSnapshot, FocusConfig, GraphNode, GraphOptions, LinkOptions, LockActor, LockMode,
    LogicPolarity, MemoryEntry, MemoryKind, MergeOptions, MergeResult, Mutability, NodeId,
    ObserveOptions, ProvenanceRecord, SayItIngestContext, SayItIngestStatus, SayItSourceKey,
    SerpentineGraph, SourceDeletionPlan, SourceDependency, TemporalInput,
};
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const SESSION_ID: &str = "ses_delete_01";
const SLICE_ID: &str = "2026-W49";
const USER_HASH: &str = "u_delete_hash";
const AT_MS: u64 = 1_795_700_000_000;
const NOW_MS: u64 = 1_795_800_000_000;
const ERASE_MS: u64 = 1_795_900_000_000;
const COMPILED_AT_MS: u64 = 1_795_700_500_000;
const SOURCE_KEY: &str = "qz_sayit_source";

struct Built {
    snapshot: EwaveSnapshot,
    project_a: NodeId,
    project_b: NodeId,
    record: NodeId,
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
    include_links: bool,
) -> TestResult<Built> {
    let mut graph = SerpentineGraph::new(GraphOptions {
        name: Some(format!("sayit:{SESSION_ID}")),
        emb_model_id: String::from("sayit-embed-64d-v1"),
        emb_dim: 64,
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
        true,
    )
}

fn second_built() -> TestResult<Built> {
    build_snapshot(
        "健康",
        "旅行",
        "周记",
        &[String::from("第一篇新正文")],
        &[String::from("新条目一"), String::from("新条目二")],
        SLICE_ID,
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
        sayit_user_hash: String::from(USER_HASH),
        slice_id: String::from(SLICE_ID),
        session_id: String::from(SESSION_ID),
        snapshot_sha256: String::from(snapshot_sha256),
        change_rev,
        compiled_at_ms: Some(COMPILED_AT_MS),
        now_ms: NOW_MS,
        merge_options: MergeOptions::default(),
    }
}

fn source_key() -> SayItSourceKey {
    SayItSourceKey {
        user_hash: String::from(USER_HASH),
        slice_id: String::from(SLICE_ID),
        session_id: String::from(SESSION_ID),
    }
}

fn mapped(merge: &MergeResult, id: &str) -> TestResult<NodeId> {
    merge
        .node_map
        .get(id)
        .cloned()
        .ok_or_else(|| format!("缺少节点映射 {id}").into())
}

fn added_ids(merge: &MergeResult) -> Vec<NodeId> {
    merge
        .added_branches
        .iter()
        .chain(merge.added_leaves.iter())
        .map(|node| node.id.clone())
        .collect()
}

fn assert_unit_embedding(node: &GraphNode, vector: &[f64]) {
    assert!(
        vector
            .first()
            .is_some_and(|first| (*first - 1.0).abs() < 1e-12)
            && vector.iter().skip(1).all(|value| value.abs() < 1e-12),
        "节点 {} 向量必须替换为单位向量: {vector:?}",
        node.id
    );
}

fn assert_redacted(graph: &SerpentineGraph, id: &NodeId) -> TestResult {
    let node = graph
        .get(id)
        .ok_or_else(|| format!("节点 {id} 应保留墓碑拓扑"))?;
    assert!(!node.is_valid(), "节点 {id} 必须失效");
    assert!(node.text.is_none(), "节点 {id} 正文必须清空");
    assert!(node.label.is_none(), "节点 {id} 标签必须清空");
    assert_eq!(node.data, Value::Null, "节点 {id} 数据必须清空");
    assert!(node.meta.is_empty(), "节点 {id} 元数据必须清空");
    // 没有向量的节点（离线剥离/分支占位）不伪装成单位向量；有向量时必须已替换。
    if let Some(vector) = &node.embedding {
        assert_unit_embedding(node, vector);
    }
    Ok(())
}

fn memory(id: &str, written_by: &str, dependencies: Vec<SourceDependency>) -> MemoryEntry {
    MemoryEntry {
        id: String::from(id),
        kind: MemoryKind::Fact,
        topic: None,
        content: String::from("一条往事"),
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
            source_event_ids: vec![String::from("event")],
            model: None,
            supersedes: None,
            dependencies,
        },
    }
}

fn conscience_with(memories: Vec<MemoryEntry>) -> TestResult<Conscience> {
    let root_key = AccountRootKey::from_bytes([0x42u8; 32]);
    let manifest = ConscienceManifest::sign_with_root(&root_key, &[], &[], NOW_MS)?;
    Ok(Conscience {
        schema_version: String::from("ewave-conscience/v1"),
        root_directives: Vec::new(),
        operator_directives: Vec::new(),
        manifest,
        identity: Vec::new(),
        values: Vec::new(),
        relationships: Vec::new(),
        memories,
        focus: FocusConfig::default(),
        grants_given: Vec::new(),
        grants_received: Vec::new(),
        episodes: Vec::new(),
        peer_links: BTreeMap::new(),
        pending_disclosures: Vec::new(),
    })
}

fn sayit_dependency(object_id: &str, snapshot_sha256: Option<&str>) -> SourceDependency {
    SourceDependency {
        product: String::from("sayit"),
        account_hash: Some(String::from(USER_HASH)),
        object_id: String::from(object_id),
        revision: 7,
        snapshot_sha256: snapshot_sha256.map(String::from),
    }
}

#[test]
fn erase_redacts_old_revision_nodes_from_the_cumulative_ledger() -> TestResult {
    let mut graph = main_graph()?;
    let v1 = default_built()?;
    let first = graph.ingest_sayit_subtree(v1.snapshot, ingest_context("sha_del_v1", 11))?;
    assert_eq!(first.status, SayItIngestStatus::IngestedNew);
    let merge_v1 = first.merge_result.ok_or("v1 缺少 MergeResult")?;
    let old_ids = added_ids(&merge_v1);

    // 首版节点仍有正文。
    for id in &old_ids {
        assert!(
            graph.get(id).ok_or("v1 节点丢失")?.text.is_some()
                || graph.get(id).ok_or("v1 节点丢失")?.label.is_some()
        );
    }

    let v2 = second_built()?;
    let second = graph.ingest_sayit_subtree(v2.snapshot, ingest_context("sha_del_v2", 12))?;
    assert_eq!(second.status, SayItIngestStatus::RefiledUpdated);
    let merge_v2 = second.merge_result.ok_or("v2 缺少 MergeResult")?;
    let new_ids = added_ids(&merge_v2);

    // 旧版已失效但正文还在，来源删除必须把累计账本里的旧版一并清掉。
    assert!(
        !graph.get(&old_ids[0]).ok_or("旧节点丢失")?.is_valid(),
        "旧版节点应已失效"
    );
    assert!(graph.get(&old_ids[0]).ok_or("旧节点丢失")?.text.is_some());

    let result = graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    for id in old_ids.iter().chain(new_ids.iter()) {
        assert!(
            result.redacted_node_ids.contains(id),
            "累计账本里的来源节点 {id} 必须被抹除"
        );
        assert_redacted(&graph, id)?;
    }
    assert_eq!(result.tombstone.snapshot_sha256, "sha_del_v2");
    assert_eq!(result.tombstone.deleted_at_ms, ERASE_MS);
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn a_user_recreated_edge_with_the_same_endpoints_survives_source_erase() -> TestResult {
    let mut graph = main_graph()?;
    let built = default_built()?;
    let ingest = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_edge", 21))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;
    let item_0 = mapped(&merge, &built.items[0])?;
    let item_1 = mapped(&merge, &built.items[1])?;
    let key = format!("link:{item_0}>{item_1}");
    assert!(
        merge.added_edge_keys.contains(&key),
        "来源逻辑边必须在独占账本里"
    );

    // 用户删掉来源边后自己在同一对端点上重建一条。
    graph.unlink(&item_0, &item_1)?;
    graph.link(
        &item_0,
        &item_1,
        LinkOptions {
            weight: 0.6,
            polarity: LogicPolarity::Positive,
            relation: Some(String::from("user_made")),
            meta: BTreeMap::new(),
        },
    )?;
    assert!(
        !graph
            .edge(&item_0, &item_1, EdgeKind::Link)
            .ok_or("用户边丢失")?
            .meta
            .contains_key(SOURCE_KEY),
        "用户重建的边不应带来源标记"
    );

    let result = graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    assert!(
        !result.removed_edge_keys.contains(&key),
        "只凭端点键不得删除用户重建的边"
    );
    assert!(
        graph.edge(&item_0, &item_1, EdgeKind::Link).is_some(),
        "用户重建的同端点边必须在来源删除后保留"
    );
    assert_eq!(
        graph
            .edge(&item_0, &item_1, EdgeKind::Link)
            .ok_or("用户边丢失")?
            .relation
            .as_deref(),
        Some("user_made")
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn a_shared_project_branch_survives_source_erase() -> TestResult {
    let mut graph = main_graph()?;
    let built = default_built()?;
    let ingest = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_shared", 31))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;
    let project = mapped(&merge, &built.project_a)?;

    // 来源项目分支后来挂了用户自己的批注：它已经变成共享分支。
    let note = graph.add(
        json!({ "role": "fact" }),
        ObserveOptions {
            id: Some(String::from("user_note_shared")),
            text: Some(String::from("本人挂在这个项目下的独立批注")),
            parent: Some(project.clone()),
            time: Some(time_input(SLICE_ID)),
            ..ObserveOptions::default()
        },
    )?;

    let result = graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    assert!(
        !result.redacted_node_ids.contains(&project),
        "仍有有效用户子节点的共享项目分支不得抹除"
    );
    let shared = graph.get(&project).ok_or("共享项目分支丢失")?;
    assert!(shared.is_valid(), "共享项目分支必须保持有效");
    assert_eq!(shared.text.as_deref(), Some("工作项目"));
    assert!(
        graph.get(&note.id).ok_or("用户批注丢失")?.is_valid(),
        "用户独立批注必须保持有效"
    );
    assert_eq!(
        graph.get(&note.id).ok_or("用户批注丢失")?.text.as_deref(),
        Some("本人挂在这个项目下的独立批注")
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn independent_annotations_survive_revision_update_and_source_erase() -> TestResult {
    let mut graph = main_graph()?;
    let v1 = default_built()?;
    let first = graph.ingest_sayit_subtree(v1.snapshot, ingest_context("sha_ann_v1", 41))?;
    let merge_v1 = first.merge_result.ok_or("v1 缺少 MergeResult")?;
    let old_item = mapped(&merge_v1, &v1.items[0])?;

    let note = graph.add(
        json!({ "role": "fact" }),
        ObserveOptions {
            id: Some(String::from("user_annotation")),
            text: Some(String::from("本人独立批注：这条值得再核对")),
            time: Some(time_input(SLICE_ID)),
            ..ObserveOptions::default()
        },
    )?;
    graph.link(
        &note.id,
        &old_item,
        LinkOptions {
            weight: 0.5,
            polarity: LogicPolarity::Positive,
            relation: Some(String::from("annotates")),
            meta: BTreeMap::new(),
        },
    )?;

    let v2 = second_built()?;
    let second = graph.ingest_sayit_subtree(v2.snapshot, ingest_context("sha_ann_v2", 42))?;
    assert_eq!(second.status, SayItIngestStatus::RefiledUpdated);
    assert!(
        graph.get(&note.id).ok_or("用户批注丢失")?.is_valid(),
        "来源修订后用户批注必须保持有效"
    );
    assert!(
        graph.edge(&note.id, &old_item, EdgeKind::Link).is_some(),
        "用户批注边不得因来源修订被删除"
    );

    graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    let annotation = graph.get(&note.id).ok_or("用户批注丢失")?;
    assert!(annotation.is_valid(), "来源删除后用户批注必须保持有效");
    assert_eq!(
        annotation.text.as_deref(),
        Some("本人独立批注：这条值得再核对")
    );
    assert!(
        graph.edge(&note.id, &old_item, EdgeKind::Link).is_some(),
        "用户批注边不属于来源账本，必须保留"
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn tombstone_holds_no_text_labels_or_embeddings_and_hides_from_search() -> TestResult {
    let mut graph = main_graph()?;
    let built = default_built()?;
    let ingest = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_tomb", 51))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;
    let source_ids = added_ids(&merge);
    let item_0 = mapped(&merge, &built.items[0])?;

    let result = graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    let tombstone = graph.sayit_tombstone(&source_key()).ok_or("缺少墓碑")?;
    assert_eq!(tombstone, &result.tombstone);
    assert_eq!(tombstone.snapshot_sha256, "sha_tomb");
    assert_eq!(tombstone.deleted_at_ms, ERASE_MS);
    assert_eq!(tombstone.key, source_key());
    let tombstone_json = serde_json::to_string(tombstone)?;
    for text in ["条目一", "条目二", "第一篇正文", "工作项目"] {
        assert!(
            !tombstone_json.contains(text),
            "墓碑不得携带正文 {text}: {tombstone_json}"
        );
    }

    assert!(
        source_ids.iter().any(|id| graph
            .get(id)
            .and_then(|node| node.embedding.as_ref())
            .is_some()),
        "在线来源节点必须至少有一个向量占位供单位向量断言"
    );
    for id in &source_ids {
        assert_redacted(&graph, id)?;
    }

    let found = graph.search("条目一", 20, None)?;
    assert!(
        found
            .iter()
            .all(|scored| !source_ids.contains(&scored.node.id)),
        "失效来源节点不得出现在搜索结果里"
    );
    assert!(
        graph.search("第一篇正文", 20, None)?.is_empty(),
        "被删除的来源正文不得再被搜索命中"
    );
    assert!(source_ids.contains(&item_0));
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn erasing_the_same_source_twice_is_idempotent() -> TestResult {
    let mut graph = main_graph()?;
    let built = default_built()?;
    graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_idem", 61))?;

    let first = graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    let snapshot_after_first = graph.to_json_v2()?;
    let tombstone_after_first = graph
        .sayit_tombstone(&source_key())
        .cloned()
        .ok_or("缺少墓碑")?;

    let second = graph.erase_sayit_subtree(&source_key(), ERASE_MS + 1_000)?;
    assert!(second.is_none(), "第二次删除必须是幂等空操作");
    assert_eq!(graph.to_json_v2()?, snapshot_after_first);
    assert_eq!(
        graph.sayit_tombstone(&source_key()),
        Some(&tombstone_after_first),
        "重复删除不得改写墓碑"
    );
    assert_eq!(first.tombstone, tombstone_after_first);
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn tombstoned_source_is_not_reimported_by_replay_or_rebuild() -> TestResult {
    let mut graph = main_graph()?;
    let built = default_built()?;
    graph.ingest_sayit_subtree(built.snapshot.clone(), ingest_context("sha_reingest", 62))?;
    let erased = graph
        .erase_sayit_subtree_at(&source_key(), 62, ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    assert_eq!(erased.tombstone.deleted_rev, 62);
    let size_after_erase = graph.size();
    let json_after_erase = graph.to_json_v2()?;
    let tombstone_after_erase = graph
        .sayit_tombstone(&source_key())
        .cloned()
        .ok_or("缺少墓碑")?;
    assert!(
        !json_after_erase.contains("qz_sayit_records"),
        "删除后账本不得残留记录"
    );
    assert!(!json_after_erase.contains("条目一"));

    // 410 重建或旧游标重放送来的修订不大于删除修订时，墓碑必须继续挡住。
    let replay = graph.ingest_sayit_subtree(
        built.snapshot.clone(),
        ingest_context("sha_reingest_rebuilt", 62),
    )?;
    assert_eq!(
        replay.status,
        SayItIngestStatus::DeletedSourceSkipped,
        "与删除同修订的已删除来源不得重新合入"
    );
    let older =
        graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_reingest_older", 61))?;
    assert_eq!(
        older.status,
        SayItIngestStatus::DeletedSourceSkipped,
        "早于删除修订的重放不得复活来源"
    );
    assert!(replay.merge_result.is_none());
    assert!(replay.invalidated_node_ids.is_empty());
    assert!(older.merge_result.is_none());
    assert_eq!(graph.size(), size_after_erase, "墓碑后图不得新增节点");
    assert_eq!(
        graph.to_json_v2()?,
        json_after_erase,
        "墓碑后重放不得改变图与墓碑"
    );
    assert_eq!(
        graph.sayit_tombstone(&source_key()),
        Some(&tombstone_after_erase)
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn a_scope_move_that_seals_after_the_tombstone_revives_the_source() -> TestResult {
    let mut graph = main_graph()?;
    let built = default_built()?;
    graph.ingest_sayit_subtree(built.snapshot.clone(), ingest_context("sha_move_v1", 62))?;
    graph
        .erase_sayit_subtree_at(&source_key(), 62, ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    assert!(graph.sayit_tombstone(&source_key()).is_some());

    // 记录移回令牌范围后会以更高的修订重新 sealed；这不是复活真正删除的内容。
    let revived = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_move_v2", 63))?;
    assert_eq!(revived.status, SayItIngestStatus::IngestedNew);
    assert!(
        graph.sayit_tombstone(&source_key()).is_none(),
        "更高修订的 re-seal 必须清掉墓碑"
    );
    let json = graph.to_json_v2()?;
    assert!(json.contains("条目一"), "re-seal 后来源正文必须重新可见");
    assert!(
        !json.contains("qz_sayit_tombstones"),
        "墓碑清空后不得再序列化墓碑账本"
    );
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn source_owned_edges_are_removed_even_when_an_endpoint_is_locked() -> TestResult {
    let mut graph = main_graph()?;
    let built = default_built()?;
    let ingest =
        graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_locked_edges", 64))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;
    let item_0 = mapped(&merge, &built.items[0])?;
    let item_1 = mapped(&merge, &built.items[1])?;
    let project_b = mapped(&merge, &built.project_b)?;
    let record = mapped(&merge, &built.record)?;
    let link_key = format!("link:{item_0}>{item_1}");
    let secondary_key = format!("hierarchy:{project_b}>{record}");
    assert!(graph.edge(&item_0, &item_1, EdgeKind::Link).is_some());
    assert!(
        graph
            .edge(&project_b, &record, EdgeKind::Hierarchy)
            .is_some(),
        "来源记录的次级项目归属边必须存在"
    );

    graph.lock(
        &item_0,
        LockMode::ReadOnly,
        LockActor::Owner,
        "本人锁住这条来源条目",
    )?;

    let result = graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    assert!(
        result.removed_edge_keys.contains(&link_key),
        "来源逻辑边必须在锁定端点下仍被删除: {:?}",
        result.removed_edge_keys
    );
    assert!(
        result.removed_edge_keys.contains(&secondary_key),
        "来源次级层级边必须被删除: {:?}",
        result.removed_edge_keys
    );
    assert!(
        graph.edge(&item_0, &item_1, EdgeKind::Link).is_none(),
        "来源逻辑边不得残留"
    );
    assert!(
        graph
            .edge(&project_b, &record, EdgeKind::Hierarchy)
            .is_none(),
        "来源次级层级边不得残留"
    );
    assert_redacted(&graph, &item_0)?;
    graph.verify_strict()?;
    Ok(())
}

#[test]
fn snapshot_round_trip_keeps_tombstone_and_pending_reembed_without_deleted_text() -> TestResult {
    let mut graph = main_graph()?;
    graph.set_embedder_online(false);
    let built = default_built()?;
    let ingest = graph.ingest_sayit_subtree(built.snapshot, ingest_context("sha_round", 71))?;
    let merge = ingest.merge_result.ok_or("缺少 MergeResult")?;
    let source_ids = added_ids(&merge);
    assert!(!graph.pending_reembed_ids().is_empty());

    // 删除前，待重算队列本身能 JSON round-trip。
    let before_json = graph.to_json_v2()?;
    let before_restored = SerpentineGraph::from_json_v2(&before_json)?;
    assert_eq!(
        before_restored.pending_reembed_ids(),
        graph.pending_reembed_ids(),
        "删除前待重算队列必须能 JSON round-trip"
    );
    assert!(before_restored.sayit_tombstone(&source_key()).is_none());

    // 一个与来源无关的用户节点，正文必须保留。
    let user = graph.add(
        json!({ "role": "fact" }),
        ObserveOptions {
            id: Some(String::from("user_pending")),
            text: Some(String::from("本人自己的离线条目")),
            time: Some(time_input(SLICE_ID)),
            ..ObserveOptions::default()
        },
    )?;

    graph
        .erase_sayit_subtree(&source_key(), ERASE_MS)?
        .ok_or("首次删除必须返回结果")?;
    for id in &source_ids {
        assert!(
            !graph.pending_reembed_ids().contains(id),
            "被抹除的来源节点 {id} 必须移出待重算队列"
        );
    }

    let json = graph.to_json_v2()?;
    for text in ["条目一", "条目二", "第一篇正文", "工作项目"] {
        assert!(!json.contains(text), "来源删除后序列化不得残留 {text}");
    }
    assert!(json.contains("本人自己的离线条目"), "无关用户内容必须保留");

    let restored = SerpentineGraph::from_json_v2(&json)?;
    assert_eq!(
        restored.sayit_tombstone(&source_key()),
        graph.sayit_tombstone(&source_key()),
        "墓碑必须能 JSON round-trip"
    );
    assert_eq!(
        restored.pending_reembed_ids(),
        graph.pending_reembed_ids(),
        "待重算队列必须能 JSON round-trip"
    );
    assert!(restored.get(&user.id).ok_or("用户节点丢失")?.is_valid());
    for id in &source_ids {
        assert_redacted(&restored, id)?;
    }
    restored.verify_strict()?;
    Ok(())
}

#[test]
fn no_dependency_and_other_source_memories_are_kept() -> TestResult {
    let source = sayit_dependency(SESSION_ID, None);
    let other = sayit_dependency("ses_other", None);
    let conscience = conscience_with(vec![
        memory("mem_free", "owner", Vec::new()),
        memory("mem_other", "system", vec![other.clone()]),
    ])?;
    let plan: SourceDeletionPlan = conscience.plan_source_deletion(&source);
    assert_eq!(
        plan.keep_memory_ids,
        vec![String::from("mem_free"), String::from("mem_other")]
    );
    assert!(plan.erase_memory_ids.is_empty());
    assert!(plan.needs_confirmation_memory_ids.is_empty());
    Ok(())
}

#[test]
fn a_system_derived_memory_depending_on_the_source_is_erased() -> TestResult {
    let source = sayit_dependency(SESSION_ID, None);
    let conscience = conscience_with(vec![memory(
        "mem_derived",
        "system",
        vec![sayit_dependency(SESSION_ID, Some("sha_old"))],
    )])?;
    let plan = conscience.plan_source_deletion(&source);
    assert_eq!(plan.erase_memory_ids, vec![String::from("mem_derived")]);
    assert!(plan.keep_memory_ids.is_empty());
    assert!(plan.needs_confirmation_memory_ids.is_empty());
    Ok(())
}

#[test]
fn source_matches_the_object_not_the_snapshot_or_revision() -> TestResult {
    let source = sayit_dependency(SESSION_ID, Some("sha_v2"));
    let other_account = SourceDependency {
        account_hash: Some(String::from("u_someone_else")),
        ..sayit_dependency(SESSION_ID, Some("sha_v2"))
    };
    let conscience = conscience_with(vec![
        memory(
            "mem_old_snapshot",
            "system",
            vec![sayit_dependency(SESSION_ID, Some("sha_v1"))],
        ),
        memory(
            "mem_no_snapshot",
            "system",
            vec![sayit_dependency(SESSION_ID, None)],
        ),
        memory(
            "mem_other_object",
            "system",
            vec![sayit_dependency("ses_other", Some("sha_v2"))],
        ),
        memory("mem_other_account", "system", vec![other_account]),
    ])?;
    let plan = conscience.plan_source_deletion(&source);
    assert_eq!(
        plan.erase_memory_ids,
        vec![
            String::from("mem_no_snapshot"),
            String::from("mem_old_snapshot")
        ],
        "来源删除按对象匹配；同一对象的旧快照与无快照依赖都必须销毁"
    );
    assert_eq!(
        plan.keep_memory_ids,
        vec![
            String::from("mem_other_account"),
            String::from("mem_other_object")
        ],
        "不同对象与不同账号不得被误删"
    );
    assert!(plan.needs_confirmation_memory_ids.is_empty());
    Ok(())
}

#[test]
fn a_mixed_source_memory_is_erased_because_it_cannot_be_split() -> TestResult {
    let source = sayit_dependency(SESSION_ID, None);
    let conscience = conscience_with(vec![memory(
        "mem_mixed",
        "system",
        vec![
            sayit_dependency(SESSION_ID, None),
            sayit_dependency("ses_other", None),
        ],
    )])?;
    let plan = conscience.plan_source_deletion(&source);
    assert_eq!(plan.erase_memory_ids, vec![String::from("mem_mixed")]);
    assert!(plan.keep_memory_ids.is_empty());
    assert!(plan.needs_confirmation_memory_ids.is_empty());
    Ok(())
}

#[test]
fn a_user_written_explicit_reference_needs_confirmation() -> TestResult {
    let source = sayit_dependency(SESSION_ID, None);
    let conscience = conscience_with(vec![memory(
        "mem_user_ref",
        "owner",
        vec![sayit_dependency(SESSION_ID, None)],
    )])?;
    let plan = conscience.plan_source_deletion(&source);
    assert_eq!(
        plan.needs_confirmation_memory_ids,
        vec![String::from("mem_user_ref")]
    );
    assert!(plan.erase_memory_ids.is_empty());
    assert!(plan.keep_memory_ids.is_empty());
    Ok(())
}

#[test]
fn provenance_from_old_events_replays_without_dependencies() -> TestResult {
    let raw = json!({
        "written_by": "owner",
        "at_ms": 1,
        "source_event_ids": ["e1"],
        "model": null,
        "supersedes": null
    });
    let provenance: ProvenanceRecord = serde_json::from_value(raw)?;
    assert!(provenance.dependencies.is_empty());
    Ok(())
}
