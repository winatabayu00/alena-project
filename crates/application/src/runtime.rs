//! Runtime adapter port, capability handling and snapshot reconciliation (docs/06).

use crate::sql::{all, exec, one, opt, Get};
use crate::{digest, new_id, params, Actor, ActorKind, App, Ctx};
use alena_domain::{self as domain, AppError, Code, Result, RuntimeState};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct RuntimeInfo {
    pub version: String,
    pub protocol: i64,
    /// False means read-only: the protocol was never verified.
    pub verified: bool,
}

#[derive(Debug, Clone)]
pub struct AgentObservation {
    pub external_workspace_id: String,
    pub pane_id: String,
    pub terminal_id: String,
    pub agent: String,
    pub session_ref: Option<String>,
    pub name: Option<String>,
    pub state: RuntimeState,
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub workspaces: Vec<(String, String)>,
    pub agents: Vec<AgentObservation>,
}

/// Whether text reached the agent.
#[derive(Debug, Clone, PartialEq)]
pub enum Delivery {
    Sent,
    /// Definitely nothing was sent.
    NotSent(String),
    /// It may have been sent. Never retried automatically.
    Unknown(String),
}

#[async_trait]
pub trait RuntimeAdapter: Send + Sync {
    async fn probe(&self) -> Result<RuntimeInfo>;
    async fn snapshot(&self) -> Result<Snapshot>;
    /// Returns when the snapshot should be re-read (event, loss or disconnect).
    async fn wait_for_change(&self, panes: &[String]) -> Result<()>;
    async fn prompt(&self, pane_id: &str, text: &str) -> Delivery;
    async fn focus(&self, pane_id: &str) -> Result<()>;
    /// A new workspace in this folder with a coding agent started in it, connected to the
    /// given MCP config. Returns its id.
    async fn open_project(&self, _path: &str, _label: &str, _mcp_config: &str) -> Result<String> {
        Err(AppError::new(
            Code::UnsupportedCapability,
            "this runtime cannot open a project",
        ))
    }
    /// Recent terminal text, for the owner to look at. Never stored.
    async fn screen(&self, _pane_id: &str) -> Result<String> {
        Err(AppError::new(
            Code::UnsupportedCapability,
            "this runtime cannot show its screen",
        ))
    }
}

#[derive(Debug, Clone)]
pub struct Endpoint {
    pub kind: String,
    pub name: String,
    pub endpoint: String,
}

pub trait AdapterFactory: Send + Sync {
    /// Local sessions that could be connected. Never starts anything.
    fn discover(&self) -> Vec<Endpoint>;
    fn create(&self, endpoint: &Endpoint) -> Result<Arc<dyn RuntimeAdapter>>;
}

pub fn occupant_key(a: &AgentObservation) -> String {
    identity(&a.terminal_id, &a.agent, a.session_ref.as_deref())
}

/// The key and session name of what is in the pane now. A runtime may name the session only after
/// the agent started: that is the same occupant, so its identity (and every request bound to it)
/// must not change.
pub(crate) fn same_occupant(
    a: &AgentObservation,
    stored: Option<&Value>,
) -> (String, Option<String>) {
    let unnamed = identity(&a.terminal_id, &a.agent, None);
    if let Some(old) = stored.filter(|o| o.s("occupant_key") == unnamed) {
        // The stored row carries the name once one was learned.
        let learned = old["capabilities"]["session_ref"].as_str();
        if a.session_ref.is_none() || learned.is_none() || learned == a.session_ref.as_deref() {
            let name = a
                .session_ref
                .clone()
                .or_else(|| learned.map(str::to_string));
            return (unnamed, name);
        }
    }
    (occupant_key(a), a.session_ref.clone())
}

fn identity(terminal: &str, agent: &str, session: Option<&str>) -> String {
    digest(&format!("{terminal}\n{agent}\n{}", session.unwrap_or("")))
}

