//! No public blob router, downloader, ticket address, permanent tag, or Hub fallback.
use super::*;

pub(super) const ALPN: &[u8] = b"/quetzalcoatl/scoped-pack/2";
const MAX_REFS: usize = 256;
const MAX_BATCH: u64 = 64 << 20;
#[cfg(feature = "direct-objects")]
const CHUNK_BYTES: usize = 1 << 20;
#[cfg(feature = "direct-objects")]
const HEADER_BYTES: usize = 64 << 10;

pub(super) fn enabled() -> bool {
    cfg!(feature = "direct-objects")
        && std::env::var("QUETZALCOATL_DIRECT_OBJECTS").as_deref() == Ok("local-acceptance")
}

fn refused() -> QuetzalcoatlError {
    QuetzalcoatlError::PermissionDenied {
        detail: "pack reference unavailable or outside authorized scope".into(),
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackRef {
    hash: [u8; 32],
    bytes: u64,
    epoch: u64,
    header: bool,
    end: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wire<T> {
    pub(super) rpc: T,
    objects: Vec<PackRef>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(super) page: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

pub(super) trait Message {
    fn packs(&mut self) -> Option<&mut Vec<SealedPackfile>>;
    fn requires_objects(&self) -> bool;
}

impl Message for FabricRpcRequest {
    fn packs(&mut self) -> Option<&mut Vec<SealedPackfile>> {
        match self {
            Self::PushPackfiles { packs, .. }
            | Self::VoluntaryLeaseHandoff {
                latest_packs: packs,
                ..
            } => Some(packs),
            Self::Ping { .. }
            | Self::AnnounceCapabilities { .. }
            | Self::PullPackfiles { .. }
            | Self::ExecuteRemoteWorkerTask { .. } => None,
        }
    }
    fn requires_objects(&self) -> bool {
        !matches!(self, Self::Ping { .. } | Self::AnnounceCapabilities { .. })
    }
}
impl Message for FabricRpcResponse {
    fn packs(&mut self) -> Option<&mut Vec<SealedPackfile>> {
        match self {
            Self::PackfilesBatch { packs } | Self::HistoryPage { packs, .. } => Some(packs),
            Self::RemoteWorkerTaskCompleted { result } => Some(&mut result.sealed_packfiles),
            Self::PackfilesAck { .. }
            | Self::LeaseHandoffAccepted { .. }
            | Self::Error { .. }
            | Self::Pong { .. }
            | Self::CapabilityAck => None,
        }
    }
    fn requires_objects(&self) -> bool {
        matches!(
            self,
            Self::PackfilesBatch { .. }
                | Self::HistoryPage { .. }
                | Self::RemoteWorkerTaskCompleted { .. }
                | Self::PackfilesAck { .. }
                | Self::LeaseHandoffAccepted { .. }
        )
    }
}

#[cfg(feature = "direct-objects")]
struct Grant {
    expires: Instant,
    bytes: u64,
    store: iroh_blobs::store::mem::MemStore,
}

#[cfg(feature = "direct-objects")]
type GrantKey = (EndpointId, u64, [u8; 32]);
#[cfg(feature = "direct-objects")]
type ScopedGrantRegistry = Arc<Mutex<BTreeMap<GrantKey, Grant>>>;

#[derive(Clone)]
pub(super) struct ObjectPlane {
    peers: Arc<RwLock<AuthorizedPeerDirectory>>,
    enabled: bool,
    #[cfg(feature = "direct-objects")]
    endpoint: Endpoint,
    #[cfg(feature = "direct-objects")]
    agent: AgentId,
    #[cfg(feature = "direct-objects")]
    grants: ScopedGrantRegistry,
}
impl ObjectPlane {
    pub(super) fn enabled(&self) -> bool {
        self.enabled
    }
    pub(super) fn new(
        endpoint: Endpoint,
        peers: Arc<RwLock<AuthorizedPeerDirectory>>,
        agent: AgentId,
        enabled: bool,
    ) -> Self {
        #[cfg(not(feature = "direct-objects"))]
        let _ = (endpoint, agent);
        Self {
            peers,
            enabled,
            #[cfg(feature = "direct-objects")]
            endpoint,
            #[cfg(feature = "direct-objects")]
            agent,
            #[cfg(feature = "direct-objects")]
            grants: Default::default(),
        }
    }
    fn scope(&self, conn: &Connection) -> Result<u64> {
        require_direct(conn)?;
        let dir = self.peers.read().map_err(|_| refused())?;
        if dir.authorized(conn.remote_id().as_bytes()).is_none() {
            return Err(refused());
        }
        Ok(dir.epoch)
    }
    pub(super) async fn encode<T: Message>(
        &self,
        conn: &Connection,
        mut rpc: T,
    ) -> Result<Wire<T>> {
        let epoch = self.scope(conn)?;
        if rpc.requires_objects() && !self.enabled {
            return Err(refused());
        }
        let objects = match rpc.packs() {
            Some(list) if !list.is_empty() => {
                #[cfg(not(feature = "direct-objects"))]
                return Err(refused());
                #[cfg(feature = "direct-objects")]
                {
                    if list.len() > MAX_REFS {
                        return Err(refused());
                    }
                    let mut out = Vec::new();
                    let mut total = 0u64;
                    for mut pack in std::mem::take(list) {
                        if pack.aad.agent_id != self.agent
                            || pack.ciphertext.is_empty()
                            || pack.ciphertext.len() as u64 > MAX_BATCH
                        {
                            return Err(refused());
                        }
                        let ciphertext = std::mem::take(&mut pack.ciphertext);
                        let metadata = postcard::to_allocvec(&pack).map_err(|_| refused())?;
                        if metadata.len() > HEADER_BYTES {
                            return Err(refused());
                        }
                        let mut header = true;
                        let mut offset = 0usize;
                        loop {
                            let (chunk, next_offset, end) = if header {
                                (metadata.as_slice(), 0, false)
                            } else {
                                let next = offset.saturating_add(CHUNK_BYTES).min(ciphertext.len());
                                (&ciphertext[offset..next], next, next == ciphertext.len())
                            };
                            total = total
                                .checked_add(chunk.len() as u64 + 32)
                                .ok_or_else(refused)?;
                            if total > MAX_BATCH {
                                return Err(refused());
                            }
                            if out.len() >= MAX_REFS {
                                return Err(refused());
                            }
                            let prefix = self.prefix(epoch, conn.remote_id(), chunk)?;
                            let mut bytes = Vec::with_capacity(32 + chunk.len());
                            bytes.extend_from_slice(&prefix);
                            bytes.extend_from_slice(chunk);
                            let len = bytes.len() as u64;
                            let store = iroh_blobs::store::mem::MemStore::new();
                            let tag = store.add_bytes(bytes).await.map_err(|_| refused())?;
                            let hash = *tag.hash.as_bytes();
                            if self.scope(conn)? != epoch {
                                return Err(refused());
                            }
                            let mut grants = self.grants.lock().map_err(|_| refused())?;
                            let now = Instant::now();
                            grants.retain(|_, g| g.expires > now);
                            let key = (conn.remote_id(), epoch, hash);
                            if !grants.contains_key(&key)
                                && (grants.len() >= MAX_REFS
                                    || grants.values().map(|g| g.bytes).sum::<u64>() + len
                                        > MAX_BATCH)
                            {
                                return Err(refused());
                            }
                            grants.insert(
                                key,
                                Grant {
                                    expires: now + Duration::from_secs(30),
                                    bytes: len,
                                    store,
                                },
                            );
                            out.push(PackRef {
                                hash,
                                bytes: len,
                                epoch,
                                header,
                                end,
                            });
                            if end {
                                break;
                            }
                            if header {
                                header = false;
                            } else {
                                offset = next_offset;
                            }
                        }
                    }
                    out
                }
            }
            _ => Vec::new(),
        };
        if self.scope(conn)? != epoch {
            return Err(refused());
        }
        Ok(Wire {
            rpc,
            objects,
            page: false,
        })
    }
    pub(super) async fn decode<T: Message>(
        &self,
        conn: &Connection,
        mut wire: Wire<T>,
    ) -> Result<T> {
        let epoch = self.scope(conn)?;
        if wire.rpc.requires_objects() && !self.enabled {
            return Err(refused());
        }
        if wire.objects.len() > MAX_REFS
            || wire
                .objects
                .iter()
                .try_fold(0u64, |n, r| n.checked_add(r.bytes))
                .is_none_or(|n| n > MAX_BATCH)
        {
            return Err(refused());
        }
        match wire.rpc.packs() {
            Some(list) => {
                if !list.is_empty() {
                    return Err(refused());
                } // Never accept inline packs on v2 wire.
                #[cfg(not(feature = "direct-objects"))]
                if !wire.objects.is_empty() {
                    return Err(refused());
                }
                #[cfg(feature = "direct-objects")]
                let mut pending: Option<SealedPackfile> = None;
                #[cfg(feature = "direct-objects")]
                for object in wire.objects {
                    if object.epoch != epoch
                        || !(33..=(CHUNK_BYTES as u64 + 32)).contains(&object.bytes)
                        || (object.header
                            && (object.bytes > HEADER_BYTES as u64 + 32 || object.end))
                        || (!object.header
                            && !object.end
                            && object.bytes != CHUNK_BYTES as u64 + 32)
                    {
                        return Err(refused());
                    }
                    if object.header == pending.is_some() {
                        return Err(refused());
                    }
                    let mut metadata = Vec::new();
                    let output = match pending.as_mut() {
                        Some(pack) => &mut pack.ciphertext,
                        None => &mut metadata,
                    };
                    tokio::time::timeout(
                        Duration::from_secs(30),
                        self.fetch(conn, &object, output),
                    )
                    .await
                    .map_err(|_| refused())??;
                    if object.header {
                        pending = Some(self.decode_header(&metadata)?);
                    }
                    if object.end {
                        let pack = pending.take().ok_or_else(refused)?;
                        if pack.pack_id.as_bytes() != blake3::hash(&pack.ciphertext).as_bytes() {
                            return Err(refused());
                        }
                        list.push(pack);
                    }
                }
                #[cfg(feature = "direct-objects")]
                if pending.is_some() {
                    return Err(refused());
                }
            }
            None if !wire.objects.is_empty() => return Err(refused()),
            None => (),
        }
        if self.scope(conn)? != epoch {
            return Err(refused());
        }
        Ok(wire.rpc)
    }
    #[cfg(feature = "direct-objects")]
    fn prefix(&self, epoch: u64, recipient: EndpointId, body: &[u8]) -> Result<[u8; 32]> {
        let dir = self.peers.read().map_err(|_| refused())?;
        if dir.epoch != epoch {
            return Err(refused());
        }
        let mut h =
            blake3::Hasher::new_keyed(dir.object_key.as_ref().ok_or_else(refused)?.as_bytes());
        h.update(b"gleanit/pack-reference/2");
        h.update(self.agent.as_bytes());
        h.update(&epoch.to_be_bytes());
        h.update(recipient.as_bytes());
        h.update(body);
        Ok(*h.finalize().as_bytes())
    }
    #[cfg(feature = "direct-objects")]
    async fn fetch(&self, rpc: &Connection, r: &PackRef, output: &mut Vec<u8>) -> Result<()> {
        use iroh_blobs::{Hash, get::fsm, protocol::GetRequest};
        let PeerPathKind::DirectIp { addr, .. } = inspect_connection_best_path(rpc) else {
            return Err(refused());
        };
        // Never consume a ticket URL or endpoint from the peer. Use the TLS identity
        // and selected data socket of *this* RPC, and only our relay-disabled endpoint.
        let conn = self
            .endpoint
            .connect(EndpointAddr::new(rpc.remote_id()).with_ip_addr(addr), ALPN)
            .await
            .map_err(|_| refused())?;
        self.await_selected(&conn).await?;
        if self.scope(&conn)? != r.epoch {
            return Err(refused());
        }
        let linked = fsm::start(
            conn.clone(),
            GetRequest::blob(Hash::from_bytes(r.hash)),
            Default::default(),
        )
        .next()
        .await
        .map_err(|_| refused())?;
        let fsm::ConnectedNext::StartRoot(root) = linked.next().await.map_err(|_| refused())?
        else {
            return Err(refused());
        };
        let (content, size) = root.next().next().await.map_err(|_| refused())?;
        if size != r.bytes {
            return Err(refused());
        }
        let (end, bytes) = content
            .concatenate_into_vec()
            .await
            .map_err(|_| refused())?;
        let fsm::EndBlobNext::Closing(closing) = end.next() else {
            return Err(refused());
        };
        closing.next().await.map_err(|_| refused())?;
        if self.scope(&conn)? != r.epoch {
            return Err(refused());
        }
        let (prefix, body) = bytes.split_at_checked(32).ok_or_else(refused)?;
        if prefix != self.prefix(r.epoch, self.endpoint.id(), body)? {
            return Err(refused());
        }
        output.extend_from_slice(body);
        Ok(())
    }

    #[cfg(feature = "direct-objects")]
    fn decode_header(&self, body: &[u8]) -> Result<SealedPackfile> {
        let (pack, rest): (SealedPackfile, _) =
            postcard::take_from_bytes(body).map_err(|_| refused())?;
        if !rest.is_empty()
            || pack.aad.agent_id != self.agent
            || pack.aad.v != 2
            || !pack.ciphertext.is_empty()
        {
            return Err(refused());
        }
        Ok(pack)
    }
    #[cfg(feature = "direct-objects")]
    async fn await_selected(&self, conn: &Connection) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(2), async {
            while require_direct(conn).is_err() {
                if conn.close_reason().is_some() {
                    return Err(refused());
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Ok(())
        })
        .await
        .map_err(|_| refused())?
    }
    pub(super) async fn serve(&self, conn: Connection) {
        #[cfg(feature = "direct-objects")]
        {
            use iroh_blobs::{
                protocol::{GetRequest, Request},
                provider::{StreamPair, events::EventSender, handle_get},
            };
            let transfer = async {
                self.await_selected(&conn).await?;
                let epoch = self.scope(&conn)?;
                let mut pair = StreamPair::accept(&conn, EventSender::DEFAULT)
                    .await
                    .map_err(|_| refused())?;
                let Request::Get(get) = pair.read_request().await.map_err(|_| refused())? else {
                    return Err(refused());
                };
                if get != GetRequest::blob(get.hash) || self.scope(&conn)? != epoch {
                    return Err(refused());
                }
                let key = (conn.remote_id(), epoch, *get.hash.as_bytes());
                let (store, expires) = {
                    let grants = self.grants.lock().map_err(|_| refused())?;
                    let grant = grants
                        .get(&key)
                        .filter(|g| g.expires > Instant::now())
                        .ok_or_else(refused)?;
                    (grant.store.clone(), grant.expires)
                };
                handle_get(pair, store.into(), get)
                    .await
                    .map_err(|_| refused())?;
                let mut grants = self.grants.lock().map_err(|_| refused())?;
                if grants
                    .get(&key)
                    .is_some_and(|grant| grant.expires == expires)
                {
                    grants.remove(&key);
                }
                Ok::<(), QuetzalcoatlError>(())
            };
            if matches!(
                tokio::time::timeout(Duration::from_secs(30), transfer).await,
                Ok(Ok(()))
            ) {
                conn.closed().await;
                return;
            }
        }
        conn.close(403u32.into(), b"scoped GET refused");
    }
}
