//! SayIt 自动流入：消费 `/v1/changes` 变更流与 v2.1 结构快照，按来源修订幂等替换投影。
//!
//! - 只读拉取；唯一的远端写是在「图与连接文件都已落盘」之后上报游标。
//! - `sealed` / `edited`：取快照字节、验 sha、解析、准入、在图的副本上合入、`verify_strict`、
//!   原子保存图，然后才更新内存与连接账本。
//! - `deleted`：按来源删除投影并留无正文墓碑；已留墓碑的来源在 `410` 重建中也不会复活。
//! - `410 cursor_too_old`：从 `after=0` 重建；重建完整成功前不覆盖持久游标。
//! - 任何一条失败都让整次拉取失败，不写新游标；重试靠快照哈希与来源账本幂等。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use quetzalcoatl_ewave::{
    EwaveSnapshot, MergeOptions, SayItIngestContext, SayItIngestStatus, SayItSourceKey,
    SourceDependency,
};
use quetzalcoatl_fabric::sayit::{SAYIT_BASE_URL, SayItChange, SayItClient, SayItReadError};
use quetzalcoatl_spine::MaterializedStore;
use quetzalcoatl_types::{Epoch, QuetzalcoatlError, Result};
use serde::{Deserialize, Serialize};

use crate::daemon::{
    DaemonMutableState, SEA_ACTOR_SYSTEM, SharedDaemonCore, commit_graph_snapshot, now_unix_ms,
    write_private_file_atomic,
};
use crate::sea_ops::SEA_ACTOR_OWNER;

const STATE_FILE: &str = "sayit/connection.json";
const PAGE: u32 = 200;
/// 构造 `SourceDependency` 时用的产品名；与 SayIt 来源标记一致。
const SAYIT_PRODUCT: &str = "sayit";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SayItProjectionState {
    pub snapshot_sha256: String,
    pub rev: u64,
}

#[derive(Serialize, Deserialize)]
struct SayItProjectionEntry {
    key: SayItSourceKey,
    state: SayItProjectionState,
}

mod projections_serde {
    use std::collections::BTreeMap;

    use quetzalcoatl_ewave::SayItSourceKey;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{SayItProjectionEntry, SayItProjectionState};

    pub(super) fn serialize<S>(
        projections: &BTreeMap<SayItSourceKey, SayItProjectionState>,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let entries: Vec<SayItProjectionEntry> = projections
            .iter()
            .map(|(key, state)| SayItProjectionEntry {
                key: key.clone(),
                state: state.clone(),
            })
            .collect();
        entries.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D>(
        deserializer: D,
    ) -> std::result::Result<BTreeMap<SayItSourceKey, SayItProjectionState>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries = Vec::<SayItProjectionEntry>::deserialize(deserializer)?;
        Ok(entries
            .into_iter()
            .map(|entry| (entry.key, entry.state))
            .collect())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SayItConnection {
    pub base_url: String,
    pub token: String,
    pub consumer_id: String,
    pub account: String,
    /// `/v1/me` 的账号哈希；换账号时据此清掉旧游标与投影。
    #[serde(default)]
    pub user_hash: String,
    #[serde(default)]
    pub cursor: u64,
    /// 每个来源当前有效的投影：键是账号、切片与会话，值是已合入的快照哈希与修订。
    #[serde(default, with = "projections_serde")]
    pub projections: BTreeMap<SayItSourceKey, SayItProjectionState>,
    /// 旧版 Markdown 投影的记录账本；迁移期保留，结构主链路不再写它。
    #[allow(dead_code)]
    #[serde(default)]
    pub records: BTreeMap<String, String>,
}

pub(crate) fn load(qz_home: &Path) -> Option<SayItConnection> {
    fs::read(qz_home.join(STATE_FILE))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
}

fn save(qz_home: &Path, state: &SayItConnection) -> Result<()> {
    let bytes =
        serde_json::to_vec_pretty(state).map_err(|e| QuetzalcoatlError::SerializationError {
            detail: format!("无法写出 SayIt 连接: {e}"),
        })?;
    write_private_file_atomic(&qz_home.join(STATE_FILE), &bytes)
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法启动 SayIt 拉取: {e}"),
        })
}

