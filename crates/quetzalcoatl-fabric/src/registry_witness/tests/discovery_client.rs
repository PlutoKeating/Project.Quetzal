use super::*;
use crate::registry_witness::discovery::{DiscoveryClient, Nat, Network};

#[tokio::test]
async fn signed_heartbeat_moves_and_only_verified_peer_hints_leave_client() -> Result<()> {
    let agent = AgentId::new_v4();
    let device = DeviceIdentity::generate(DeviceId::new_v4())?;
    let peer = DeviceIdentity::generate(DeviceId::new_v4())?;
    let root = AccountRootKey::generate()?;
    let vk = root.verifying_key_bytes()?;
    let sub = [17; 32];
    let mut entries = Vec::new();
    let mut cp = Checkpoint::default();
    for member in [&device, &peer] {
        let change = root.sign_membership_change(
            agent,
            Epoch::new(1),
            MemberOperation::AddDevice,
            &member.public_record(),
        )?;
        entries.push(RosterEntry::sign(&root, &sub, &cp, change)?);
        cp = verify_prefix(&sub, agent, &vk, &cp, &entries)?.checkpoint;
    }
    let roster = verify_prefix(&sub, agent, &vk, &cp, &entries)?;
    let pk = *device.ed25519_public_key();
    let mut witness = RegistryWitness::new(
        sub,
        agent,
        device,
        vk,
        1,
        "fixture".into(),
        Arc::new(Pins(vk, Mutex::new(cp))),
    )?;
    let net = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| unavailable())?;
    witness.base = format!(
        "http://{}/api/agents/{agent}",
        net.local_addr().map_err(|_| unavailable())?
    );
    let message = |p: &Value| {
        json!([
            "gleanit/presence/v1",
            hex_encode(&sub),
            agent,
            p["device_id"],
            p["tip"],
            p["issued_at"],
            p["nonce"],
            p["candidates"],
            p["nat"],
            p["relay"]
        ])
        .to_string()
    };
    let server = async {
        let mut local = Value::Null;
        for i in 0..3 {
            let (socket, line, bytes) = receive(&net).await?;
            assert!(line.starts_with(&format!("POST /api/agents/{agent}/discovery ")));
            let p: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            assert_eq!(p.as_object().map(|o| o.len()), Some(8));
            verify_ed25519_signature(
                &pk,
                message(&p).as_bytes(),
                &hex_decode_fixed("sig", p["signature"].as_str().ok_or_else(unavailable)?)?,
            )?;
            if i == 1 {
                assert_eq!(p, local);
            }
            if i == 2 {
                assert_ne!(p["nonce"], local["nonce"]);
                assert_ne!(p["candidates"], local["candidates"]);
            }
            local = p;
            if i != 0 {
                send(socket,json!({"nonce":local["nonce"],"expires_at":local["issued_at"].as_u64().ok_or_else(unavailable)?+60000})).await?;
            }
        }
        for tamper in [true, false] {
            let (socket, line, bytes) = receive(&net).await?;
            assert!(line.starts_with(&format!("POST /api/agents/{agent}/rendezvous ")));
            let q: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            let msg = json!([
                "gleanit/meet/v1",
                hex_encode(&sub),
                agent,
                local["device_id"],
                peer.device_id(),
                local["tip"],
                q["slot"],
                local["nonce"]
            ])
            .to_string();
            verify_ed25519_signature(
                &pk,
                msg.as_bytes(),
                &hex_decode_fixed("sig", q["signature"].as_str().ok_or_else(unavailable)?)?,
            )?;
            let mut other = local.clone();
            other["device_id"] = json!(peer.device_id());
            other["nonce"] = json!(uuid::Uuid::new_v4());
            other["signature"] = json!(hex_encode(&peer.sign_bytes(message(&other).as_bytes())?));
            if tamper {
                other["relay"] = json!(false);
            }
            send(socket,json!({"slot":q["slot"],"punch_at":(q["slot"].as_u64().ok_or_else(unavailable)?+1)*10000,
                "handshake_nonce":uuid::Uuid::new_v4(),"members":[local,other]})).await?;
        }
        Ok::<_, QuetzalcoatlError>(())
    };
    let client = async {
        let mut c = DiscoveryClient::new(&witness);
        let mut n = Network {
            candidates: vec!["192.0.2.2:7842".parse().map_err(|_| unavailable())?],
            nat: Nat::Cone,
            relay_reachable: true,
        };
        assert!(c.heartbeat(&roster, &n).await.is_err());
        c.heartbeat(&roster, &n).await?;
        c.heartbeat(&roster, &n).await?; // no network IO
        n.candidates[0].set_port(7843);
        c.heartbeat(&roster, &n).await?;
        // Leave enough room in this UTC slot for both real HTTP round trips.
        let remain = 10000 - now()? % 10000;
        if remain < 1000 {
            tokio::time::sleep(Duration::from_millis(remain + 1)).await;
        }
        assert!(c.rendezvous(&roster, peer.device_id()).await.is_err());
        let hint = c.rendezvous(&roster, peer.device_id()).await?;
        assert_eq!(hint.peer_key, *peer.ed25519_public_key());
        assert_eq!(hint.candidates, n.candidates);
        Ok::<_, QuetzalcoatlError>(())
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::try_join!(server, client)
    })
    .await
    .map_err(|_| unavailable())??;
    Ok(())
}
