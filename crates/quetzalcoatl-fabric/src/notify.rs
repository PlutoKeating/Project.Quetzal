//! Signed notice contract used on a single authenticated DirectIp hop. No gossip
//! actor: iroh-gossip 0.103 can forward Swarm messages before application validation.
#[cfg(feature = "notice-contract")]
use iroh_gossip::TopicId;
use quetzalcoatl_crypto::{DeviceIdentity, EpochKeyRing, verify_ed25519_signature};
use quetzalcoatl_types::{DeviceId, QuetzalcoatlError, Result};

fn rejected() -> QuetzalcoatlError {
    QuetzalcoatlError::PermissionDenied {
        detail: "change notice outside current membership".into(),
    }
}

/// A topic name discloses neither the agent ID nor the current epoch key.
fn domain(ring: &EpochKeyRing) -> Result<[u8; 32]> {
    let mut hash =
        blake3::Hasher::new_keyed(ring.current_epoch_key().ok_or_else(rejected)?.as_bytes());
    hash.update(b"gleanit/gossip-topic/1");
    hash.update(ring.agent_id().as_bytes());
    hash.update(&ring.current_epoch().get().to_be_bytes());
    Ok(*hash.finalize().as_bytes())
}

#[cfg(feature = "notice-contract")]
pub fn topic(ring: &EpochKeyRing) -> Result<TopicId> {
    domain(ring).map(TopicId::from_bytes)
}

fn signed(topic: [u8; 32], device: DeviceId, head: u64) -> Vec<u8> {
    [
        b"gleanit/head-notice/1".as_slice(),
        &topic,
        device.as_bytes(),
        &head.to_be_bytes(),
    ]
    .concat()
}

/// Exactly one chain sequence and one signature. No extensible body field.
pub fn encode(ring: &EpochKeyRing, device: &DeviceIdentity, head: u64) -> Result<[u8; 72]> {
    if ring.active_device_pubkey(device.device_id()) != Some(device.ed25519_public_key()) {
        return Err(rejected());
    }
    let mut frame = [0; 72];
    frame[..8].copy_from_slice(&head.to_be_bytes());
    frame[8..].copy_from_slice(&device.sign_bytes(&signed(
        domain(ring)?,
        device.device_id(),
        head,
    ))?);
    Ok(frame)
}

/// The caller supplies the authenticated direct peer, never an author claim
/// extracted from a notification. A verified head is only a hint to reconcile.
pub fn verify(
    ring: &EpochKeyRing,
    direct_peer: DeviceId,
    last_seen: u64,
    frame: &[u8],
) -> Result<u64> {
    let frame: &[u8; 72] = frame.try_into().map_err(|_| rejected())?;
    let (seq, sig) = frame.split_first_chunk::<8>().ok_or_else(rejected)?;
    let head = u64::from_be_bytes(*seq);
    if head <= last_seen {
        return Err(rejected());
    }
    let key = ring
        .active_device_pubkey(direct_peer)
        .ok_or_else(rejected)?;
    verify_ed25519_signature(
        key,
        &signed(domain(ring)?, direct_peer, head),
        sig.try_into().map_err(|_| rejected())?,
    )?;
    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quetzalcoatl_crypto::AccountRootKey;
    use quetzalcoatl_types::AgentId;
    #[test]
    fn notice_is_fixed_signed_and_scoped_to_current_epoch() -> Result<()> {
        let root = AccountRootKey::generate()?;
        let a = DeviceIdentity::generate(DeviceId::new_v4())?;
        let b = DeviceIdentity::generate(DeviceId::new_v4())?;
        let mut ring = EpochKeyRing::new_genesis(AgentId::new_v4(), &root, a.public_record())?;
        ring.add_device(&root, b.public_record())?;
        let old = domain(&ring)?;
        let frame = encode(&ring, &a, 2)?;
        assert_eq!(verify(&ring, a.device_id(), 1, &frame)?, 2);
        assert!(verify(&ring, b.device_id(), 1, &frame).is_err());
        assert!(verify(&ring, a.device_id(), 2, &frame).is_err());
        assert!(
            verify(
                &ring,
                a.device_id(),
                1,
                &[frame.as_slice(), b"body"].concat()
            )
            .is_err()
        );
        let removed = encode(&ring, &b, 3)?;
        ring.revoke_device(&root, b.device_id())?;
        assert_ne!(old, domain(&ring)?);
        assert!(verify(&ring, a.device_id(), 1, &frame).is_err());
        assert!(verify(&ring, b.device_id(), 1, &removed).is_err());
        Ok(())
    }
}
