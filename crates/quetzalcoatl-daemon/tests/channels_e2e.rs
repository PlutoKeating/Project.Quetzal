#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo)]

//! 通道监管器与受限桥接的端到端契约。

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use quetzalcoatl_channels::{
    ChannelSupervisor, MockTransport, OutboundMessage, drivers_with_transport,
};
use quetzalcoatl_daemon::ChannelRuntime;
use quetzalcoatl_types::QuetzalcoatlError;
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qz_t33_{tag}_{}", Uuid::new_v4().simple()));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn channels_supervisor_smoke_with_mock_transport() -> TestResult {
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
