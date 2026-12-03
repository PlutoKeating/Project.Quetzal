//! Device-signed rendezvous hints. This module cannot open a data stream or select a relay.
use super::{RegistryWitness, denied, metadata, now};
use quetzalcoatl_crypto::{
    hex_decode_fixed, hex_encode, roster::VerifiedRosterPrefix, verify_ed25519_signature,
};
use quetzalcoatl_types::{DeviceId, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use uuid::Uuid;

const TTL: u64 = 60_000;
const SLOT: u64 = 10_000;

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Nat {
    Unknown,
    Open,
    Cone,
    Symmetric,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Network {
    pub candidates: Vec<SocketAddr>,
    pub nat: Nat,
    pub relay_reachable: bool,
}

pub(crate) fn candidate(a: &SocketAddr) -> bool {
    a.port() != 0
        && match a {
            SocketAddr::V4(v) => matches!(v.ip().octets()[0], 1..=126 | 128..=223),
            SocketAddr::V6(v) => {
                v.scope_id() == 0
                    && !v.ip().is_loopback()
                    && !v.ip().is_unspecified()
                    && !v.ip().is_multicast()
                    && !v.ip().is_unicast_link_local()
                    && v.ip().to_ipv4_mapped().is_none()
            }
        }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Presence {
    device_id: DeviceId,
    tip: String,
    issued_at: u64,
    nonce: Uuid,
    candidates: Vec<String>,
    nat: Nat,
    relay: bool,
    signature: String,
}
impl Presence {
    fn message(&self, r: &RegistryWitness) -> String {
        json!([
            "gleanit/presence/v1",
            hex_encode(&r.sub),
            r.agent,
            self.device_id,
            self.tip,
            self.issued_at,
            self.nonce,
            self.candidates,
            self.nat,
            self.relay
        ])
        .to_string()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ack {
    nonce: Uuid,
    expires_at: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Round {
    slot: u64,
    punch_at: u64,
    handshake_nonce: Uuid,
    members: [Presence; 2],
}

/// Only for the later iroh bootstrap / direct-path attempt. Not proof of connectivity.
pub struct PunchHint {
    pub peer_key: [u8; 32],
    pub candidates: Vec<SocketAddr>,
    pub nat: Nat,
    pub relay_reachable: bool,
    pub handshake_nonce: Uuid,
    pub punch_at_ms: u64,
}

/// One per peer. The caller remains waiting on a failed bootstrap or unproven direct path.
#[derive(Default)]
pub struct DirectWait {
    failures: u32,
    until: Option<Instant>,
}
impl DirectWait {
    pub fn failed(&mut self, now: Instant) {
        self.until = Some(now + Duration::from_secs((1u64 << self.failures).min(60)));
        self.failures = (self.failures + 1).min(6);
    }
    pub fn ready(&self, now: Instant) -> bool {
        self.until.is_none_or(|t| now >= t)
    }
    pub fn network_changed(&mut self) {
        *self = Self::default();
    }
}

pub struct DiscoveryClient<'a> {
    registry: &'a RegistryWitness,
    local: Option<Presence>,
    confirmed: bool,
}
impl<'a> DiscoveryClient<'a> {
    pub fn new(registry: &'a RegistryWitness) -> Self {
        Self {
            registry,
            local: None,
            confirmed: false,
        }
    }

    fn check_local(&self, roster: &VerifiedRosterPrefix) -> Result<()> {
        let r = self.registry;
        let (root, checkpoint) = r.pins.load(&r.sub, r.agent)?;
        if root != r.local_root
            || checkpoint != roster.checkpoint
            || roster.epoch.get() < r.local_epoch
            || !roster.active.get(&r.device.device_id()).is_some_and(|m| {
                &m.ed25519_pubkey == r.device.ed25519_public_key()
                    && m.xwing_pubkey_blake3.as_bytes()
                        == blake3::hash(r.device.xwing_public_key()).as_bytes()
            })
        {
            return Err(denied("unconfirmed discovery roster"));
        }
        Ok(())
    }

    /// Call on address changes and periodic ticks. Lost acknowledgements retry identical bytes.
    pub async fn heartbeat(
        &mut self,
        roster: &VerifiedRosterPrefix,
        network: &Network,
    ) -> Result<()> {
        self.check_local(roster)?;
        let r = self.registry;
        let at = now()?;
        if network.candidates.len() > 8 || network.candidates.iter().any(|a| !candidate(a)) {
            self.confirmed = false;
            return Err(denied("invalid endpoint candidates"));
        }
        let mut candidates = network
            .candidates
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        candidates.sort();
        candidates.dedup();
        let current = self.local.as_ref().filter(|p| {
            p.tip == roster.checkpoint.tip
                && p.candidates == candidates
                && p.nat == network.nat
                && p.relay == network.relay_reachable
                && p.issued_at <= at + 2000
                && at < p.issued_at + TTL / 2
        });
        if current.is_none() {
            let issued_at = at.max(self.local.as_ref().map_or(0, |p| p.issued_at + 1));
            let mut p = Presence {
                device_id: r.device.device_id(),
                tip: roster.checkpoint.tip.clone(),
                issued_at,
                nonce: Uuid::new_v4(),
                candidates,
                nat: network.nat,
                relay: network.relay_reachable,
                signature: String::new(),
            };
            p.signature = hex_encode(&r.device.sign_bytes(p.message(r).as_bytes())?);
            self.local = Some(p);
            self.confirmed = false;
        }
        if !self.confirmed {
            let p = self
                .local
                .as_ref()
                .ok_or_else(|| denied("no local presence"))?;
            let ack: Ack = metadata(
                r.http
                    .post(format!("{}/discovery", r.base))
                    .bearer_auth(r.token.as_str())
                    .json(p),
                1024,
            )
            .await?;
            if ack.nonce != p.nonce
                || ack.expires_at != p.issued_at + TTL
                || now()? >= ack.expires_at
            {
                return Err(denied("invalid presence receipt"));
            }
            self.confirmed = true;
        }
        Ok(())
    }

    pub async fn rendezvous(
        &self,
        roster: &VerifiedRosterPrefix,
        peer: DeviceId,
    ) -> Result<PunchHint> {
        self.check_local(roster)?;
        let r = self.registry;
        let mine = self
            .local
            .as_ref()
            .filter(|p| self.confirmed && p.tip == roster.checkpoint.tip)
            .ok_or_else(|| denied("heartbeat required"))?;
        let device = mine.device_id;
        let pk = roster
            .active
            .get(&peer)
            .filter(|_| peer != device)
            .ok_or_else(|| denied("inactive peer"))?
            .ed25519_pubkey;
        let slot = now()? / SLOT;
        let punch = (slot + 1) * SLOT;
        if punch >= mine.issued_at + TTL {
            return Err(denied("heartbeat expired"));
        }
        let msg = json!([
            "gleanit/meet/v1",
            hex_encode(&r.sub),
            r.agent,
            device,
            peer,
            mine.tip,
            slot,
            mine.nonce
        ])
        .to_string();
        let proof = json!({"device_id":device,"peer":peer,"tip":mine.tip,"slot":slot,"nonce":mine.nonce,
            "signature":hex_encode(&r.device.sign_bytes(msg.as_bytes())?)});
        let round: Round = metadata(
            r.http
                .post(format!("{}/rendezvous", r.base))
                .bearer_auth(r.token.as_str())
                .json(&proof),
            4096,
        )
        .await?;
        let [first, second] = &round.members;
        let other = if first == mine {
            second
        } else if second == mine {
            first
        } else {
            return Err(denied("presence mismatch"));
        };
        let at = now()?;
        if round.slot != slot
            || round.punch_at != punch
            || at / SLOT != slot
            || other.device_id != peer
            || other.tip != mine.tip
            || other.issued_at > at + 2000
            || other.issued_at.saturating_add(TTL) <= punch
            || other.candidates.len() > 8
            || round.handshake_nonce.get_version_num() != 4
        {
            return Err(denied("stale or invalid rendezvous"));
        }
        verify_ed25519_signature(
            &pk,
            other.message(r).as_bytes(),
            &hex_decode_fixed("presence signature", &other.signature)?,
        )?;
        let candidates = other
            .candidates
            .iter()
            .map(|s| {
                s.parse::<SocketAddr>()
                    .ok()
                    .filter(|a| candidate(a) && !s.contains('%'))
                    .ok_or_else(|| denied("invalid peer candidate"))
            })
            .collect::<Result<Vec<_>>>()?;
        self.check_local(roster)?;
        Ok(PunchHint {
            peer_key: pk,
            candidates,
            nat: other.nat,
            relay_reachable: other.relay,
            handshake_nonce: round.handshake_nonce,
            punch_at_ms: punch,
        })
    }
}