/// Immutable identity of a dispatch or approval target.
pub fn target_fingerprint(session: &Value) -> String {
    digest(&format!(
        "{}\n{}\n{}\n{}\n{}",
        session.s("connection_id"),
        session.s("external_session_id"),
        session.s("external_pane_id"),
        session.s("occupant_key"),
        session.s("connection_generation"),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    kind: Option<String>,
    name: String,
    endpoint: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectionId {
    connection_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    workspace_id: String,
    connection_id: String,
    external_workspace_id: String,
    external_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkId {
    link_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentList {
    workspace_id: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenProject {
    workspace_id: String,
    connection_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Screen {
    target_session_id: String,
    target_fingerprint: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionId {
    target_session_id: String,
}

/// Observed state older than this is not fresh.
const FRESH_SECONDS: i64 = 90;

const AGENT_SQL: &str =
    "SELECT a.*, c.status AS connection_status, c.name AS connection_name, l.workspace_id \
    FROM agent_sessions a JOIN runtime_connections c ON c.id=a.connection_id \
    LEFT JOIN workspace_links l ON l.connection_id=a.connection_id AND l.revoked_at IS NULL \
    AND l.id=a.workspace_link_id";

fn describe(ctx: &Ctx<'_>, mut a: Value) -> Value {
    let fresh = a.s("connection_status") == "online"
        && chrono::DateTime::parse_from_rfc3339(a.s("observed_at"))
            .is_ok_and(|t| (ctx.now - t.to_utc()).num_seconds() < FRESH_SECONDS);
    // Stale data is never presented as idle or finished.
    if !fresh && a.so("ended_at").is_none() {
        let offline = a.s("connection_status") == "offline";
        a["observed_state"] = json!(if offline { "offline" } else { "stale" });
    }
    a["fresh"] = json!(fresh);
    a["target_fingerprint"] = json!(target_fingerprint(&a));
    a
}

pub async fn session(ctx: &mut Ctx<'_>, id: &str) -> Result<Value> {
    let a = one(
        ctx.tx,
        "agent",
        &format!("{AGENT_SQL} WHERE a.id=?"),
        &[json!(id)],
    )
    .await?;
    if ctx.actor.workspaces.is_some() {
        ctx.scope(
            a.so("workspace_id")
                .ok_or_else(|| AppError::forbidden("Agent is not in your workspace"))?,
        )?;
    }
    Ok(describe(ctx, a))
}

pub async fn handle(app: &App, ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "runtimes.discover" => {
            let found: Vec<Value> = app
                .factory()
                .map(|f| f.discover())
                .unwrap_or_default()
                .into_iter()
                .map(|e| json!({ "kind": e.kind, "name": e.name, "endpoint": e.endpoint }))
                .collect();
            Ok(json!({ "items": found }))
        }
        "runtimes.list" => Ok(
            json!({ "items": all(ctx.tx, "SELECT * FROM runtime_connections WHERE kind<>'alena' ORDER BY created_at", &[]).await? }),
        ),
        "runtimes.connect" => {
            let p: Connect = params(p)?;
            let kind = p.kind.unwrap_or_else(|| "herdr".into());
            let endpoint = Endpoint {
                kind: kind.clone(),
                name: domain::text("name", &p.name, 80)?,
                endpoint: domain::text("endpoint", &p.endpoint, 1024)?,
            };
            // Validates the endpoint before anything is stored.
            app.factory()
                .ok_or_else(|| {
                    AppError::new(
                        Code::AdapterUnavailable,
                        "no runtime adapters in this build",
                    )
                })?
                .create(&endpoint)?;
            let existing = opt(
                ctx.tx,
                "SELECT id,version FROM runtime_connections WHERE kind=? AND endpoint_ref=?",
                &[json!(kind), json!(endpoint.endpoint)],
            )
            .await?;
            let now = ctx.stamp();
            let (id, version) = match existing {
                Some(c) => (c.s("id").to_string(), c.i("version") + 1),
                None => (new_id(), 1),
            };
            exec(
                ctx.tx,
                "INSERT INTO runtime_connections(id,kind,name,endpoint_ref,generation,status,version,created_at,updated_at) \
                 VALUES(?,?,?,?,?,'connecting',?,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name, \
                 generation=excluded.generation, status='connecting', version=excluded.version, updated_at=excluded.updated_at",
                &[json!(id), json!(kind), json!(endpoint.name), json!(endpoint.endpoint), json!(new_id()), json!(version), now.clone(), now],
            )
            .await?;
            ctx.emit(
                "runtime.changed",
                "runtime",
                &id,
                version,
                None,
                json!({ "status": "connecting" }),
            )
            .await?;
            Ok(ctx.ack(&id, version))
        }
        "runtimes.disconnect" => {
            let p: ConnectionId = params(p)?;
            let c = one(
                ctx.tx,
                "connection",
                "SELECT * FROM runtime_connections WHERE id=?",
                &[json!(p.connection_id)],
            )
            .await?;
            let version = c.i("version") + 1;
            exec(
                ctx.tx,
                "UPDATE runtime_connections SET status='offline', version=?, updated_at=? WHERE id=?",
                &[json!(version), ctx.stamp(), json!(p.connection_id)],
            )
            .await?;
            ctx.emit(
                "runtime.changed",
                "runtime",
                &p.connection_id,
                version,
                None,
                json!({ "status": "offline" }),
            )
            .await?;
            Ok(ctx.ack(&p.connection_id, version))
        }
        "workspaces.link_runtime" => {
            let p: Link = params(p)?;
            crate::workspaces::active(ctx, &p.workspace_id).await?;
            one(
                ctx.tx,
                "connection",
                "SELECT id FROM runtime_connections WHERE id=?",
                &[json!(p.connection_id)],
            )
            .await?;
            let id = new_id();
            exec(
                ctx.tx,
                "INSERT INTO workspace_links(id,workspace_id,connection_id,external_workspace_id,external_path,confirmed_at) VALUES(?,?,?,?,?,?)",
                &[
                    json!(id),
                    json!(p.workspace_id),
                    json!(p.connection_id),
                    json!(domain::text("external_workspace_id", &p.external_workspace_id, 200)?),
                    json!(p.external_path),
                    ctx.stamp(),
                ],
            )
            .await?;
            exec(
                ctx.tx,
                "UPDATE agent_sessions SET workspace_link_id=? WHERE connection_id=? AND ended_at IS NULL AND \
                 json_extract(capabilities_json,'$.external_workspace_id')=?",
                &[json!(id), json!(p.connection_id), json!(p.external_workspace_id)],
            )
            .await?;
            ctx.emit(
                "workspace.linked",
                "workspace",
                &p.workspace_id,
                1,
                Some(&p.workspace_id),
                json!({ "link_id": id }),
            )
            .await?;
            Ok(ctx.ack(&id, 1))
        }
        "workspaces.unlink_runtime" => {
            let p: LinkId = params(p)?;
            let link = one(
                ctx.tx,
                "link",
                "SELECT * FROM workspace_links WHERE id=?",
                &[json!(p.link_id)],
            )
            .await?;
            exec(
                ctx.tx,
                "UPDATE workspace_links SET revoked_at=?, version=version+1 WHERE id=?",
                &[ctx.stamp(), json!(p.link_id)],
            )
            .await?;
            exec(
                ctx.tx,
                "UPDATE agent_sessions SET workspace_link_id=NULL WHERE workspace_link_id=?",
                &[json!(p.link_id)],
            )
            .await?;
            ctx.emit(
                "workspace.linked",
                "workspace",
                link.s("workspace_id"),
                1,
                link.so("workspace_id"),
                json!({ "revoked": true }),
            )
            .await?;
            Ok(ctx.ack(&p.link_id, link.i("version") + 1))
        }
        "workspaces.links" => Ok(
            json!({ "items": all(ctx.tx, "SELECT * FROM workspace_links WHERE revoked_at IS NULL", &[]).await? }),
        ),
        "agents.list" => {
            let p: AgentList = params(p)?;
            let limit = p.limit.unwrap_or(50).clamp(1, 200);
            let offset: i64 = p.cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
            let mut sql = format!("{AGENT_SQL} WHERE a.ended_at IS NULL AND c.kind<>'alena'");
            let mut args = vec![];
            if let Some(w) = &p.workspace_id {
                ctx.scope(w)?;
                sql.push_str(" AND l.workspace_id=?");
                args.push(json!(w));
            } else if ctx.actor.workspaces.is_some() {
                return Err(AppError::forbidden(
                    "workspace_id is required for this actor",
                ));
            }
            sql.push_str(" ORDER BY a.created_at, a.id LIMIT ? OFFSET ?");
            args.push(json!(limit + 1));
            args.push(json!(offset));
            let mut rows = all(ctx.tx, &sql, &args).await?;
            let next = (rows.len() as i64 > limit).then(|| (offset + limit).to_string());
            rows.truncate(limit as usize);
            let items: Vec<Value> = rows.into_iter().map(|a| describe(ctx, a)).collect();
            Ok(json!({ "items": items, "next_cursor": next }))
        }
        "agents.get" => {
            let p: SessionId = params(p)?;
            session(ctx, &p.target_session_id).await
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}

impl App {
    fn system_actor() -> Actor {
        let mut a = Actor::owner(ActorKind::OwnerUi);
        a.id = "system".into();
        a
    }

    /// Focusing a pane types nothing, so it needs no durable job.
    pub(crate) async fn open_origin(&self, p: Value) -> Result<Value> {
        let p: SessionId = params(p)?;
        let (connection, pane, fingerprint_ok) = {
            let a = self
                .read_as(
                    &Self::system_actor(),
                    "agents.get",
                    json!({ "target_session_id": p.target_session_id }),
                )
                .await?;
            (
                a.s("connection_id").to_string(),
                a.s("external_pane_id").to_string(),
                a.so("ended_at").is_none(),
            )
        };
        if !fingerprint_ok {
            return Err(AppError::new(
                Code::TargetStale,
                "That agent pane no longer exists",
            ));
        }
        self.adapter(&connection).await?.focus(&pane).await?;
        Ok(json!({ "focused": true }))
    }

    /// An owner's click only. It runs outside a transaction and is never retried.
    pub(crate) async fn open_project(&self, actor: &Actor, p: Value) -> Result<Value> {
        let p: OpenProject = params(p)?;
        let w = self
            .read_as(
                actor,
                "workspaces.get",
                json!({ "workspace_id": p.workspace_id }),
            )
            .await?;
        let folder = w
            .so("local_path")
            .filter(|f| std::path::Path::new(f).is_dir())
            .ok_or_else(|| AppError::bad("this workspace has no folder on this Mac"))?;
        let adapter = self.adapter(&p.connection_id).await?;
        let settings = self.read_as(actor, "settings.get", json!({})).await?;
        let days = settings["values"]["agent_grant_days"]
            .as_i64()
            .unwrap_or(30);
        let label: String = format!("agent · {}", w.s("name"))
            .chars()
            .take(60)
            .collect();
        let grant = Box::pin(self.execute(
            actor,
            "grants.create",
            json!({
                "kind": "external_pm", "label": label, "workspace_ids": [p.workspace_id],
                "ttl_hours": 24 * days, "idempotency_key": format!("open-grant-{}", new_id()),
            }),
        ))
        .await?;
        let external = match adapter
            .open_project(folder, w.s("name"), grant.s("mcp_config"))
            .await
        {
            Ok(external) => external,
            Err(e) => {
                // Even if the agent did start, losing Alena access is the safe side.
                Box::pin(self.execute(
                    actor,
                    "grants.revoke",
                    json!({ "grant_id": grant["id"], "idempotency_key": format!("open-revoke-{}", new_id()) }),
                ))
                .await?;
                return Err(e);
            }
        };
        self.label_grant(actor, grant.s("id"), &format!("{label} ({external})"))
            .await?;
        Box::pin(self.execute(
            actor,
            "workspaces.link_runtime",
            json!({
                "workspace_id": p.workspace_id, "connection_id": p.connection_id,
                "external_workspace_id": external, "external_path": folder,
                "idempotency_key": format!("open-project-{}", new_id()),
            }),
        ))
        .await
    }

    /// Say which runtime workspace holds the credential, so the owner can tell grants apart.
    async fn label_grant(&self, actor: &Actor, id: &str, label: &str) -> Result<()> {
        let mut tx = self.begin(actor).await?;
        exec(
            tx.ctx().tx,
            "UPDATE client_grants SET label=? WHERE id=?",
            &[json!(label), json!(id)],
        )
        .await?;
        tx.commit().await
    }

    pub(crate) async fn screen(&self, p: Value) -> Result<Value> {
        let p: Screen = params(p)?;
        let a = self
            .read_as(
                &Self::system_actor(),
                "agents.get",
                json!({ "target_session_id": p.target_session_id }),
            )
            .await?;
        if a.so("ended_at").is_some() || target_fingerprint(&a) != p.target_fingerprint {
            return Err(AppError::new(
                Code::TargetStale,
                "That agent session changed; pick it again",
            ));
        }
        let text = self
            .adapter(a.s("connection_id"))
            .await?
            .screen(a.s("external_pane_id"))
            .await?;
        Ok(json!({ "text": alena_domain::redact(&text) }))
    }

    pub(crate) async fn adapter(&self, connection_id: &str) -> Result<Arc<dyn RuntimeAdapter>> {
        self.adapters
            .read()
            .await
            .get(connection_id)
            .cloned()
            .ok_or_else(|| AppError::new(Code::AdapterUnavailable, "Runtime is not connected"))
    }

    /// Start and stop one sync task per enabled connection.
    pub async fn supervise_runtimes(self: &Arc<Self>) -> Result<()> {
        let rows = self
            .query("SELECT * FROM runtime_connections WHERE kind<>'alena'", &[])
            .await?;
        for c in rows {
            let id = c.s("id").to_string();
            let generation = c.s("generation").to_string();
            let running = self.looping.lock().is_ok_and(|l| l.contains(&generation));
            if c.s("status") != "offline" && !running {
                let Some(factory) = self.factory() else {
                    continue;
                };
                let endpoint = Endpoint {
                    kind: c.s("kind").into(),
                    name: c.s("name").into(),
                    endpoint: c.s("endpoint_ref").into(),
                };
                let Ok(adapter) = factory.create(&endpoint) else {
                    continue;
                };
                self.adapters
                    .write()
                    .await
                    .insert(id.clone(), adapter.clone());
                if let Ok(mut l) = self.looping.lock() {
                    l.insert(generation.clone());
                }
                let app = self.clone();
                let name = c.s("name").to_string();
                tokio::spawn(async move {
                    app.clone()
                        .sync_loop(id, generation.clone(), name, adapter)
                        .await;
                    if let Ok(mut l) = app.looping.lock() {
                        l.remove(&generation);
                    }
                });
            }
        }
        Ok(())
    }

    async fn sync_loop(
        self: Arc<Self>,
        id: String,
        generation: String,
        name: String,
        adapter: Arc<dyn RuntimeAdapter>,
    ) {
        let mut backoff = 1;
        loop {
            // Disconnect or reconnect replaces the generation, ending this task.
            let current = self
                .query(
                    "SELECT status,generation FROM runtime_connections WHERE id=?",
                    &[json!(id)],
                )
                .await
                .ok()
                .and_then(|r| r.into_iter().next());
            match current {
                Some(c) if c.s("generation") == generation && c.s("status") != "offline" => {}
                Some(c) => {
                    if c.s("status") == "offline" {
                        self.adapters.write().await.remove(&id);
                    }
                    return;
                }
                None => return,
            }
            match self
                .sync_once(&id, &generation, &name, adapter.as_ref())
                .await
            {
                Ok(panes) => {
                    backoff = 1;
                    // Events are invalidation hints; the periodic timeout is the polling fallback.
                    let wait = adapter.wait_for_change(&panes);
                    if let Ok(Err(e)) = tokio::time::timeout(Duration::from_secs(30), wait).await {
                        tracing::debug!(error = %e, "event stream lost");
                        let _ = self.set_connection(&id, &generation, "stale", None).await;
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
                Err(e) => {
                    let status = if e.code == Code::UnsupportedCapability {
                        "unsupported"
                    } else {
                        "stale"
                    };
                    let _ = self.set_connection(&id, &generation, status, None).await;
                    tokio::time::sleep(Duration::from_secs(backoff)).await;
                    backoff = (backoff * 2).min(30);
                }
            }
        }
    }

    async fn set_connection(
        &self,
        id: &str,
        generation: &str,
        status: &str,
        info: Option<&RuntimeInfo>,
    ) -> Result<()> {
        let actor = Self::system_actor();
        let mut tx = self.begin(&actor).await?;
        let mut ctx = tx.ctx();
        let c = one(
            ctx.tx,
            "connection",
            "SELECT * FROM runtime_connections WHERE id=?",
            &[json!(id)],
        )
        .await?;
        if c.s("generation") != generation || c.s("status") == "offline" {
            return Ok(());
        }
        let changed = c.s("status") != status;
        let version = c.i("version") + i64::from(changed);
        let capabilities = info.map(|i| {
            json!({ "discover": true, "snapshot": true, "events": true, "focus": true, "prompt": i.verified }).to_string()
        });
        let now = ctx.stamp();
        exec(
            ctx.tx,
            "UPDATE runtime_connections SET status=?, protocol_version=COALESCE(?,protocol_version), \
             capabilities_json=COALESCE(?,capabilities_json), last_seen_at=CASE WHEN ?='online' THEN ? ELSE last_seen_at END, \
             version=?, updated_at=? WHERE id=?",
            &[json!(status), json!(info.map(|i| i.protocol.to_string())), json!(capabilities), json!(status), now.clone(), json!(version), now, json!(id)],
        )
        .await?;
        if changed {
            ctx.emit(
                "runtime.changed",
                "runtime",
                id,
                version,
                None,
                json!({ "status": status }),
            )
            .await?;
        }
        tx.commit().await
    }

    /// Read authoritative state and fold it into the cache.
    pub async fn sync_once(
        &self,
        id: &str,
        generation: &str,
        name: &str,
        adapter: &dyn RuntimeAdapter,
    ) -> Result<Vec<String>> {
        let info = adapter.probe().await?;
        let snapshot = adapter.snapshot().await?;
        self.set_connection(id, generation, "online", Some(&info))
            .await?;
        let actor = Self::system_actor();
        let mut tx = self.begin(&actor).await?;
        let mut ctx = tx.ctx();
        let now = ctx.stamp();
        let known = all(
            ctx.tx,
            "SELECT * FROM agent_sessions WHERE connection_id=? AND ended_at IS NULL",
            &[json!(id)],
        )
        .await?;
        let mut seen = vec![];
        for a in &snapshot.agents {
            let kept = known.iter().find(|o| {
                o.s("external_pane_id") == a.pane_id && o.s("connection_generation") == generation
            });
            let (key, session_ref) = same_occupant(a, kept);
            let link = opt(
                ctx.tx,
                "SELECT id FROM workspace_links WHERE connection_id=? AND external_workspace_id=? AND revoked_at IS NULL",
                &[json!(id), json!(a.external_workspace_id)],
            )
            .await?
            .map(|l| l.s("id").to_string());
            // A new occupant in a pane ends the previous session first.
            for old in &known {
                if old.s("external_pane_id") == a.pane_id
                    && (old.s("occupant_key") != key
                        || old.s("connection_generation") != generation)
                {
                    crate::approvals::target_gone(&mut ctx, old.s("id")).await?;
                    exec(
                        ctx.tx,
                        "UPDATE agent_sessions SET ended_at=?, updated_at=? WHERE id=?",
                        &[now.clone(), now.clone(), json!(old.s("id"))],
                    )
                    .await?;
                }
            }
            let prior = opt(
                ctx.tx,
                "SELECT * FROM agent_sessions WHERE connection_id=? AND external_session_id=? AND external_pane_id=? \
                 AND occupant_key=? AND connection_generation=?",
                &[json!(id), json!(name), json!(a.pane_id), json!(key), json!(generation)],
            )
            .await?;
            let folder = a
                .cwd
                .as_deref()
                .and_then(|c| std::path::Path::new(c).file_name())
                .map(|f| f.to_string_lossy().into_owned());
            let display = a.name.clone().unwrap_or_else(|| match &folder {
                Some(folder) => format!("{} · {folder} ({})", a.agent, a.pane_id),
                None => format!("{} {}", a.agent, a.pane_id),
            });
            let meta = json!({ "external_workspace_id": a.external_workspace_id, "cwd": a.cwd, "session_ref": session_ref })
                .to_string();
            let session = match prior {
                Some(old) => {
                    let changed =
                        old.s("observed_state") != a.state.as_str() || old.so("ended_at").is_some();
                    let version = old.i("version") + i64::from(changed);
                    exec(
                        ctx.tx,
                        "UPDATE agent_sessions SET observed_state=?, observed_at=?, ended_at=NULL, workspace_link_id=?, \
                         display_name=?, capabilities_json=?, version=?, updated_at=? WHERE id=?",
                        &[json!(a.state.as_str()), now.clone(), json!(link), json!(display), json!(meta), json!(version), now.clone(), json!(old.s("id"))],
                    )
                    .await?;
                    if changed {
                        ctx.emit(
                            "agent.changed",
                            "agent",
                            old.s("id"),
                            version,
                            None,
                            json!({ "state": a.state.as_str() }),
                        )
                        .await?;
                    }
                    old.s("id").to_string()
                }
                None => {
                    let sid = new_id();
                    exec(
                        ctx.tx,
                        "INSERT INTO agent_sessions(id,connection_id,workspace_link_id,external_session_id,external_pane_id,occupant_key,\
                         identity_verified,connection_generation,provider,display_name,observed_state,observed_at,capabilities_json,created_at,updated_at) \
                         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                        &[
                            json!(sid), json!(id), json!(link), json!(name), json!(a.pane_id), json!(key),
                            json!(!a.terminal_id.is_empty() && a.session_ref.is_some()), json!(generation), json!(a.agent),
                            json!(display), json!(a.state.as_str()), now.clone(), json!(meta), now.clone(), now.clone(),
                        ],
                    )
                    .await?;
                    ctx.emit(
                        "agent.changed",
                        "agent",
                        &sid,
                        1,
                        None,
                        json!({ "state": a.state.as_str() }),
                    )
                    .await?;
                    sid
                }
            };
            seen.push(session);
        }
        for old in &known {
            if !seen.iter().any(|s| s == old.s("id")) {
                crate::approvals::target_gone(&mut ctx, old.s("id")).await?;
                exec(ctx.tx, "UPDATE agent_sessions SET ended_at=?, observed_state='offline', updated_at=? WHERE id=? AND ended_at IS NULL",
                    &[now.clone(), now.clone(), json!(old.s("id"))]).await?;
                ctx.emit(
                    "agent.changed",
                    "agent",
                    old.s("id"),
                    old.i("version"),
                    None,
                    json!({ "state": "offline" }),
                )
                .await?;
            }
        }
        tx.commit().await?;
        Ok(snapshot.agents.iter().map(|a| a.pane_id.clone()).collect())
    }
}
