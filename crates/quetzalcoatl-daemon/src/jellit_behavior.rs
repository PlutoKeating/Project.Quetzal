//! Local, observation-only source ledger; nothing is fed to the graph, a host or a model.
use std::{collections::BTreeMap, fs, path::Path};

use quetzalcoatl_fabric::jellit::{BehaviorClient, Reply, deletion_capability};
use quetzalcoatl_types::{AgentId, QuetzalcoatlError, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use uuid::Uuid;

const V1: &str = "jellit.behavior.v1";
pub const READ_SCOPE: &str = "jellit.behavior.read";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub agent_id: AgentId,
    pub connection_id: Uuid,
}

/// Trusted in-process inputs from the future owner consent + verified CausallyID
/// adapter. The authenticated local owner subject is independent of the JellIt
/// access token. No Debug, Deserialize, token file or refresh path.
pub struct AuthorizedRead<'a> {
    pub owner_sub: &'a str,
    pub access_token: &'a str,
}

pub enum Operation<'a> {
    Bind(AuthorizedRead<'a>),
    BindWithRetainedHistory(AuthorizedRead<'a>),
    Pull(AuthorizedRead<'a>),
    Reauthorize(AuthorizedRead<'a>),
    CheckDeletion,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Observed {
        cursor: u64,
        items: usize,
        events: usize,
    },
    NeedsReauth,
    NoCompletedDeletion,
    DeletionPending,
    SourceErased,
}

fn invalid() -> QuetzalcoatlError {
    QuetzalcoatlError::IntegrityViolation {
        detail: "invalid JellIt behavior contract or connection state".into(),
    }
}
fn rejected() -> QuetzalcoatlError {
    QuetzalcoatlError::CredentialRejected {
        detail: "JellIt owner / connection / read grant mismatch".into(),
    }
}
fn io(_: std::io::Error) -> QuetzalcoatlError {
    QuetzalcoatlError::StorageError {
        detail: "cannot access local JellIt observation ledger".into(),
    }
}
fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| invalid())
}

impl AuthorizedRead<'_> {
    fn capability(&self) -> Result<String> {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        #[derive(Deserialize)]
        struct Claims {
            sub: String,
            scp: Option<Vec<String>>,
            scope: Option<String>,
        }
        // Read the claims from the exact bearer sent to the fixed TLS origin. This
        // only rejects mismatches; binding requires that edge verifies its signature,
        // issuer, audience and expiry and returns an authenticated snapshot.
        let mut parts = self.access_token.split('.');
        let (Some(_), Some(payload), Some(_), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(rejected());
        };
        let bytes = URL_SAFE_NO_PAD.decode(payload).map_err(|_| rejected())?;
        let claims: Claims = serde_json::from_slice(&bytes).map_err(|_| rejected())?;
        let scopes = claims.scp.unwrap_or_else(|| {
            claims
                .scope
                .as_deref()
                .unwrap_or_default()
                .split_ascii_whitespace()
                .map(str::to_owned)
                .collect()
        });
        let mut read = false;
        for scope in scopes {
            match scope.as_str() {
                READ_SCOPE => read = true,
                "openid" | "profile" | "email" => (),
                _ => return Err(rejected()),
            }
        }
        if !read || self.owner_sub.is_empty() || self.owner_sub != claims.sub {
            return Err(rejected());
        }
        Ok(deletion_capability(self.owner_sub))
    }
}

