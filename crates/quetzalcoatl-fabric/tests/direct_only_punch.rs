//! Two-process fixture driven by direct_only_netns.sh. No account, DNS, Hub or actual user identity.
use iroh::{EndpointAddr, EndpointId};
use quetzalcoatl_crypto::{
    AccountRootKey, DeviceIdentity, EpochKey, EpochKeyRing, PackCompartment, open_packfile,
    seal_packfile, verify_ed25519_signature,
};
use quetzalcoatl_fabric::{
    FabricNode, FabricNodeConfig, FabricRpcHandler, FabricRpcRequest, FabricRpcResponse,
};
use quetzalcoatl_types::{AgentId, DeviceId, Epoch, HlcTimestamp};
use std::{
    env,
    error::Error,
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Receive {
    key: EpochKey,
    peer_key: [u8; 32],
    received: AtomicUsize,
}
impl FabricRpcHandler for Receive {
    fn handle_rpc(&self, peer: DeviceId, req: FabricRpcRequest) -> FabricRpcResponse {
        if let FabricRpcRequest::PushPackfiles { packs, .. } = req
            && let [pack] = &packs[..]
            && pack.aad.device_id == peer
            && let Ok(data) = open_packfile(pack, &self.key)
            && let Some((sig, body)) = data.split_first_chunk::<64>()
            && body == b"direct-only-punch"
            && verify_ed25519_signature(&self.peer_key, body, sig).is_ok()
        {
            self.received.fetch_add(1, Ordering::SeqCst);
            return FabricRpcResponse::PackfilesAck { ingested_events: 1 };
        }
        FabricRpcResponse::Error {
            code: "rejected".into(),
            detail: "invalid synthetic pack".into(),
        }
    }
}

async fn barrier(dir: &Path, phase: &str, side: &str, other: &str) -> Result<(), Box<dyn Error>> {
    fs::write(dir.join(format!("{phase}-{side}")), b"")?;
    tokio::time::timeout(Duration::from_secs(12), async {
        while !dir.join(format!("{phase}-{other}")).exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the two isolated roles created by direct_only_netns.sh"]
async fn namespace_device() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(env::var("FABRIC_ROUND_DIR")?);
    let seed = fs::read(dir.join("seed"))?;
    let key = |purpose: &str| blake3::derive_key(purpose, &seed);
    let side = env::var("FABRIC_SIDE")?;
    let (local, remote, other) = match side.as_str() {
        "a" => (1, 2, "b"),
        "b" => (2, 1, "a"),
        _ => return Err("invalid side".into()),
    };
    let dev = |i| {
        DeviceIdentity::from_seeds(
            DeviceId::from_bytes([i; 16]),
            key(&format!("fixture/ed/{i}")),
            key(&format!("fixture/xw/{i}")),
        )
    };
    let local = dev(local)?;
    let remote = dev(remote)?;
    let agent = AgentId::from_bytes([3; 16]);
    let root = AccountRootKey::from_bytes(key("fixture/root"));
    let epoch = Epoch::new(1);
    let epoch_key = EpochKey::from_bytes(key("fixture/epoch"));
    let mut ring = EpochKeyRing::new_genesis(agent, &root, dev(1)?.public_record())?;
    ring.insert_epoch_key(epoch, epoch_key.clone());
    ring.add_device(&root, dev(2)?.public_record())?;
    let seen = Arc::new(Receive {
        key: epoch_key.clone(),
        peer_key: *remote.ed25519_public_key(),
        received: AtomicUsize::new(0),
    });
    let node = FabricNode::bind(
        FabricNodeConfig {
            agent_id: agent,
            device: local.clone(),
            epoch_ring: ring,
            bind_ipv4: Some(env::var("FABRIC_BIND")?.parse()?),
            enable_mdns: false,
            discover_overlay_interfaces: false,
            relay: None,
            local_capabilities: None,
        },
        Some(seen.clone()),
    )
    .await?;
    assert!(node.direct_objects_enabled());
    let remote_id = EndpointId::from_bytes(remote.ed25519_public_key())?;
    let candidate: SocketAddr = env::var("FABRIC_PEER")?.parse()?;
    let addr = EndpointAddr::new(remote_id).with_ip_addr(candidate);
    let hlc = HlcTimestamp::from_parts(1, 0, local.device_id().hlc_node_tag());
    let body = b"direct-only-punch";
    let signed = [local.sign_bytes(body)?.as_slice(), body].concat();
    let pack = seal_packfile(
        agent,
        local.device_id(),
        PackCompartment::Core,
        epoch,
        &epoch_key,
        1,
        1,
        hlc,
        hlc,
        &signed,
    )?;
    barrier(&dir, "ready", &side, other).await?;
    // Both roles get the same round time, independent of process start latency.
    if side == "a" {
        let at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() + 250;
        fs::write(dir.join("time.tmp"), at.to_string())?;
        fs::rename(dir.join("time.tmp"), dir.join("time"))?;
    }
    barrier(&dir, "timed", &side, other).await?;
    let at: u128 = fs::read_to_string(dir.join("time"))?.parse()?;
    tokio::time::sleep(Duration::from_millis(
        at.saturating_sub(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())
            .try_into()?,
    ))
    .await;
    let begin = Instant::now();
    let reply = tokio::time::timeout(
        Duration::from_secs(12),
        node.send_rpc(
            addr,
            &FabricRpcRequest::PushPackfiles {
                agent_id: agent,
                sender_device_id: local.device_id(),
                packs: vec![pack],
            },
        ),
    )
    .await?;
    let elapsed = begin.elapsed().as_millis();
    barrier(&dir, "done", &side, other).await?;
    if env::var("FABRIC_BLOCKED")? == "1" {
        assert!(reply.is_err());
        assert_eq!(seen.received.load(Ordering::SeqCst), 0);
        println!("side={side} selected=none result=waiting_direct elapsed_ms={elapsed}");
    } else {
        assert!(matches!(
            reply?,
            FabricRpcResponse::PackfilesAck { ingested_events: 1 }
        ));
        assert_eq!(
            node.wait_for_direct_path(remote_id, Duration::from_secs(1))
                .await?,
            candidate
        );
        assert_eq!(seen.received.load(Ordering::SeqCst), 1);
        println!("side={side} selected=DirectIp result=verified_pack elapsed_ms={elapsed}");
    }
    barrier(&dir, "observed", &side, other).await?;
    node.shutdown().await;
    Ok(())
}
