//! Registry coordination has no pack, RPC handler, or upload API. The only
//! operation a verified hint can start is a handshake on the data UDP socket.
use super::*;
use crate::registry_witness::{
    RegistryWitness, VerifiedPeers,
    discovery::{DirectWait, DiscoveryClient, Nat, Network, PunchHint, candidate},
    now,
};
use tokio::task::JoinSet;

fn network(addr: &EndpointAddr) -> Network {
    let candidates = addr
        .ip_addrs()
        .copied()
        .filter(candidate)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(8)
        .collect();
    // Do not claim to know NAT type, or substitute bootstrap/QAD mappings from
    // a different socket. The registry runtime doesn't configure a relay.
    Network {
        candidates,
        nat: Nat::Unknown,
        relay_reachable: false,
    }
}

impl FabricNode {
    async fn attempt_round(
        &self,
        peer: DeviceId,
        hint: PunchHint,
        local: Network,
        roster: &VerifiedPeers,
        tip: &str,
    ) -> Result<()> {
        let delay = hint.punch_at_ms.saturating_sub(now()?);
        if delay > 10_000 || hint.candidates.is_empty() {
            return Err(waiting_direct());
        }
        tokio::time::sleep(Duration::from_millis(delay)).await;
        let at = now()?;
        if at < hint.punch_at_ms
            || at - hint.punch_at_ms > 500
            || network(&self.endpoint.addr()) != local
            || !roster.current().is_some_and(|r| r.checkpoint.tip == tip)
            || self
                .peers
                .read()
                .ok()
                .and_then(|dir| dir.authorized(&hint.peer_key))
                != Some(peer)
        {
            return Err(waiting_direct());
        }
        let id = EndpointId::from_bytes(&hint.peer_key).map_err(|_| waiting_direct())?;
        let addr = hint
            .candidates
            .into_iter()
            .fold(EndpointAddr::new(id), |addr, ip| addr.with_ip_addr(ip));
        // Do not persist candidate hints in MemoryLookup: they expire with the
        // round. Only a real TLS connection can enter the existing connection pool.
        let conn = self.data_connection(addr).await?;
        require_direct(&conn)?;
        if self
            .peers
            .read()
            .ok()
            .and_then(|dir| dir.authorized(conn.remote_id().as_bytes()))
            != Some(peer)
        {
            return Err(waiting_direct());
        }
        Ok(())
    }

    pub async fn coordinate_direct(self, registry: Arc<RegistryWitness>) {
        let mut discovery = DiscoveryClient::new(&registry);
        let verified = registry.verified_peers();
        let mut addresses = self.endpoint.watch_addr();
        let mut ticks = tokio::time::interval(Duration::from_secs(2));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut previous = None;
        let mut waits = BTreeMap::<DeviceId, DirectWait>::new();
        let mut scheduled = BTreeSet::new();
        let mut rounds = BTreeMap::new();
        let mut jobs = JoinSet::<(DeviceId, bool)>::new();
        let mut cursor = 0usize;
        loop {
            tokio::select! {
                _ = ticks.tick()=>(),
                change=addresses.updated()=>if change.is_err(){break},
                result=jobs.join_next(), if !jobs.is_empty()=>{
                    if let Some(Ok((peer,success)))=result {
                        scheduled.remove(&peer);
                        if success {waits.remove(&peer);} else {waits.entry(peer).or_default().failed(Instant::now());}
                    }
                    continue;
                }
            }
            let local = network(&addresses.get());
            let roster = verified.current();
            let generation = (local.clone(), roster.as_ref().map(|r| r.checkpoint.clone()));
            if previous.as_ref() != Some(&generation) {
                jobs.shutdown().await;
                scheduled.clear();
                rounds.clear();
                waits.clear();
                previous = Some(generation);
            }
            let Some(roster) = roster else { continue };
            if !self
                .peers
                .read()
                .is_ok_and(|dir| dir.epoch == roster.epoch.get())
            {
                continue;
            }
            if discovery.heartbeat(&roster, &local).await.is_err() || local.candidates.is_empty() {
                continue;
            }
            let mut peers = self.peer_statuses();
            peers.retain(|p| {
                !matches!(p.path, PeerPathKind::DirectIp { .. })
                    && !scheduled.contains(&p.device_id)
                    && waits
                        .get(&p.device_id)
                        .is_none_or(|w| w.ready(Instant::now()))
            });
            if peers.is_empty() || jobs.len() >= 8 {
                continue;
            }
            let peer = peers[cursor % peers.len()].device_id;
            cursor = cursor.wrapping_add(1);
            let Ok(hint) = discovery.rendezvous(&roster, peer).await else {
                waits.entry(peer).or_default().failed(Instant::now());
                continue;
            };
            if rounds.insert(peer, hint.handshake_nonce) == Some(hint.handshake_nonce) {
                continue;
            }
            scheduled.insert(peer);
            let node = self.clone();
            let verified = verified.clone();
            jobs.spawn(async move {
                let result = node
                    .attempt_round(peer, hint, local, &verified, &roster.checkpoint.tip)
                    .await;
                (peer, result.is_ok())
            });
        }
    }
}
