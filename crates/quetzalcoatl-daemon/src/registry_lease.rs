//! Independent metadata witness. Neither provision nor refresh can instantiate a Hub client.
use quetzalcoatl_crypto::{DeviceIdentity, hex_decode_fixed, hex_encode, roster::Checkpoint};
use quetzalcoatl_fabric::{
    LeaseWitnessBackend, LeaseWitnessRecord,
    registry_witness::{RegistryPinStore, RegistryWitness},
};
use quetzalcoatl_types::{AgentId, QuetzalcoatlError, Result};
use rusqlite::{Connection, OpenFlags, params};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

fn denied(s: &str) -> QuetzalcoatlError {
    QuetzalcoatlError::PermissionDenied { detail: s.into() }
}
fn db_err(_: rusqlite::Error) -> QuetzalcoatlError {
    denied("registry trust database unavailable or binding already exists")
}
fn sql_height(height: u64) -> Result<i64> {
    i64::try_from(height).map_err(|_| denied("checkpoint height exceeds SQLite INTEGER range"))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WitnessMode {
    Disabled,
    Registry,
    LegacyHub,
}
impl WitnessMode {
    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("registry") => Self::Registry,
            Some("legacy-hub") => Self::LegacyHub,
            _ => Self::Disabled,
        }
    }
}

pub struct LocalPins(PathBuf);
impl LocalPins {
    pub fn at(home: &Path) -> Self {
        Self(home.join("fabric/registry-trust.sqlite3"))
    }