/// 来源删除对良知里往事条目的处置明细。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayItDeletionReport {
    /// 实际销毁的往事编号。
    #[serde(default)]
    pub erased: Vec<String>,
    /// 不依赖被删来源、原样保留的往事编号。
    #[serde(default)]
    pub kept: Vec<String>,
    /// 本人写下且显式引用该来源、需要本人确认的往事编号。
    #[serde(default)]
    pub needs_confirmation: Vec<String>,
}

impl SayItDeletionReport {
    fn absorb(&mut self, outcome: &crate::sea_ops::SourceEraseOutcome) {
        // 每个来源的 plan 都包含“全部不依赖它的往事”；多个来源连续删除时不能重复
        // 追加同一批编号。用集合累计，报告大小只随真实往事数增长。
        let mut erased: BTreeSet<String> = std::mem::take(&mut self.erased).into_iter().collect();
        let mut kept: BTreeSet<String> = std::mem::take(&mut self.kept).into_iter().collect();
        let mut needs: BTreeSet<String> = std::mem::take(&mut self.needs_confirmation)
            .into_iter()
            .collect();
        erased.extend(outcome.erased_memory_ids.iter().cloned());
        kept.extend(outcome.plan.keep_memory_ids.iter().cloned());
        needs.extend(outcome.plan.needs_confirmation_memory_ids.iter().cloned());
        self.erased = erased.into_iter().collect();
        self.kept = kept.into_iter().collect();
        self.needs_confirmation = needs.into_iter().collect();
    }

    /// 旧文本清退不在来源删除桶里重复出现，但要把它从 kept / needs_confirmation 划掉。
    fn retire_erased(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let removed: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        self.kept.retain(|id| !removed.contains(id.as_str()));
        self.needs_confirmation
            .retain(|id| !removed.contains(id.as_str()));
    }

    /// 用拉取结束时的良知对齐三个桶。优先级：erased > needs_confirmation > kept。
    ///
    /// - 已销毁的编号不再出现在 kept / needs_confirmation；
    /// - needs_confirmation 只保留仍存在的往事；
    /// - kept 只保留仍存在、且没有更优先归属的往事。
    fn reconcile(&mut self, existing: &BTreeSet<String>) {
        let erased: BTreeSet<&str> = self.erased.iter().map(String::as_str).collect();
        self.needs_confirmation
            .retain(|id| existing.contains(id) && !erased.contains(id.as_str()));
        let needs: BTreeSet<&str> = self.needs_confirmation.iter().map(String::as_str).collect();
        self.kept.retain(|id| {
            existing.contains(id) && !erased.contains(id.as_str()) && !needs.contains(id.as_str())
        });
        self.sort_and_dedup();
    }

    fn sort_and_dedup(&mut self) {
        for bucket in [
            &mut self.erased,
            &mut self.kept,
            &mut self.needs_confirmation,
        ] {
            bucket.sort();
            bucket.dedup();
        }
    }
}

/// 一次拉取的结果。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayItPullReport {
    pub connected: bool,
    pub added: usize,
    pub updated: usize,
    /// 这次因删除或重建而动过的来源数：清掉来源投影，或销毁了依赖它的派生往事。
    pub erased: usize,
    pub cursor: u64,
    /// 这次是否从零重建过：`410 cursor_too_old` 或远端 head 低于本地游标。
    #[serde(default)]
    pub rebuilt: bool,
    /// 删除来源时对往事条目的处置明细；没有删除时三个列表都为空。
    #[serde(default)]
    pub deletion: SayItDeletionReport,
    /// 成功拉取后，仍保留的、可证明属于 SayIt 的旧 Markdown 记忆条数。
    /// 还没有结构投影时只统计不清退。
    #[serde(default)]
    pub legacy_retained: usize,
}

