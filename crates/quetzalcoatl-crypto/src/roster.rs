//! Public metadata only. The caller supplies an independently trusted owner/agent/root
//! and the last locally retained checkpoint. A replay never establishes global freshness.
use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use quetzalcoatl_types::{AgentId, ArtifactId, DeviceId, Epoch, QuetzalcoatlError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    AccountRootKey, MemberOperation, SignedMembershipChange, hex_decode_fixed, hex_encode,
};

fn invalid() -> QuetzalcoatlError {
    QuetzalcoatlError::IntegrityViolation {
        detail: "invalid roster checkpoint or membership transition".into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RosterEntry {
    pub height: u64,
    pub parent: String,
    pub signature: String,
    pub change: SignedMembershipChange,
}

/// Save (height, tip) atomically on the device, scoped to the trusted root and account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub height: u64,
    pub tip: String,
}

impl Default for Checkpoint {
    fn default() -> Self {
        Self {
            height: 0,
            tip: "00".repeat(32),
        }
    }
}

impl RosterEntry {
    fn message(&self, sub_hash: &[u8; 32]) -> String {
        format!(
            "gleanit/roster/v1:{}:{}:{}:{}:{}",
            hex_encode(sub_hash),
            self.change.agent_id,
            self.height,
            self.parent,
            hex_encode(&self.change.root_signature)
        )
    }

    /// Adds an ordering signature to an existing, unmodified root-signed change.
    pub fn sign(
        root: &AccountRootKey,
        sub_hash: &[u8; 32],
        previous: &Checkpoint,
        change: SignedMembershipChange,
    ) -> Result<Self> {
        AccountRootKey::verify_membership_change(&root.verifying_key_bytes()?, &change)?;
        let mut entry = Self {
            height: previous.height.checked_add(1).ok_or_else(invalid)?,
            parent: previous.tip.clone(),
            signature: String::new(),
            change,
        };
        let signature =
            SigningKey::from_bytes(root.as_bytes()).sign(entry.message(sub_hash).as_bytes());
        entry.signature = hex_encode(&signature.to_bytes());
        Ok(entry)
    }
}

/// Verified through a *particular* checkpoint, not a grant of a live lease or data access.
pub struct VerifiedRosterPrefix {
    pub checkpoint: Checkpoint,
    pub epoch: Epoch,
    pub active: BTreeMap<DeviceId, PublicMemberKeys>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PublicMemberKeys {
    pub ed25519_pubkey: [u8; 32],
    pub xwing_pubkey_blake3: ArtifactId,
}

/// Replay from genesis; a shorter chain, or a chain not containing the retained tip at
/// exactly its saved height, fails even if all signatures on the offered branch are valid.
pub fn verify_prefix(
    sub_hash: &[u8; 32],
    agent: AgentId,
    pinned_root: &[u8; 32],
    retained: &Checkpoint,
    entries: &[RosterEntry],
) -> Result<VerifiedRosterPrefix> {
    let root = VerifyingKey::from_bytes(pinned_root).map_err(|_| invalid())?;
    let mut head = Checkpoint::default();
    let mut seen_floor = *retained == head;
    let mut epoch = Epoch::new(1);
    let mut members = BTreeMap::new();
    let mut used_ids = BTreeSet::new();
    let mut used_keys = BTreeSet::new();
    for entry in entries {
        let c = &entry.change;
        if c.agent_id != agent || entry.height != head.height + 1 || entry.parent != head.tip {
            return Err(invalid());
        }
        AccountRootKey::verify_membership_change(pinned_root, c)?;
        let sig = hex_decode_fixed::<64>("checkpoint", &entry.signature)?;
        if hex_encode(&sig) != entry.signature {
            return Err(invalid());
        }
        root.verify_strict(
            entry.message(sub_hash).as_bytes(),
            &Signature::from_bytes(&sig),
        )
        .map_err(|_| invalid())?;
        let keys = PublicMemberKeys {
            ed25519_pubkey: c.ed25519_pubkey,
            xwing_pubkey_blake3: c.xwing_pubkey_blake3,
        };
        match c.op {
            MemberOperation::AddDevice => {
                if c.epoch != epoch
                    || members.len() >= 16
                    || !used_ids.insert(c.device_id)
                    || !used_keys.insert(c.ed25519_pubkey)
                {
                    return Err(invalid());
                }
                let key = VerifyingKey::from_bytes(&c.ed25519_pubkey).map_err(|_| invalid())?;
                if key.is_weak() {
                    return Err(invalid());
                }
                members.insert(c.device_id, keys);
            }
            MemberOperation::RevokeDevice => {
                epoch = epoch.next()?;
                if epoch != c.epoch
                    || members.len() <= 1
                    || members.remove(&c.device_id) != Some(keys)
                {
                    return Err(invalid());
                }
            }
        }
        head = Checkpoint {
            height: entry.height,
            tip: hex_encode(&Sha256::digest(sig)),
        };
        seen_floor |= *retained == head;
    }
    if !seen_floor || members.is_empty() {
        return Err(invalid());
    }
    Ok(VerifiedRosterPrefix {
        checkpoint: head,
        epoch,
        active: members,
    })
}
