//! SayIt 自动流入：消费 `/v1/changes` 变更流与 v2.1 结构快照，按来源修订幂等替换投影。
//!
//! - 只读拉取；唯一的远端写是在「图与连接文件都已落盘」之后上报游标。
//! - `sealed` / `edited`：取快照字节、验 sha、解析、准入、在图的副本上合入、`verify_strict`、
//!   原子保存图，然后才更新内存与连接账本。
//! - `deleted`：按来源删除投影并留无正文墓碑；已留墓碑的来源在 `410` 重建中也不会复活。
//! - `410 cursor_too_old`：从 `after=0` 重建；重建完整成功前不覆盖持久游标。
//! - 任何一条失败都让整次拉取失败，不写新游标；重试靠快照哈希与来源账本幂等。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use quetzalcoatl_ewave::{
    EwaveSnapshot, MergeOptions, SayItIngestContext, SayItIngestStatus, SayItSourceKey,
    SourceDependency,
};
use quetzalcoatl_fabric::sayit::{SAYIT_BASE_URL, SayItChange, SayItClient, SayItReadError};
use quetzalcoatl_types::{Epoch, QuetzalcoatlError, Result};
use serde::{Deserialize, Serialize};

use crate::daemon::{
    DaemonMutableState, SharedDaemonCore, commit_graph_snapshot, now_unix_ms,
    write_private_file_atomic,
};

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

/// 一次拉取的结果。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayItPullReport {
    pub connected: bool,
    pub added: usize,
    pub updated: usize,
    pub erased: usize,
    pub cursor: u64,
    /// 这次是否因 `410 cursor_too_old` 从零重建过。
    #[serde(default)]
    pub rebuilt: bool,
}

/// 接上 SayIt：核对令牌，记下连接（令牌只存在本机，0600）。
pub fn connect(qz_home: &Path, base_url: Option<&str>, token: &str) -> Result<String> {
    let base_url = base_url.unwrap_or(SAYIT_BASE_URL);
    let client = SayItClient::new(base_url, token)?;
    let me = runtime()?.block_on(client.me())?;
    let device = hostname_tag();
    let mut state = load(qz_home).unwrap_or_default();
    state.base_url = String::from(base_url);
    state.token = String::from(token.trim());
    state.consumer_id = format!("quetzalcoatl:{device}");
    state.account = me.account.clone();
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

/// 同一来源在一次响应里出现多版时只保留修订号最大的那条。
///
/// 词表变更与未知 `op` 不携带来源投影，直接跳过；它们不阻塞游标。
fn latest_changes(changes: Vec<SayItChange>) -> Result<BTreeMap<SayItSourceKey, SayItChange>> {
    let mut latest: BTreeMap<SayItSourceKey, (u64, SayItChange)> = BTreeMap::new();
    for change in changes {
        let Some((key, rev)) = source_key(&change) else {
            continue;
        };
        match latest.get(&key) {
            Some((existing_rev, _)) if *existing_rev > rev => {}
            _ => {
                latest.insert(key, (rev, change));
            }
        }
    }
    Ok(latest
        .into_iter()
        .map(|(key, (_, change))| (key, change))
        .collect())
}

impl SharedDaemonCore {
    /// 拉一次：取到目标 head 为止，逐条合进海里，图与连接都落盘之后再上报游标。
    pub(crate) fn pull_sayit(&self) -> Result<SayItPullReport> {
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
        let epoch = self.sea_epoch();
        let old_projections = state.projections.clone();
        let mut after = state.cursor;
        let mut rebuilt = false;
        let mut staged_projections = state.projections.clone();

        loop {
            let page = match rt.block_on(client.changes(after, PAGE)) {
                Ok(page) => page,
                Err(SayItReadError::CursorTooOld) if !rebuilt => {
                    // 只在这次拉取内从 0 重建；持久游标等完整成功后才覆盖。
                    rebuilt = true;
                    after = 0;
                    staged_projections.clear();
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            target_head = target_head.max(page.head_rev);
            for (key, change) in latest_changes(page.changes)? {
                self.apply_sayit_change(
                    &home,
                    &client,
                    &rt,
                    epoch,
                    &key,
                    &change,
                    &mut staged_projections,
                    &mut report,
                )?;
            }
            let advanced = page.next > after;
            if advanced {
                after = page.next;
            }
            if !advanced || after >= target_head {
                break;
            }
        }

        if rebuilt {
            // `after=0` 的当前全量里没出现的旧来源，按 SayIt 契约当作已删除。
            for key in old_projections.keys() {
                if staged_projections.contains_key(key) {
                    continue;
                }
                let previous = old_projections.get(key);
                let dependency = SourceDependency {
                    product: String::from(SAYIT_PRODUCT),
                    account_hash: Some(key.user_hash.clone()),
                    object_id: key.session_id.clone(),
                    revision: previous.map_or(0, |projection| projection.rev),
                    snapshot_sha256: previous.map(|projection| projection.snapshot_sha256.clone()),
                };
                let outcome = self
                    .state
                    .lock()
                    .map_err(|_| QuetzalcoatlError::StorageError {
                        detail: String::from("守护进程状态锁中毒"),
                    })?
                    .erase_source_projection(&home, &dependency, Some(key), epoch, now_unix_ms())?;
                if outcome.graph_erased {
                    report.erased += 1;
                }
            }
        }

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
                key,
                *rev,
                snapshot_sha256,
                Some(*compiled_at),
                staged_projections,
                report,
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
                let had_projection = staged_projections.remove(key).is_some();
                if had_projection || outcome.graph_erased {
                    report.erased += 1;
                }
                Ok(())
            }
            SayItChange::VocabPut { .. }
            | SayItChange::VocabDeleted { .. }
            | SayItChange::Unknown => Ok(()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_sayit_snapshot(
        &self,
        home: &Path,
        client: &SayItClient,
        rt: &tokio::runtime::Runtime,
        key: &SayItSourceKey,
        rev: u64,
        snapshot_sha256: &str,
        compiled_at_ms: Option<u64>,
        staged_projections: &mut BTreeMap<SayItSourceKey, SayItProjectionState>,
        report: &mut SayItPullReport,
    ) -> Result<()> {
        {
            let guard = self
                .state
                .lock()
                .map_err(|_| QuetzalcoatlError::StorageError {
                    detail: String::from("守护进程状态锁中毒"),
                })?;
            if guard.graph.sayit_tombstone(key).is_some() {
                // 已删除来源：不再下载或导入正文。墓碑本身就是拒绝导入的持久记录。
                staged_projections.remove(key);
                return Ok(());
            }
        }

        let bytes = rt
            .block_on(client.snapshot(snapshot_sha256))
            .map_err(QuetzalcoatlError::from)?;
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
