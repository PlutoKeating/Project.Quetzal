#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! 通道监管器与受限桥接的端到端契约。

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use quetzalcoatl_bridge::{BridgeKey, BridgeRole, SpineBridge};
use quetzalcoatl_channels::{
    ChannelSupervisor, MockTransport, OutboundMessage, drivers_with_transport,
};
use quetzalcoatl_crypto::{AccountRootKey, DeviceIdentity, EpochKeyRing, PackCompartment};
use quetzalcoatl_daemon::ChannelRuntime;
use quetzalcoatl_spine::{RusqliteWalStore, SpineEngine};
use quetzalcoatl_types::{AgentId, DeviceId, ErrorCode, HlcTimestamp, QuetzalcoatlError};
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qz_t33_{tag}_{}", Uuid::new_v4().simple()));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn bridge_fixture() -> Result<(SpineEngine<RusqliteWalStore>, BridgeKey), Box<dyn Error>> {
    let dir = temp_dir("bridge");
    let agent_id = AgentId::new_v4();
    let root = AccountRootKey::generate()?;
    let device = DeviceIdentity::generate(DeviceId::new_v4())?;
    let ring = EpochKeyRing::new_genesis(agent_id, &root, device.public_record())?;
    let store = RusqliteWalStore::open(&dir.join("spine.sqlite"))?;
    let engine = SpineEngine::new(
        agent_id,
        device.clone(),
        ring,
        HlcTimestamp::from_parts(1_795_400_000_000, 0, device.device_id().hlc_node_tag()),
        store,
    )?;
    Ok((
        engine,
        BridgeKey {
            role: BridgeRole::Bridge,
            agent_id,
            body_id: String::from("hermes-body-1"),
        },
    ))
}

#[test]
fn spine_bridge_rejects_every_forged_privileged_write_and_audits() -> TestResult {
    let (mut engine, key) = bridge_fixture()?;
    // 预置另一个 body 的合法事件，验证读回严格按 body 隔离。
    engine.append_event(
        PackCompartment::Core,
        r#"{"kind":"memory.observe","body":"other-body","summary":"他人记忆"}"#,
        1_795_400_000_050,
    )?;
    let own_agent = key.agent_id;
    let own_body = key.body_id.clone();
    let mut bridge = SpineBridge::new(&mut engine, key);

    bridge.append(
        "memory.observe",
        &own_body,
        r#"{"kind":"memory.observe","body":"hermes-body-1","summary":"桥接写入"}"#,
        1_795_400_000_100,
    )?;
    bridge.append(
        "journal.note",
        &own_body,
        r#"{"kind":"journal.note","body":"hermes-body-1","summary":"日志写入"}"#,
        1_795_400_000_110,
    )?;

    let forgeries = [
        ("conscience.update", own_body.clone()),
        ("SELF_CORE.promote", own_body.clone()),
        ("ROOT.override", own_body.clone()),
        ("OPERATOR.escalate", own_body.clone()),
        ("membership.add", own_body.clone()),
        ("lease.acquire", own_body.clone()),
        ("memory.observe", String::from("other-body")),
        ("journal.note", String::from("other-body")),
    ];
    for (kind, body) in &forgeries {
        let payload = format!(r#"{{"kind":"{kind}","body":"{body}","summary":"forged"}}"#);
        let err = bridge
            .append(kind, body, &payload, 1_795_400_000_200)
            .err()
            .ok_or_else(|| format!("越权写入 {kind}/{body} 必须被拒绝"))?;
        assert_eq!(err.code(), ErrorCode::PermissionDenied, "{kind}/{body}");
    }
    // 伪造 Agent 归属也必须拒绝。
    let other_agent = AgentId::new_v4();
    let err = bridge
        .append_for_agent(
            other_agent,
            "memory.observe",
            &own_body,
            r#"{"kind":"memory.observe","body":"hermes-body-1"}"#,
            1_795_400_000_210,
        )
        .err()
        .ok_or("跨 Agent 写入必须拒绝")?;
    assert_eq!(err.code(), ErrorCode::PermissionDenied);

    let events = bridge.read_own()?;
    assert_eq!(events.len(), 2, "只可读回自身 body 的 memory/journal 事件");
    assert!(events.iter().all(|e| e.body_id == own_body));
    assert!(bridge.audit_log().iter().any(|a| !a.allowed));
    assert_eq!(
        bridge.audit_log().iter().filter(|a| !a.allowed).count(),
        forgeries.len() + 1
    );

    // 审计日志不得包含正文内容。
    for entry in bridge.audit_log() {
        assert!(!entry.kind.contains("forged"));
    }
    let _ = own_agent;
    Ok(())
}

#[test]
fn channels_and_sayit_supervisor_smoke_with_mock_transport() -> TestResult {
    let transport = Arc::new(MockTransport::new());
    let mut supervisor = ChannelSupervisor::new(drivers_with_transport(
        Arc::clone(&transport) as Arc<dyn quetzalcoatl_channels::ChannelTransport>
    ));
    supervisor.enable("feishu")?;
    assert_eq!(
        supervisor.reconcile_lease(7, "device-owner"),
        vec![String::from("feishu")]
    );
    let driver = supervisor.driver("feishu").ok_or("missing feishu")?;
    let report = driver.deliver(
        "synthetic-chat",
        &OutboundMessage::text_only("通道协作测试"),
    )?;
    assert_eq!(report.parts, 1);
    assert_eq!(
        transport.sent_destinations(),
        vec![String::from("synthetic-chat")]
    );
    let _ = QuetzalcoatlError::PermissionDenied {
        detail: String::from("unused"),
    };
    Ok(())
}

#[test]
fn channel_runtime_is_opt_in_by_default_and_persists_only_enabled_ids() -> TestResult {
    let home = temp_dir("channel_runtime");
    let mut runtime = ChannelRuntime::load(&home)?;
    let initial = runtime.health();
    assert_eq!(initial.len(), 7);
    assert!(initial.iter().all(|h| !h.enabled), "默认必须全部关闭");
    let enabled = runtime.enable("feishu")?;
    assert!(enabled.enabled);
    assert!(runtime.is_enabled("feishu"));
    let reloaded = ChannelRuntime::load(&home)?;
    assert!(reloaded.is_enabled("feishu"), "显式 opt-in 必须持久化");
    assert!(!reloaded.is_enabled("telegram"));
    let mut reloaded = reloaded;
    assert!(!reloaded.disable("feishu")?.enabled);
    assert!(
        ChannelRuntime::load(&home)?
            .health()
            .iter()
            .all(|h| !h.enabled)
    );
    let _ = fs::remove_dir_all(&home);
    Ok(())
}

#[test]
fn qz_cli_surfaces_channel_and_sayit_commands() -> TestResult {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_qz"))
        .arg("help")
        .output()?;
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("channel"));
    assert!(text.contains("sayit"));
    Ok(())
}
