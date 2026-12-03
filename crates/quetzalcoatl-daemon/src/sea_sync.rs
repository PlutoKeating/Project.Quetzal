//! 在本机记录钥匙撤销，并在重放脊柱时销毁已抹除条目的钥匙与正文。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use quetzalcoatl_ewave::journal::{self, entry_key_blob_name};
use quetzalcoatl_spine::MaterializedStore;
use quetzalcoatl_types::{QuetzalcoatlError, Result};
use serde::{Deserialize, Serialize};

use crate::daemon::{SharedDaemonCore, now_unix_ms};

/// 已经寄给哪台设备哪些钥匙（只在本机）。
const SENT_FILE: &str = "fabric/sealed_keys_sent.json";
/// 本机持久化的待撤销钥匙名。
const PENDING_DELETES_FILE: &str = "fabric/sealed_keys_pending_deletes.json";
/// 纪元钥匙在这条路上的名字前缀。
pub(crate) const EPOCH_KEY_PREFIX: &str = "epoch-key/";

#[derive(Default, Serialize, Deserialize)]
struct SentLedger {
    #[serde(default)]
    sent: BTreeMap<String, BTreeSet<String>>,
}

fn load<T: Default + for<'de> Deserialize<'de>>(qz_home: &Path, rel: &str) -> T {
    fs::read(qz_home.join(rel))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

fn save<T: Serialize>(qz_home: &Path, rel: &str, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| QuetzalcoatlError::StorageError {
        detail: format!("无法写出 {rel}: {e}"),
    })?;
    crate::daemon::write_private_file(&qz_home.join(rel), &bytes)
}

/// 抹除时更新本机撤销队列与寄送记录。
pub(crate) fn queue_remote_key_delete(qz_home: &Path, name: &str) {
    let mut pending: BTreeSet<String> = load(qz_home, PENDING_DELETES_FILE);
    pending.insert(String::from(name));
    let _ = save(qz_home, PENDING_DELETES_FILE, &pending);
    // 也从「已寄出」里拿掉，免得以后误以为对方还有。
    let mut ledger: SentLedger = load(qz_home, SENT_FILE);
    for names in ledger.sent.values_mut() {
        names.remove(name);
    }
    let _ = save(qz_home, SENT_FILE, &ledger);
}

impl SharedDaemonCore {
    /// 别的设备的变更合进来之后：由事件重放出良知；对方抹除过的，本机也销毁钥匙与正文。
    pub(crate) fn resync_sea_from_spine(&self) -> Result<bool> {
        let home = self.config.quetzalcoatl_home.clone();
        let mut guard = self
            .state
            .lock()
            .map_err(|_| QuetzalcoatlError::StorageError {
                detail: String::from("守护进程状态锁中毒"),
            })?;
        // 先销毁被抹除条目的钥匙，重放时它们就读不出来。
        for (layer, id) in journal::erased_entries(guard.kernel.spine())? {
            let name = entry_key_blob_name(layer, &id);
            let store = guard.kernel.spine_mut().store_mut();
            if store.get_private_blob(&name)?.is_some() {
                store.delete_private_blob(&name)?;
                store.delete_memory(&id)?;
            }
        }
        let Some(replayed) = journal::replay(guard.kernel.spine_mut())? else {
            return Ok(false);
        };
        if replayed == guard.conscience {
            return Ok(false);
        }
        replayed.verify_signature_and_hashes()?;
        let now_ms = now_unix_ms();
        // 检索索引补上新来的往事，抹掉已经不在的。
        let present: BTreeSet<String> = replayed.memories.iter().map(|m| m.id.clone()).collect();
        let gone: Vec<String> = guard
            .conscience
            .memories
            .iter()
            .filter(|m| !present.contains(&m.id))
            .map(|m| m.id.clone())
            .collect();
        for id in gone {
            let _ = guard.graph.redact_entry(&id, now_ms);
        }
        for memory in replayed
            .memories
            .iter()
            .filter(|m| m.invalid_at_ms.is_none())
        {
            if !guard.graph.has(&memory.id) {
                let _ = guard.graph.observe(
                    serde_json::json!({"memory_id": memory.id}),
                    quetzalcoatl_ewave::ObserveOptions {
                        id: Some(memory.id.clone()),
                        text: Some(memory.content.clone()),
                        at: Some(memory.valid_from_ms),
                        ..Default::default()
                    },
                );
            }
        }
        guard.conscience = replayed;
        let _ = fs::remove_file(home.join(crate::pair_adopt::ADOPTING_MARKER));
        let crate::daemon::DaemonMutableState {
            ref mut persisted,
            ref graph,
            ..
        } = *guard;
        let _ = crate::daemon::save_graph_snapshot(&home, persisted, graph);
        Ok(true)
    }
}