/// 接上 SayIt：核对令牌，记下连接（令牌只存在本机，0600）。
pub fn connect(qz_home: &Path, base_url: Option<&str>, token: &str) -> Result<String> {
    let base_url = base_url.unwrap_or(SAYIT_BASE_URL);
    let client = SayItClient::new(base_url, token)?;
    let me = runtime()?.block_on(client.me())?;
    let device = hostname_tag();
    let mut state = load(qz_home).unwrap_or_default();
    // 旧版连接文件可能没有 user_hash：那时无法核对游标属于哪个账号，只能重置。
    // 有 user_hash 但和这次 `/v1/me` 不同，同样说明换了账号。
    let account_changed = if state.user_hash.is_empty() {
        state.cursor != 0 || !state.projections.is_empty() || !state.records.is_empty()
    } else {
        state.user_hash != me.user_hash
    };
    state.base_url = String::from(base_url);
    state.token = String::from(token.trim());
    state.consumer_id = format!("quetzalcoatl:{device}");
    state.account = me.account.clone();
    state.user_hash = me.user_hash.clone();
    if account_changed {
        // 换账号（或无法核对账号）后旧游标与投影不再属于当前数据域。
        state.cursor = 0;
        state.projections.clear();
        state.records.clear();
    }
    save(qz_home, &state)?;
    Ok(me.account)
}

/// 断开：删掉本机的令牌与游标。已经流入的往事留着（要删就在治理面里抹除）。
pub fn disconnect(qz_home: &Path) -> Result<()> {
    let path = qz_home.join(STATE_FILE);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| QuetzalcoatlError::StorageError {
            detail: format!("无法删除 SayIt 连接: {e}"),
        })?;
    }
    Ok(())
}

fn hostname_tag() -> String {
    #[cfg(windows)]
    let raw = std::env::var("COMPUTERNAME").ok();
    #[cfg(not(windows))]
    let raw = fs::read_to_string("/etc/hostname").ok();
    raw.map(|h| {
        h.trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(40)
            .collect::<String>()
    })
    .filter(|h| !h.is_empty())
    .unwrap_or_else(|| String::from("device"))
}

fn source_key(change: &SayItChange) -> Option<(SayItSourceKey, u64)> {
    match change {
        SayItChange::Sealed {
            rev,
            user_hash,
            slice_id,
            session_id,
            ..
        }
        | SayItChange::Edited {
            rev,
            user_hash,
            slice_id,
            session_id,
            ..
        }
        | SayItChange::Deleted {
            rev,
            user_hash,
            slice_id,
            session_id,
        } => Some((
            SayItSourceKey {
                user_hash: user_hash.clone(),
                slice_id: slice_id.clone(),
                session_id: session_id.clone(),
            },
            *rev,
        )),
        SayItChange::VocabPut { .. } | SayItChange::VocabDeleted { .. } | SayItChange::Unknown => {
            None
        }
    }
}

/// 把一页变更并入整次拉取的来源收敛表：同一来源保留修订号最大的那条。
///
/// 词表变更与未知 `op` 不携带来源投影，直接跳过；它们不阻塞游标。
fn coalesce_changes(
    coalesced: &mut BTreeMap<SayItSourceKey, (u64, SayItChange)>,
    changes: Vec<SayItChange>,
) {
    for change in changes {
        let Some((key, rev)) = source_key(&change) else {
            continue;
        };
        match coalesced.get(&key) {
            Some((existing_rev, _)) if *existing_rev > rev => {}
            _ => {
                coalesced.insert(key, (rev, change));
            }
        }
    }
}

/// 按修订号升序排好待应用的来源，让“更早的修订先失败”可预测，也便于重建中途失败时不
/// 把后面的来源先写进图。
fn ordered_changes(
    coalesced: BTreeMap<SayItSourceKey, (u64, SayItChange)>,
) -> Vec<(SayItSourceKey, SayItChange)> {
    let mut pending: Vec<(u64, SayItSourceKey, SayItChange)> = coalesced
        .into_iter()
        .map(|(key, (rev, change))| (rev, key, change))
        .collect();
    pending.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    pending
        .into_iter()
        .map(|(_, key, change)| (key, change))
        .collect()
}

fn change_rev(change: &SayItChange) -> u64 {
    source_key(change).map_or(0, |(_, rev)| rev)
}