#[derive(Serialize, Deserialize)]
struct Source {
    source_product: String,
    source_item_id: String,
    source_revision: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Item {
    item_id: String,
    revision: u64,
    status: String,
    due_at: Option<String>,
    updated_at: String,
    muted: bool,
    source: Option<Source>,
}

#[derive(Deserialize)]
struct Snapshot {
    schema_version: String,
    generation: u64,
    head_cursor: u64,
    oldest_cursor: u64,
    generated_at: String,
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Page {
    schema_version: String,
    after: u64,
    limit: u64,
    head_cursor: u64,
    oldest_cursor: u64,
    next_after: u64,
    has_more: bool,
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Scope {
    purpose: String,
    fields: Vec<String>,
}

// Positive field projection. Never persist a generic JSON payload: upstream can
// legitimately send e.g. window.created.payload.reason_text, outside this purpose.
#[derive(Deserialize, Default)]
struct Fields {
    item_id: Option<String>,
    decision_id: Option<String>,
    decision: Option<String>,
    status: Option<String>,
    rating: Option<f64>,
    channel: Option<String>,
}

#[derive(Deserialize)]
struct Event {
    schema_version: String,
    event_id: String,
    cursor: u64,
    aggregate_type: String,
    aggregate_id: String,
    kind: String,
    revision: u64,
    occurred_at: String,
    authority: Option<Authority>,
    scope: Option<Scope>,
    payload: Option<Fields>,
    source: Option<Source>,
    tombstone: bool,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Authority {
    UserBehavior,
    DeliveryReceipt,
    RealityReceipt,
    ModelInterpretation,
    Draft,
    SystemFact,
}

#[derive(Serialize, Deserialize)]
struct Observation {
    item_id: Option<String>,
    aggregate_type: String,
    aggregate_id: String,
    revision: u64,
    kind: String,
    authority: Authority,
    occurred_at: String,
    source: Option<Source>,
    decision: Option<Decision>,
    rating: Option<f64>,
    channel: Option<String>,
    user_reported_completion: bool,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Now,
    Later,
    Drop,
    Rescue,
}

#[derive(Serialize, Deserialize)]
struct Ledger {
    binding: Binding,
    capability: String,
    bound_at_ms: i64,
    needs_reauth: bool,
    cursor: u64,
    items: BTreeMap<String, Item>,
    observations: BTreeMap<String, Observation>, // stable producer event_id
}

impl Ledger {
    fn save(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(self).map_err(|_| invalid())?;
        crate::daemon::write_private_file_atomic(path, &bytes)
    }

    fn apply(&mut self, e: Event) -> Result<()> {
        if e.schema_version != V1 || e.event_id.is_empty() || e.aggregate_id.is_empty() {
            return Err(invalid());
        }
        if e.tombstone {
            if e.aggregate_type != "item"
                || !matches!(e.kind.as_str(), "item.deleted" | "item.source_deleted")
            {
                return Err(invalid());
            }
            self.observations
                .retain(|_, o| o.item_id.as_deref() != Some(&e.aggregate_id));
            // The snapshot is taken at the target cursor, AFTER this tombstone. A
            // subsequent explicit restoration may already be present in that snapshot.
            return Ok(());
        }
        let authority = e.authority.ok_or_else(invalid)?;
        if e.scope
            .as_ref()
            .is_some_and(|s| s.purpose != "behavior_evidence")
        {
            return Err(invalid());
        }
        let allows = |field: &str| {
            e.scope
                .as_ref()
                .is_none_or(|s| s.fields.iter().any(|f| f == field))
        };
        let p = e.payload.unwrap_or_default();
        let account_feedback =
            e.aggregate_type == "feedback" && p.decision_id.is_none() && e.source.is_none();
        let item = match e.aggregate_type.as_str() {
            "item" => Some(e.aggregate_id.clone()),
            "decision" | "window" | "nudge" if allows("item_id") => p.item_id,
            "feedback" if allows("decision_id") => p.decision_id.and_then(|id| {
                self.observations
                    .values()
                    .find(|o| o.aggregate_type == "decision" && o.aggregate_id == id)
                    .and_then(|o| o.item_id.clone())
            }),
            "decision" | "window" | "nudge" | "feedback" => None,
            _ => return Err(invalid()),
        };
        // No orphan evidence: feedback referencing a pre-connection decision cannot
        // safely be attributed to an item or erased by its later tombstone.
        let item_id = item.filter(|id| self.items.contains_key(id));
        if item_id.is_none() && !account_feedback {
            return Ok(());
        }
        let decision = match (
            e.kind.as_str(),
            p.decision.as_deref().filter(|_| allows("decision")),
        ) {
            ("decision.recorded", Some("now")) => Some(Decision::Now),
            ("decision.recorded", Some("later")) => Some(Decision::Later),
            ("decision.recorded", Some("drop")) => Some(Decision::Drop),
            ("decision.recorded", Some("rescue")) => Some(Decision::Rescue),
            _ => None,
        };
        let user_reported_completion = authority == Authority::UserBehavior
            && e.aggregate_type == "decision"
            && decision == Some(Decision::Now)
            && allows("status")
            && p.status.as_deref() == Some("done");
        self.observations.entry(e.event_id).or_insert(Observation {
            item_id,
            aggregate_type: e.aggregate_type,
            aggregate_id: e.aggregate_id,
            revision: e.revision,
            kind: e.kind,
            authority,
            source: e.source.filter(|_| allows("source_id")),
            occurred_at: e.occurred_at,
            decision,
            rating: p.rating.filter(|_| allows("rating")),
            channel: p.channel.filter(|c| {
                allows("channel") && matches!(c.as_str(), "push" | "in_app" | "email" | "sms")
            }),
            user_reported_completion,
        });
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    deleted: bool,
    deleted_at: i64,
    kind: String,
    version: u64,
    state: String,
}

impl Receipt {
    fn validate(&self) -> Result<()> {
        if self.version != 1
            || !self.deleted
            || self.deleted_at <= 0
            || !matches!(self.kind.as_str(), "account_purged" | "user_data_delete")
            || !matches!(self.state.as_str(), "scheduled" | "complete")
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn load(path: &Path, binding: Binding) -> Result<Option<Ledger>> {
    match fs::read(path) {
        Ok(bytes) => {
            let ledger: Ledger = decode(&bytes)?;
            if ledger.binding != binding {
                return Err(rejected());
            }
            Ok(Some(ledger))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
    }
}

async fn check_deletion(
    client: &BehaviorClient,
    path: &Path,
    capability: &str,
    ledger: Option<&Ledger>,
) -> Result<Outcome> {
    match client.deletion(capability).await? {
        Reply::Json(bytes) => {
            let receipt: Receipt = decode(&bytes)?;
            receipt.validate()?;
            if receipt.state == "scheduled" {
                return Ok(Outcome::DeletionPending);
            }
            // An old completed data wipe can survive a later explicit grant.
            if receipt.kind == "user_data_delete"
                && ledger.is_none_or(|l| receipt.deleted_at < l.bound_at_ms)
            {
                return Ok(Outcome::NoCompletedDeletion);
            }
            if ledger.is_none() {
                return Err(rejected());
            }
            fs::remove_file(path).map_err(io)?;
            Ok(Outcome::SourceErased)
        }
        Reply::MissingReceipt => Ok(Outcome::NoCompletedDeletion),
        _ => Err(invalid()),
    }
}

async fn pause(client: &BehaviorClient, path: &Path, binding: Binding) -> Result<Outcome> {
    // Reload committed state. A later page can return 401 after earlier pages
    // have been applied in memory; those pages must NEVER reach disk here.
    if let Some(mut committed) = load(path, binding)? {
        committed.needs_reauth = true;
        committed.save(path)?;
        if check_deletion(client, path, &committed.capability, Some(&committed)).await?
            == Outcome::SourceErased
        {
            return Ok(Outcome::SourceErased);
        }
    }
    Ok(Outcome::NeedsReauth)
}

fn apply_page(ledger: &mut Ledger, page: Page, after: u64, limit: u64, target: u64) -> Result<u64> {
    if page.schema_version != V1
        || page.after != after
        || page.limit != limit
        || page.oldest_cursor.saturating_sub(1) > after
        || page.head_cursor < target
        || page.has_more != (page.next_after < page.head_cursor)
        || page.next_after > target
        || page.events.is_empty()
        || page.events.len() as u64 > limit
    {
        return Err(invalid());
    }
    let mut cursor = after;
    for event in page.events {
        if cursor.checked_add(1) != Some(event.cursor) {
            return Err(invalid());
        }
        cursor = event.cursor;
        ledger.apply(event)?;
    }
    if cursor != page.next_after {
        return Err(invalid());
    }
    Ok(cursor)
}

pub(crate) async fn run(
    home: &Path,
    binding: Binding,
    operation: Operation<'_>,
) -> Result<Outcome> {
    let path = home
        .join("jellit")
        .join(binding.agent_id.to_string())
        .join(format!("{}.json", binding.connection_id));
    let prior = load(&path, binding)?;
    let client = BehaviorClient::new()?;
    let history = matches!(operation, Operation::BindWithRetainedHistory(_));
    let grant = match operation {
        Operation::CheckDeletion => {
            let ledger = prior.as_ref().ok_or_else(rejected)?;
            return check_deletion(&client, &path, &ledger.capability, Some(ledger)).await;
        }
        Operation::Bind(g) | Operation::BindWithRetainedHistory(g) if prior.is_none() => g,
        Operation::Pull(g) if prior.as_ref().is_some_and(|l| !l.needs_reauth) => g,
        Operation::Pull(_) if prior.is_some() => return Ok(Outcome::NeedsReauth),
        Operation::Reauthorize(g) if prior.as_ref().is_some_and(|l| l.needs_reauth) => g,
        _ => return Err(rejected()),
    };
    let capability = grant.capability()?;
    if prior.as_ref().is_some_and(|l| l.capability != capability) {
        return Err(rejected());
    }
    match check_deletion(&client, &path, &capability, prior.as_ref()).await? {
        Outcome::NoCompletedDeletion => (),
        status => return Ok(status),
    }
    drop(prior);

    // A retention race may invalidate the first snapshot's oldest_cursor while
    // paging. Rebuild once from a fresh snapshot, never partially replace a ledger.
    'rebuild: for attempt in 0..2 {
        let snapshot: Snapshot = match client.snapshot(grant.access_token).await? {
            Reply::Json(bytes) => decode(&bytes)?,
            Reply::AuthRequired | Reply::AccountGone => {
                return pause(&client, &path, binding).await;
            }
            _ => return Err(invalid()),
        };
        let target = snapshot.head_cursor;
        if target != snapshot.generation
            || snapshot.schema_version != V1
            || snapshot.oldest_cursor.saturating_sub(1) > target
        {
            return Err(invalid());
        }
        let at = chrono::DateTime::parse_from_rfc3339(&snapshot.generated_at)
            .map_err(|_| invalid())?
            .timestamp_millis();
        let mut ledger = load(&path, binding)?.unwrap_or_else(|| Ledger {
            binding,
            capability: capability.clone(),
            bound_at_ms: at,
            needs_reauth: false,
            cursor: if history {
                snapshot.oldest_cursor.saturating_sub(1)
            } else {
                target
            },
            items: BTreeMap::new(),
            observations: BTreeMap::new(),
        });
        if ledger.capability != capability || ledger.cursor > target {
            return Err(invalid());
        }
        let previous = std::mem::take(&mut ledger.items);
        for item in snapshot.items {
            if item.item_id.is_empty()
                || previous
                    .get(&item.item_id)
                    .is_some_and(|old| old.revision > item.revision)
                || ledger.items.insert(item.item_id.clone(), item).is_some()
            {
                return Err(invalid());
            }
        }
        ledger.observations.retain(|_, o| {
            o.item_id
                .as_ref()
                .is_none_or(|id| ledger.items.contains_key(id))
        });
        // Default first bind starts exactly at snapshot generation. After a retention gap
        // consume the remaining window; do not import history before the grant.
        let mut after = ledger.cursor.max(snapshot.oldest_cursor.saturating_sub(1));
        while after < target {
            let limit = 100.min(target - after);
            match client.events(grant.access_token, after, limit).await? {
                Reply::Json(bytes) => {
                    after = apply_page(&mut ledger, decode(&bytes)?, after, limit, target)?
                }
                Reply::CursorGone if attempt == 0 => continue 'rebuild,
                Reply::AuthRequired | Reply::AccountGone => {
                    return pause(&client, &path, binding).await;
                }
                _ => return Err(invalid()),
            }
        }
        ledger.cursor = target;
        ledger.needs_reauth = false;
        ledger.save(&path)?;
        return Ok(Outcome::Observed {
            cursor: target,
            items: ledger.items.len(),
            events: ledger.observations.len(),
        });
    }
    Err(invalid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn observation_keeps_authority_and_drops_free_text() -> Result<()> {
        let contract: serde_json::Value = decode(include_bytes!(
            "../../../docs/contracts/jellit.behavior.v1.json"
        ))?;
        assert_eq!(contract["schema_version"], V1);
        assert_eq!(contract["endpoints"]["events"]["scope"], READ_SCOPE);
        let item: Item = decode(br#"{"item_id":"i","revision":1,"status":"parked","updated_at":"2026-12-02T10:00:00Z","muted":false,"due_at":null,"source":null}"#)?;
        let mut ledger = Ledger {
            binding: Binding {
                agent_id: AgentId::new_v4(),
                connection_id: Uuid::nil(),
            },
            capability: String::new(),
            bound_at_ms: 1,
            needs_reauth: false,
            cursor: 0,
            items: BTreeMap::from([("i".into(), item)]),
            observations: BTreeMap::new(),
        };
        for (id, kind, aggregate, authority, payload, complete) in [
            (
                "1",
                "nudge.delivered",
                "nudge",
                "delivery_receipt",
                json!({"item_id":"i","channel":"push","status":"delivered","receipt_id":"r"}),
                false,
            ),
            (
                "2",
                "decision.recorded",
                "decision",
                "user_behavior",
                json!({"item_id":"i","decision":"now","status":"done"}),
                true,
            ),
            (
                "3",
                "decision.recorded",
                "decision",
                "model_interpretation",
                json!({"item_id":"i","decision":"now","status":"done","reason_text":"PRIVATE_CANARY"}),
                false,
            ),
        ] {
            let event = json!({"schema_version":V1,"event_id":id,"cursor":1,"aggregate_type":aggregate,"aggregate_id":id,"revision":1,"kind":kind,"authority":authority,"scope":null,"source":null,"occurred_at":"2026-12-02T10:00:00Z","recorded_at":"2026-12-02T10:00:00Z","payload":payload,"tombstone":false});
            for _ in 0..2 {
                ledger.apply(serde_json::from_value(event.clone()).map_err(|_| invalid())?)?;
            }
            assert_eq!(ledger.observations[id].user_reported_completion, complete);
        }
        assert_eq!(ledger.observations.len(), 3);
        assert!(
            !serde_json::to_string(&ledger)
                .map_err(|_| invalid())?
                .contains("PRIVATE_CANARY")
        );
        ledger.apply(decode(br#"{"schema_version":"jellit.behavior.v1","event_id":"t","cursor":4,"aggregate_type":"item","aggregate_id":"i","kind":"item.source_deleted","revision":2,"occurred_at":"2026-12-02T10:00:00Z","recorded_at":"2026-12-02T10:00:00Z","tombstone":true}"#)?)?;
        assert!(ledger.observations.is_empty());
        Ok(())
    }

    #[test]
    fn grant_checks_claims_from_the_presented_token() {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        for (claims, permitted) in [
            (json!({"sub":"A","scp":[READ_SCOPE]}), true),
            (json!({"sub":"B","scope":READ_SCOPE}), false),
            (json!({"sub":"A","scope":"jellit.items.read"}), false),
            (
                json!({"sub":"A","scope":"jellit.behavior.read jellit.behavior.write"}),
                false,
            ),
        ] {
            // No signature: exercises only the local mismatch rejection, never authentication.
            let token = format!("test.{}.test", URL_SAFE_NO_PAD.encode(claims.to_string()));
            assert_eq!(
                AuthorizedRead {
                    owner_sub: "A",
                    access_token: &token
                }
                .capability()
                .is_ok(),
                permitted
            );
        }
    }
}
