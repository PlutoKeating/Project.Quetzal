use quetzalcoatl_crypto::roster::{Checkpoint, RosterEntry, verify_prefix};
use quetzalcoatl_crypto::{AccountRootKey, hex_decode_fixed};
use quetzalcoatl_types::AgentId;
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Vector {
    sub_hash: String,
    agent_id: AgentId,
    root: String,
    entries: Vec<RosterEntry>,
    tip: String,
}

#[test]
fn public_chain_requires_local_anchor_and_retained_prefix() -> Result<(), Box<dyn std::error::Error>>
{
    let v: Vector = serde_json::from_str(include_str!("../../../spec/vectors/roster_v1.json"))?;
    let sub = hex_decode_fixed("sub", &v.sub_hash)?;
    let root = hex_decode_fixed("root", &v.root)?;
    let genesis = Checkpoint::default();
    let verify = |entries: &[RosterEntry], floor: &Checkpoint| {
        verify_prefix(&sub, v.agent_id, &root, floor, entries)
    };
    let first = verify(&v.entries[..1], &genesis)?.checkpoint;
    let second = verify(&v.entries[..2], &first)?;
    assert_eq!(second.epoch.get(), 1);
    assert_eq!(second.active.len(), 2);
    let last = verify(&v.entries, &second.checkpoint)?;
    assert_eq!(last.checkpoint.tip, v.tip);
    assert_eq!(last.active.len(), 1);
    assert!(verify(&v.entries[..2], &last.checkpoint).is_err());
    assert!(verify_prefix(&sub, v.agent_id, &[0; 32], &genesis, &v.entries).is_err());
    let signer =
        AccountRootKey::from_bytes(Sha256::digest(b"gleanit public test vector only: root").into());
    let replay = RosterEntry::sign(
        &signer,
        &sub,
        &second.checkpoint,
        v.entries[0].change.clone(),
    )?;
    let fork = RosterEntry::sign(&signer, &sub, &genesis, v.entries[1].change.clone())?;
    assert!(verify(std::slice::from_ref(&fork), &genesis).is_ok());
    assert!(verify(&[fork], &first).is_err());
    assert!(
        verify(
            &[v.entries[0].clone(), v.entries[1].clone(), replay],
            &genesis
        )
        .is_err()
    );
    assert_eq!(
        RosterEntry::sign(&signer, &sub, &first, v.entries[1].change.clone())?,
        v.entries[1]
    );
    Ok(())
}