fn protocol_error(detail: impl Into<String>) -> QuetzalcoatlError {
    QuetzalcoatlError::StorageError {
        detail: format!("SAYIT_PROTOCOL: {}", detail.into()),
    }
}

/// 旧 Markdown 记忆的一次清退结果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LegacyRetireOutcome {
    erased_ids: Vec<String>,
    retained: usize,
}

impl DaemonMutableState {
    /// 结构投影完整落盘后，清退能证明属于 SayIt 的旧 Markdown 记忆。
    ///
    /// 只处理三重条件同时成立的条目：
    /// - `written_by=sayit`（旧版主链路写下的来源标记）；
    /// - 来源标记 `sayit:<session_id>` 命中本次结构投影覆盖的会话；
    /// - 没有被本人改写（没有任何 `owner` / `user` 条目以 `supersedes` 指向它）。
    ///
    /// 用户改写过的那条仍作历史保留；来源标记对不上的（移出范围、别的产品）也保留，
    /// 一并计入 `retained`，供拉取报告说明迁移没清干净多少。
    fn retire_legacy_sayit_memories(
        &mut self,
        qz_home: &Path,
        projected_sessions: &BTreeSet<String>,
        epoch: Epoch,
        now_ms: u64,
    ) -> Result<LegacyRetireOutcome> {
        let rewritten: BTreeSet<&str> = self
            .conscience
            .memories
            .iter()
            .filter(|entry| {
                matches!(
                    entry.provenance.written_by.as_str(),
                    SEA_ACTOR_OWNER | "user"
                )
            })
            .filter_map(|entry| entry.provenance.supersedes.as_deref())
            .collect();
        let total_sayit = self
            .conscience
            .memories
            .iter()
            .filter(|entry| entry.provenance.written_by == "sayit")
            .count();
        let mut erase_ids: Vec<String> = Vec::new();
        for entry in &self.conscience.memories {
            if entry.provenance.written_by != "sayit" || rewritten.contains(entry.id.as_str()) {
                continue;
            }
            let owned = entry
                .provenance
                .source_event_ids
                .iter()
                .filter_map(|source| source.strip_prefix("sayit:"))
                .any(|session| projected_sessions.contains(session));
            if owned {
                erase_ids.push(entry.id.clone());
            }
        }
        if erase_ids.is_empty() {
            return Ok(LegacyRetireOutcome {
                erased_ids: Vec::new(),
                retained: total_sayit,
            });
        }

        let before = self.conscience.clone();
        let mut staged_conscience = before.clone();
        let mut staged_graph = self.graph.clone();
        let mut key_blobs: Vec<String> = Vec::new();
        for id in &erase_ids {
            staged_conscience.memories.retain(|entry| &entry.id != id);
            // 抹图失败就整次中止：不能先删良知里的条目、把正文留在图上。
            staged_graph.redact_entry(id, now_ms)?;
            key_blobs.push(quetzalcoatl_ewave::journal::entry_key_blob_name(
                quetzalcoatl_ewave::journal::SeaLayer::Memory,
                id,
            ));
        }
        // 图先落盘：写失败时不改良知、不删物化记录，整次拉取报错，旧正文仍在磁盘上。
        {
            let DaemonMutableState {
                ref mut persisted,
                ref mut graph,
                ..
            } = *self;
            commit_graph_snapshot(qz_home, persisted, &staged_graph)?;
            *graph = staged_graph;
        }
        for id in &erase_ids {
            self.kernel.spine_mut().store_mut().delete_memory(id)?;
        }
        self.conscience = staged_conscience;
        self.commit_sea(
            before,
            SEA_ACTOR_SYSTEM,
            epoch,
            "清退 SayIt 旧文本投影",
            now_ms,
        )?;
        for blob in key_blobs {
            crate::sea_sync::queue_remote_key_delete(qz_home, &blob);
        }
        let retained = self
            .conscience
            .memories
            .iter()
            .filter(|entry| entry.provenance.written_by == "sayit")
            .count();
        Ok(LegacyRetireOutcome {
            erased_ids: erase_ids,
            retained,
        })
    }
}

