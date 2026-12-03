use quetzalcoatl_crypto::roster::Checkpoint;
use quetzalcoatl_daemon::registry_lease::{LocalPins, WitnessMode};
use quetzalcoatl_fabric::registry_witness::RegistryPinStore;
use quetzalcoatl_types::AgentId;

#[test]
fn independent_pin_and_monotonic_floor_survive_reopen() -> Result<(), Box<dyn std::error::Error>> {
    let a = AgentId::new_v4();
    let home = std::env::temp_dir().join(format!("registry-pin-{a}"));
    let pins = LocalPins::at(&home);
    let sub = [7; 32];
    let root = [8; 32];
    let zero = Checkpoint::default();
    assert!(pins.load(&sub, a).is_err());
    pins.confirm(&sub, a, &root, &zero)?;
    assert!(pins.confirm(&sub, a, &[9; 32], &zero).is_err());
    assert!(pins.load(&[6; 32], a).is_err());
    assert!(pins.load(&sub, AgentId::new_v4()).is_err());
    let first = Checkpoint {
        height: 1,
        tip: "ab".repeat(32),
    };
    let fork = Checkpoint {
        height: 1,
        tip: "cd".repeat(32),
    };
    pins.advance(&sub, a, &root, &zero, &first)?;
    let reopened = LocalPins::at(&home);
    assert!(reopened.advance(&sub, a, &root, &first, &fork).is_err());
    assert!(reopened.advance(&sub, a, &root, &first, &zero).is_err());
    assert!(reopened.advance(&sub, a, &root, &zero, &fork).is_err());
    assert_eq!(reopened.load(&sub, a)?, (root, first));
    std::fs::remove_dir_all(home)?;
    Ok(())
}

#[test]
fn sqlite_height_boundary_rejects_overflow_and_negative_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let agent = AgentId::new_v4();
    let home = std::env::temp_dir().join(format!("registry-height-{agent}"));
    let pins = LocalPins::at(&home);
    let sub = [7; 32];
    let root = [8; 32];
    let max = Checkpoint {
        height: u64::try_from(i64::MAX)?,
        tip: "ab".repeat(32),
    };
    let overflow = Checkpoint {
        height: max.height + 1,
        tip: "cd".repeat(32),
    };
    assert!(pins.confirm(&sub, agent, &root, &overflow).is_err());
    pins.confirm(&sub, agent, &root, &Checkpoint::default())?;
    pins.advance(&sub, agent, &root, &Checkpoint::default(), &max)?;
    assert!(pins.advance(&sub, agent, &root, &max, &overflow).is_err());
    assert_eq!(pins.load(&sub, agent)?, (root, max));
    let db = rusqlite::Connection::open(home.join("fabric/registry-trust.sqlite3"))?;
    assert_eq!(db.execute("UPDATE pins SET height = -1", [])?, 1);
    assert!(pins.load(&sub, agent).is_err());
    drop(db);
    std::fs::remove_dir_all(home)?;
    Ok(())
}

#[test]
fn legacy_requires_a_separate_explicit_mode() {
    assert_eq!(WitnessMode::parse(None), WitnessMode::Disabled);
    assert_eq!(
        WitnessMode::parse(Some("registry+legacy-hub")),
        WitnessMode::Disabled
    );
    assert_eq!(WitnessMode::parse(Some("registry")), WitnessMode::Registry);
    assert_eq!(
        WitnessMode::parse(Some("legacy-hub")),
        WitnessMode::LegacyHub
    );
}

#[test]
fn persisted_hub_session_is_not_a_registry_fallback() -> Result<(), Box<dyn std::error::Error>> {
    use quetzalcoatl_daemon::{DaemonConfig, PersistedFabricSession};
    use quetzalcoatl_types::DeviceId;
    let agent = AgentId::new_v4();
    let home = std::env::temp_dir().join(format!("registry-modes-{agent}"));
    std::fs::create_dir_all(home.join("fabric"))?;
    std::fs::write(
        home.join("fabric/hub_session.json"),
        serde_json::to_vec(&PersistedFabricSession {
            hub_url: "https://legacy.invalid".into(),
            hub_ca_file: None,
            relay_url: "https://legacy.invalid".into(),
            qad_port: 7842,
            session_token: "test-only".into(),
            account_id: "test-only".into(),
            agent_id: agent,
            device_id: DeviceId::new_v4(),
        })?,
    )?;
    for mode in [WitnessMode::Disabled, WitnessMode::Registry] {
        assert!(
            DaemonConfig::new_with_witness_mode(home.clone(), mode)
                .fabric
                .is_none()
        );
    }
    assert!(
        DaemonConfig::new_with_witness_mode(home.clone(), WitnessMode::LegacyHub)
            .fabric
            .is_some()
    );
    std::fs::remove_dir_all(home)?;
    Ok(())
}