    /// Read the unique offline-confirmed owner for this local agent and signing root.
    /// No trust on first use and no registry network or token access.
    pub(crate) fn owner_hash(&self, agent: AgentId, root: &[u8; 32]) -> Result<String> {
        Connection::open_with_flags(&self.0, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|db| {
                db.query_row(
                    "SELECT min(sub) FROM pins WHERE agent=? AND root=? HAVING count(*)=1",
                    params![agent.to_string(), hex_encode(root)],
                    |row| row.get(0),
                )
            })
            .map_err(|_| denied("本机没有此 Agent 与签名根唯一确认的账号；拒绝 JellIt 授权"))
    }
    /// Offline only. Reconfirming, replacing, or resetting an existing row is not supported.
    pub fn confirm(
        &self,
        sub: &[u8; 32],
        agent: AgentId,
        root: &[u8; 32],
        floor: &Checkpoint,
    ) -> Result<()> {
        let digest = hex_decode_fixed::<32>("checkpoint", &floor.tip)?;
        if hex_encode(&digest) != floor.tip || (floor.height == 0 && digest != [0; 32]) {
            return Err(denied("invalid confirmed checkpoint"));
        }
        let dir = self
            .0
            .parent()
            .ok_or_else(|| denied("no trust directory"))?;
        fs::create_dir_all(dir).map_err(|_| denied("cannot create trust directory"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                .map_err(|_| denied("cannot protect trust directory"))?;
        }
        let db = Connection::open(&self.0).map_err(db_err)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS pins(sub TEXT NOT NULL, agent TEXT NOT NULL, root TEXT NOT NULL, height INTEGER NOT NULL, tip TEXT NOT NULL, PRIMARY KEY(sub,agent));").map_err(db_err)?;
        db.execute(
            "INSERT INTO pins VALUES(?,?,?,?,?)",
            params![
                hex_encode(sub),
                agent.to_string(),
                hex_encode(root),
                sql_height(floor.height)?,
                floor.tip
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }
    fn open(&self) -> Result<Connection> {
        Connection::open_with_flags(&self.0, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(db_err)
    }
}
impl RegistryPinStore for LocalPins {
    fn load(&self, sub: &[u8; 32], agent: AgentId) -> Result<([u8; 32], Checkpoint)> {
        let (key, height, tip): (String, i64, String) = self
            .open()?
            .query_row(
                "SELECT root,height,tip FROM pins WHERE sub=? AND agent=?",
                params![hex_encode(sub), agent.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(db_err)?;
        let height = u64::try_from(height).map_err(|_| denied("negative checkpoint height"))?;
        Ok((
            hex_decode_fixed("registry root", &key)?,
            Checkpoint { height, tip },
        ))
    }
    fn advance(
        &self,
        sub: &[u8; 32],
        agent: AgentId,
        root: &[u8; 32],
        old: &Checkpoint,
        new: &Checkpoint,
    ) -> Result<()> {
        if new.height < old.height || (new.height == old.height && new != old) {
            return Err(denied("registry rollback or fork"));
        }
        let n = self.open()?.execute(
            "UPDATE pins SET height=?, tip=? WHERE sub=? AND agent=? AND root=? AND height=? AND tip=?",
            params![sql_height(new.height)?, new.tip, hex_encode(sub), agent.to_string(), hex_encode(root), sql_height(old.height)?, old.tip],
        ).map_err(db_err)?;
        if n != 1 {
            return Err(denied("registry checkpoint changed"));
        }
        Ok(())
    }
}

struct Live {
    grant: LeaseWitnessRecord,
    deadline: Instant,
}
impl Live {
    fn current(&self) -> bool {
        Instant::now() < self.deadline
            && (self.grant.expires_at_ms as u64) > crate::daemon::now_unix_ms()
    }
}
/// The lease thread cannot access the core, packfiles, root key or other network paths.
#[derive(Clone)]
pub(crate) struct RegistryView(Arc<Mutex<Option<Live>>>);
impl RegistryView {
    pub(crate) fn active(&self) -> Option<(u64, String)> {
        self.0
            .lock()
            .ok()?
            .as_ref()
            .filter(|l| l.current())
            .map(|l| (l.grant.witness_epoch, l.grant.holder_device_id.clone()))
    }
}
pub(crate) struct RegistryLease {
    pub(crate) client: Arc<RegistryWitness>,
    live: Arc<Mutex<Option<Live>>>,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}
impl RegistryLease {
    pub(crate) fn start(
        home: &Path,
        agent: AgentId,
        device: DeviceIdentity,
        ring: &quetzalcoatl_crypto::EpochKeyRing,
    ) -> Result<Self> {
        if ring.active_device_pubkey(device.device_id()) != Some(device.ed25519_public_key()) {
            return Err(denied("local device is not an active member"));
        }
        let sub = hex_decode_fixed(
            "registry account hash",
            &std::env::var("QUETZALCOATL_REGISTRY_SUB_HASH")
                .map_err(|_| denied("registry sub not configured"))?,
        )?;
        let path = home.join("fabric/registry.token");
        let file = fs::File::open(path).map_err(|_| denied("registry access token missing"))?;
        let meta = file
            .metadata()
            .map_err(|_| denied("registry access token unavailable"))?;
        if !meta.is_file() || meta.len() > 16384 {
            return Err(denied("invalid registry token file"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(denied("registry token file must be private"));
            }
        }
        let token =
            std::io::read_to_string(file).map_err(|_| denied("cannot read registry token"))?;
        let id = device.device_id();
        let client = RegistryWitness::new(
            sub,
            agent,
            device,
            *ring.root_verifying_key(),
            ring.current_epoch().get(),
            token.trim().to_owned(),
            Arc::new(LocalPins::at(home)),
        )?;
        let shared_client = Arc::new(client);
        let client = Arc::clone(&shared_client);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| denied("registry runtime unavailable"))?;
        let (stop, rx) = mpsc::channel();
        let live = Arc::new(Mutex::new(None::<Live>));
        let shared = Arc::clone(&live);
        let thread = thread::Builder::new()
            .name("quetzalcoatl-registry-lease".into())
            .spawn(move || {
                loop {
                    let prior = shared.lock().ok().and_then(|l| {
                        l.as_ref()
                            .filter(|l| l.current())
                            .map(|l| l.grant.witness_epoch)
                    });
                    let start = Instant::now();
                    let ttl = 20_000;
                    let future = match prior {
                        Some(epoch) => client.renew_lease(agent, id, epoch, ttl),
                        None => client.acquire_lease(agent, id, 0, ttl),
                    };
                    let grant = rt
                        .block_on(async {
                            tokio::time::timeout(Duration::from_secs(8), future).await
                        })
                        .ok()
                        .and_then(Result::ok);
                    let Ok(mut state) = shared.lock() else { break };
                    *state = grant.map(|grant| Live {
                        deadline: start
                            + Duration::from_millis(
                                ttl.min((grant.expires_at_ms - grant.updated_at_ms) as u64),
                            ),
                        grant,
                    });
                    drop(state);
                    if !matches!(
                        rx.recv_timeout(Duration::from_secs(5)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
            })
            .map_err(|_| denied("cannot start registry thread"))?;
        Ok(Self {
            client: shared_client,
            live,
            stop: Some(stop),
            thread: Some(thread),
        })
    }
    pub(crate) fn view(&self) -> RegistryView {
        RegistryView(Arc::clone(&self.live))
    }
}
impl Drop for RegistryLease {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Ok(mut l) = self.live.lock() {
            *l = None;
        }
    }
}