impl SharedDaemonCore {
    /// 拉一次：取到目标 head 为止，逐条合进海里，图与连接都落盘之后再上报游标。
    pub(crate) fn pull_sayit(&self) -> Result<SayItPullReport> {
        // IPC 手动拉取与后台线程串行化：连接文件的读改写不能交错。
        let _pull = self
            .sayit_pull
            .lock()
            .map_err(|_| QuetzalcoatlError::StorageError {
                detail: String::from("SayIt 拉取锁中毒"),
            })?;
        let home = self.config.quetzalcoatl_home.clone();
        let Some(mut state) = load(&home) else {
            return Ok(SayItPullReport::default());
        };
        let client = SayItClient::new(&state.base_url, &state.token)?;
        let rt = runtime()?;
        let mut report = SayItPullReport {
            connected: true,
            ..SayItPullReport::default()
        };
        let mut target_head = rt.block_on(client.me())?.head_rev;
        // 远端 head 落后于本地游标：服务端数据被清理或账号换过。按从零重建处理，
        // 不能被这个比较卡死，也不能用旧游标去请求一个已经不存在的区间。
        let rolled_back = target_head < state.cursor;
        let epoch = self.sea_epoch();
        let old_projections = state.projections.clone();
        let mut after = if rolled_back { 0 } else { state.cursor };
        let mut rebuilt = rolled_back;
        let mut staged_projections = state.projections.clone();
        if rebuilt {
            staged_projections.clear();
        }
        let mut coalesced: BTreeMap<SayItSourceKey, (u64, SayItChange)> = BTreeMap::new();
        let reached_head;

        // 第一阶段：先把整段变更翻到 head，并在整个区间内按来源收敛。
        // 不能边翻页边取快照：服务端只保留当前快照，跨页的旧 sha 会 404。
        loop {
            let page = match rt.block_on(client.changes(after, PAGE)) {
                Ok(page) => page,
                Err(SayItReadError::CursorTooOld) if !rebuilt => {
                    // 只在这次拉取内从 0 重建；持久游标等完整成功后才覆盖。
                    rebuilt = true;
                    after = 0;
                    coalesced.clear();
                    staged_projections.clear();
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            target_head = target_head.max(page.head_rev);
            coalesce_changes(&mut coalesced, page.changes);
            let advanced = page.next > after;
            if advanced {
                after = page.next;
            }
            if after >= target_head {
                reached_head = true;
                break;
            }
            if !advanced {
                // 分页没推进又没到 head：不能把它当成结束，否则会提前清理并回退游标。
                return Err(protocol_error(format!(
                    "变更流在 after={after} 未推进且未到 head={target_head}"
                )));
            }
        }

        // 第二阶段：只取收敛后每个来源的最后一条变更。
        for (key, change) in ordered_changes(coalesced) {
            self.apply_sayit_change(
                &home,
                &client,
                &rt,
                epoch,
                &key,
                &change,
                &mut staged_projections,
                &mut report,
                true,
            )?;
        }

        // 只有重建且确实翻到 head 时，才能把未出现的旧来源当作已删除。
        if rebuilt && reached_head {
            for key in old_projections.keys() {
                if staged_projections.contains_key(key) {
                    continue;
                }
                let previous = old_projections.get(key);
                let dependency = SourceDependency {
                    product: String::from(SAYIT_PRODUCT),
                    account_hash: Some(key.user_hash.clone()),
                    object_id: key.session_id.clone(),
                    // 重建结果里没出现：以本次 head 作为删除修订，之后更高的 re-seal 才能复活。
                    revision: target_head,
                    snapshot_sha256: previous.map(|projection| projection.snapshot_sha256.clone()),
                };
                let outcome = self
                    .state
                    .lock()
                    .map_err(|_| QuetzalcoatlError::StorageError {
                        detail: String::from("守护进程状态锁中毒"),
                    })?
                    .erase_source_projection(&home, &dependency, Some(key), epoch, now_unix_ms())?;
                report.deletion.absorb(&outcome);
                // 这个来源在 old_projections 里，重建结果没出现就是清掉了一条旧投影。
                report.erased += 1;
            }
        }

        // 成功拉取后统计（并在有结构投影时清退）旧 Markdown 记忆。旧版与新版同时
        // 覆盖的会话，外加这次删除/重建掉的会话，都可以证明旧文本属于 SayIt；
        // 还没有任何结构投影时只统计、不清退。
        if reached_head {
            let projected_sessions: BTreeSet<String> = old_projections
                .keys()
                .chain(staged_projections.keys())
                .map(|key| key.session_id.clone())
                .collect();
            let mut guard = self
                .state
                .lock()
                .map_err(|_| QuetzalcoatlError::StorageError {
                    detail: String::from("守护进程状态锁中毒"),
                })?;
            let legacy = guard.retire_legacy_sayit_memories(
                &home,
                &projected_sessions,
                epoch,
                now_unix_ms(),
            )?;
            // 清退可能删掉前面某个来源 plan 里列为 kept 的旧文本；先划掉，再用
            // 拉取结束时的良知对齐三个桶，避免同一编号同时出现在 erased 与 kept。
            report.deletion.retire_erased(&legacy.erased_ids);
            report.legacy_retained = legacy.retained;
            let existing: BTreeSet<String> = guard
                .conscience
                .memories
                .iter()
                .map(|entry| entry.id.clone())
                .collect();
            report.deletion.reconcile(&existing);
        }

        report.deletion.sort_and_dedup();
        state.projections = staged_projections;
        state.cursor = after;
        save(&home, &state)?;
        // 图和连接文件都已成功落盘，才上报远端游标；失败留给下一次拉取重试。
        let _ = rt.block_on(client.put_cursor(&state.consumer_id, state.cursor));
        report.cursor = state.cursor;
        report.rebuilt = rebuilt;
        Ok(report)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_sayit_change(
        &self,
        home: &Path,
        client: &SayItClient,
        rt: &tokio::runtime::Runtime,
        epoch: Epoch,
        key: &SayItSourceKey,
        change: &SayItChange,
        staged_projections: &mut BTreeMap<SayItSourceKey, SayItProjectionState>,
        report: &mut SayItPullReport,
        allow_resolve: bool,
    ) -> Result<()> {
        match change {
            SayItChange::Sealed {
                rev,
                snapshot_sha256,
                compiled_at,
                ..
            }
            | SayItChange::Edited {
                rev,
                snapshot_sha256,
                compiled_at,
                ..
            } => self.apply_sayit_snapshot(
                home,
                client,
                rt,
                epoch,
                key,
                *rev,
                snapshot_sha256,
                Some(*compiled_at),
                staged_projections,
                report,
                allow_resolve,
            ),
            SayItChange::Deleted { rev, .. } => {
                let previous = staged_projections.get(key).cloned();
                let dependency = SourceDependency {
                    product: String::from(SAYIT_PRODUCT),
                    account_hash: Some(key.user_hash.clone()),
                    object_id: key.session_id.clone(),
                    revision: *rev,
                    snapshot_sha256: previous
                        .as_ref()
                        .map(|projection| projection.snapshot_sha256.clone()),
                };
                let outcome = self
                    .state
                    .lock()
                    .map_err(|_| QuetzalcoatlError::StorageError {
                        detail: String::from("守护进程状态锁中毒"),
                    })?
                    .erase_source_projection(home, &dependency, Some(key), epoch, now_unix_ms())?;
                report.deletion.absorb(&outcome);
                let had_projection = staged_projections.remove(key).is_some();
                if had_projection || outcome.graph_erased || !outcome.erased_memory_ids.is_empty() {
                    report.erased += 1;
                }
                Ok(())
            }
            SayItChange::VocabPut { .. }
            | SayItChange::VocabDeleted { .. }
            | SayItChange::Unknown => Ok(()),
        }
    }

    /// 在快照被新版取代后，从变更流里重新解析该来源的最新一条变更。
    fn newer_change_for(
        &self,
        client: &SayItClient,
        rt: &tokio::runtime::Runtime,
        key: &SayItSourceKey,
        after_rev: u64,
    ) -> Result<Option<SayItChange>> {
        let mut after = after_rev;
        let mut latest: Option<SayItChange> = None;
        loop {
            let page = rt.block_on(client.changes(after, PAGE))?;
            for change in page.changes {
                let Some((change_key, rev)) = source_key(&change) else {
                    continue;
                };
                if change_key != *key || rev <= after_rev {
                    continue;
                }
                let replace = latest
                    .as_ref()
                    .is_none_or(|existing| change_rev(existing) < rev);
                if replace {
                    latest = Some(change);
                }
            }
            let advanced = page.next > after;
            if advanced {
                after = page.next;
            }
            if !advanced || after >= page.head_rev {
                break;
            }
        }
        Ok(latest)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_sayit_snapshot(
        &self,
        home: &Path,
        client: &SayItClient,
        rt: &tokio::runtime::Runtime,
        epoch: Epoch,
        key: &SayItSourceKey,
        rev: u64,
        snapshot_sha256: &str,
        compiled_at_ms: Option<u64>,
        staged_projections: &mut BTreeMap<SayItSourceKey, SayItProjectionState>,
        report: &mut SayItPullReport,
        allow_resolve: bool,
    ) -> Result<()> {
        if let Some(existing) = staged_projections.get(key)
            && existing.rev >= rev
        {
            // 已经合入过同修订或更新的版本，不回退。
            return Ok(());
        }
        {
            let guard = self
                .state
                .lock()
                .map_err(|_| QuetzalcoatlError::StorageError {
                    detail: String::from("守护进程状态锁中毒"),
                })?;
            if let Some(tombstone) = guard.graph.sayit_tombstone(key)
                && rev <= tombstone.deleted_rev
            {
                // 真正删除或旧修订重放：不再下载或导入正文。更高修订的 re-seal 会继续。
                staged_projections.remove(key);
                return Ok(());
            }
        }

        let bytes = match rt.block_on(client.snapshot(snapshot_sha256)) {
            Ok(bytes) => bytes,
            Err(SayItReadError::SnapshotNotFound) if allow_resolve => {
                let Some(newer) = self.newer_change_for(client, rt, key, rev)? else {
                    return Err(SayItReadError::SnapshotNotFound.into());
                };
                return self.apply_sayit_change(
                    home,
                    client,
                    rt,
                    epoch,
                    key,
                    &newer,
                    staged_projections,
                    report,
                    false,
                );
            }
            Err(error) => return Err(error.into()),
        };
        let snapshot: EwaveSnapshot =
            serde_json::from_slice(&bytes).map_err(|e| QuetzalcoatlError::SerializationError {
                detail: format!("解析 SayIt 快照失败: {e}"),
            })?;
        let context = SayItIngestContext {
            sayit_user_hash: key.user_hash.clone(),
            slice_id: key.slice_id.clone(),
            session_id: key.session_id.clone(),
            snapshot_sha256: String::from(snapshot_sha256),
            change_rev: rev,
            compiled_at_ms,
            now_ms: now_unix_ms(),
            merge_options: MergeOptions::default(),
        };

        let mut guard = self
            .state
            .lock()
            .map_err(|_| QuetzalcoatlError::StorageError {
                detail: String::from("守护进程状态锁中毒"),
            })?;
        let DaemonMutableState {
            ref mut persisted,
            ref mut graph,
            ..
        } = *guard;
        let mut staged = graph.clone();
        let ingested = staged.ingest_sayit_subtree(snapshot, context)?;
        match ingested.status {
            SayItIngestStatus::IngestedNew => report.added += 1,
            SayItIngestStatus::RefiledUpdated => report.updated += 1,
            SayItIngestStatus::DuplicateNoOp => {}
            SayItIngestStatus::DeletedSourceSkipped => {
                staged_projections.remove(key);
                return Ok(());
            }
        }
        if ingested.status != SayItIngestStatus::DuplicateNoOp {
            commit_graph_snapshot(home, persisted, &staged)?;
            *graph = staged;
        }
        staged_projections.insert(
            key.clone(),
            SayItProjectionState {
                snapshot_sha256: String::from(snapshot_sha256),
                rev,
            },
        );
        Ok(())
    }
}
