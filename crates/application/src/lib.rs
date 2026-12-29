//! Use cases. `App::execute` is the only write path for UI, CLI, MCP and assistant.

mod approvals;
mod assistant;
mod attachments;
pub mod auth;
mod automation;
pub mod brainstorm;
pub mod chat;
mod data;
pub mod mcp;
mod orchestrator;
mod partial;
pub mod phone;
pub mod policy;
pub mod portable;
mod productivity;
pub mod provider;
mod repo;
mod reports;
mod runs;
pub mod runtime;
pub mod spoken;
pub mod sql;
mod system;
mod tasks;
mod toolbox;
pub mod tools;
pub mod voice;
mod workspaces;

pub use approvals::confirmation_message;
pub use policy::ActorKind;

use alena_domain::{fmt_instant, AppError, Code, Result};
use alena_storage::{db_err, Db};
use chrono::{DateTime, Duration, Utc};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sql::{exec, opt, Get};
use sqlx::SqliteConnection;
use std::path::PathBuf;
use tokio::sync::{broadcast, Mutex, RwLock};

/// Authenticated identity. Built by the transport from credentials, never from params.
#[derive(Debug, Clone)]
pub struct Actor {
    pub kind: ActorKind,
    pub id: String,
    /// `None` = every workspace (owner). AI roles carry an explicit list.
    pub workspaces: Option<Vec<String>>,
    pub run_id: Option<String>,
    pub conversation_id: Option<String>,
}

impl Actor {
    pub fn owner(kind: ActorKind) -> Self {
        Self {
            kind,
            id: kind.as_str().into(),
            workspaces: None,
            run_id: None,
            conversation_id: None,
        }
    }
}

pub struct App {
    pub(crate) db: RwLock<Db>,
    pub data_dir: PathBuf,
    write: Mutex<()>,
    pub events: broadcast::Sender<i64>,
    /// Changes whenever history is replaced (restore), forcing clients to resync.
    epoch: RwLock<String>,
    pub(crate) owner_ui_hash: String,
    pub(crate) owner_cli_hash: String,
    factory: std::sync::OnceLock<std::sync::Arc<dyn runtime::AdapterFactory>>,
    provider: std::sync::OnceLock<std::sync::Arc<dyn provider::AssistantProvider>>,
    brainstormer: std::sync::OnceLock<std::sync::Arc<dyn brainstorm::Brainstormer>>,
    /// Workspaces with a brainstorm turn in flight.
    brainstorming: std::sync::Mutex<std::collections::HashSet<String>>,
    voice_engine: std::sync::OnceLock<std::sync::Arc<dyn voice::VoiceEngine>>,
    voice_requests: voice::Requests,
    partials: partial::Partials,
    chat_engine: std::sync::OnceLock<std::sync::Arc<dyn chat::ChatEngine>>,
    mcp_host: std::sync::OnceLock<mcp::McpHost>,
    phone: std::sync::Mutex<phone::Phone>,
    /// One plan from the phone at a time, so two taps start one Claude.
    phone_starting: tokio::sync::Mutex<()>,
    chats: Mutex<std::collections::HashMap<String, chat::Live>>,
    /// Held by the one background task that sends to runtimes.
    sending: std::sync::Arc<Mutex<()>>,
    chat_limits: std::sync::OnceLock<(
        std::time::Duration,
        std::time::Duration,
        std::time::Duration,
    )>,
    /// Connection generations that already have a sync loop.
    pub(crate) looping: std::sync::Mutex<std::collections::HashSet<String>>,
    pub(crate) adapters:
        RwLock<std::collections::HashMap<String, std::sync::Arc<dyn runtime::RuntimeAdapter>>>,
}

/// A locked write transaction for daemon-initiated changes.
pub(crate) struct Tx<'a> {
    app: &'a App,
    actor: &'a Actor,
    tx: sqlx::Transaction<'static, sqlx::Sqlite>,
    last_seq: i64,
    _write: tokio::sync::MutexGuard<'a, ()>,
}

impl Tx<'_> {
    pub(crate) fn ctx(&mut self) -> Ctx<'_> {
        Ctx {
            actor: self.actor,
            now: Utc::now(),
            tx: &mut self.tx,
            correlation: new_id(),
            last_seq: 0,
        }
    }
    pub(crate) async fn commit(mut self) -> Result<()> {
        self.last_seq = sql::count(
            &mut self.tx,
            "SELECT COALESCE(MAX(seq),0) FROM domain_events",
            &[],
        )
        .await?;
        self.tx.commit().await.map_err(db_err)?;
        let _ = self.app.events.send(self.last_seq);
        Ok(())
    }
}

/// One command in one transaction.
pub struct Ctx<'a> {
    pub actor: &'a Actor,
    pub now: DateTime<Utc>,
    pub tx: &'a mut SqliteConnection,
    pub correlation: String,
    last_seq: i64,
}

impl Ctx<'_> {
    pub fn stamp(&self) -> Value {
        json!(fmt_instant(self.now))
    }

    /// Restricted actors may only touch workspaces in their grant.
    pub fn scope(&self, workspace_id: &str) -> Result<()> {
        match &self.actor.workspaces {
            Some(list) if !list.iter().any(|w| w == workspace_id) => {
                Err(AppError::forbidden("Workspace is outside this grant"))
            }
            _ => Ok(()),
        }
    }

    /// Append the durable event in the same transaction as the change.
    pub async fn emit(
        &mut self,
        event_type: &str,
        kind: &str,
        entity_id: &str,
        version: i64,
        workspace_id: Option<&str>,
        payload: Value,
    ) -> Result<i64> {
        exec(
            self.tx,
            "INSERT INTO domain_events(event_id,event_type,aggregate_kind,entity_id,entity_version,\
             workspace_id,actor_id,correlation_id,payload_json,occurred_at) VALUES(?,?,?,?,?,?,?,?,?,?)",
            &[
                json!(new_id()),
                json!(event_type),
                json!(kind),
                json!(entity_id),
                json!(version),
                json!(workspace_id),
                json!(self.actor.id),
                json!(self.correlation),
                json!(payload.to_string()),
                self.stamp(),
            ],
        )
        .await?;
        self.last_seq = sql::count(self.tx, "SELECT last_insert_rowid()", &[]).await?;
        Ok(self.last_seq)
    }

    /// Standard acknowledgement returned by every mutation.
    pub fn ack(&self, id: &str, version: i64) -> Value {
        json!({ "id": id, "version": version, "event_seq": self.last_seq })
    }
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn digest(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

pub fn params<T: DeserializeOwned>(value: Value) -> Result<T> {
    let value = if value.is_null() { json!({}) } else { value };
    serde_json::from_value(value).map_err(|e| AppError::bad(format!("invalid parameters: {e}")))
}

/// Methods that change state. They require an idempotency key.
fn is_mutation(method: &str) -> bool {
    let verb = method.rsplit('.').next().unwrap_or_default();
    !matches!(
        verb,
        "list"
            | "links"
            | "get"
            | "daily"
            | "health"
            | "discover"
            | "preview"
            | "status"
            | "search"
            | "capabilities"
            | "speak"
            | "synthesize"
    )
}

impl App {
    pub async fn open(data_dir: PathBuf) -> Result<App> {
        let db = Db::open(&data_dir.join("alena.db")).await?;
        let owner_ui_hash = digest(&auth::load_or_create_token(
            &data_dir,
            auth::OWNER_UI_TOKEN,
        )?);
        let owner_cli_hash = digest(&auth::load_or_create_token(
            &data_dir,
            auth::OWNER_CLI_TOKEN,
        )?);
        let app = App {
            owner_ui_hash,
            owner_cli_hash,
            factory: Default::default(),
            provider: Default::default(),
            brainstormer: Default::default(),
            brainstorming: Default::default(),
            voice_engine: Default::default(),
            voice_requests: Default::default(),
            partials: Default::default(),
            chat_engine: Default::default(),
            mcp_host: Default::default(),
            phone: Default::default(),
            phone_starting: Default::default(),
            chats: Default::default(),
            sending: Default::default(),
            chat_limits: Default::default(),
            looping: Default::default(),
            adapters: Default::default(),
            db: RwLock::new(db),
            data_dir,
            write: Mutex::new(()),
            events: broadcast::channel(256).0,
            epoch: RwLock::new(new_id()),
        };
        app.ensure_inbox().await?;
        Ok(app)
    }

    pub async fn epoch(&self) -> String {
        self.epoch.read().await.clone()
    }

    pub fn set_factory(&self, f: std::sync::Arc<dyn runtime::AdapterFactory>) {
        let _ = self.factory.set(f);
    }

    pub fn set_brainstormer(&self, b: std::sync::Arc<dyn brainstorm::Brainstormer>) {
        let _ = self.brainstormer.set(b);
    }

    pub fn set_provider(&self, p: std::sync::Arc<dyn provider::AssistantProvider>) {
        let _ = self.provider.set(p);
    }

    pub(crate) fn provider(&self) -> Option<std::sync::Arc<dyn provider::AssistantProvider>> {
        self.provider.get().cloned()
    }

    /// An owner's click only, outside any transaction: it goes to the network.
    async fn check_provider(&self, actor: &Actor) -> Result<Value> {
        let provider = self
            .provider()
            .ok_or_else(|| AppError::new(Code::UnsupportedCapability, "no model provider"))?;
        let settings = self.read_as(actor, "settings.get", json!({})).await?;
        let chosen = settings["values"]["assistant_provider"]["model"]
            .as_str()
            .map(str::to_string);
        let vendor = provider.vendor(chosen.as_deref());
        let (ok, model, detail) = match provider.check(chosen.clone()).await {
            Ok(model) => (true, Some(model), None),
            Err(provider::ProviderError::Failed(e) | provider::ProviderError::Unknown(e)) => {
                (false, chosen, Some(e))
            }
        };
        Ok(json!({
            "provider": vendor, "ok": ok, "model": model, "detail": detail,
            "credential_source": provider.credential_source(),
        }))
    }

    /// Secrets bypass the command path so they never reach the database or logs.
    fn secret(&self, method: &str, params: Value) -> Result<Value> {
        let provider = self
            .provider()
            .ok_or_else(|| AppError::new(Code::UnsupportedCapability, "no model provider"))?;
        let key = match method {
            "secrets.set" => Some(
                params["provider_key"]
                    .as_str()
                    .filter(|k| {
                        (20..=400).contains(&k.len()) && k.chars().all(|c| c.is_ascii_graphic())
                    })
                    .ok_or_else(|| AppError::bad("provider_key"))?,
            ),
            "secrets.delete" => None,
            "secrets.login" => return Ok(json!({ "url": provider.login()? })),
            "secrets.logout" => {
                provider.logout()?;
                return Ok(json!({ "signed_in": false }));
            }
            _ => {
                return Ok(json!({
                    "credential_source": provider.credential_source(),
                    "account": provider.account(),
                }))
            }
        };
        provider.set_key(key)?;
        Ok(json!({ "stored": key.is_some() }))
    }

    pub(crate) fn factory(&self) -> Option<std::sync::Arc<dyn runtime::AdapterFactory>> {
        self.factory.get().cloned()
    }

    pub(crate) async fn begin<'a>(&'a self, actor: &'a Actor) -> Result<Tx<'a>> {
        let write = self.write.lock().await;
        let tx = self.db.read().await.pool.begin().await.map_err(db_err)?;
        Ok(Tx {
            app: self,
            actor,
            tx,
            last_seq: 0,
            _write: write,
        })
    }

    /// Read-only query outside a command (daemon internals).
    pub(crate) async fn query(&self, sql: &str, args: &[Value]) -> Result<Vec<Value>> {
        let mut c = self.db.read().await.pool.acquire().await.map_err(db_err)?;
        sql::all(&mut c, sql, args).await
    }

    pub(crate) async fn read_as(
        &self,
        actor: &Actor,
        method: &str,
        params: Value,
    ) -> Result<Value> {
        self.read(actor, method, params).await
    }

    pub async fn execute(&self, actor: &Actor, method: &str, mut params: Value) -> Result<Value> {
        if method == "tools.list" {
            return Ok(json!({ "items": tools::list_for(actor) }));
        }
        if method == "tools.call" {
            return self.call_tool(actor, params).await;
        }
        policy::authorize(actor, method)?;
        if actor.kind.is_ai() && tools::by_method(method).is_some() {
            tools::validate(method, &params)?;
        }
        match method {
            "backup.export_encrypted" | "backup.import_encrypted" | "sync.push" | "sync.pull" => {
                return self.portable(method, params).await
            }
            "update.check" => return self.check_update().await,
            "data.export" => return self.export_data(&params).await,
            "data.delete" => return self.delete_data(actor, params).await,
            "system.diagnostics" => return self.diagnostics().await,
            _ => {}
        }
        if method == "git.status" {
            return self.git_status(params).await;
        }
        if method.starts_with("secrets.") {
            return self.secret(method, params);
        }
        if method.starts_with("backup.") {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            return self.backup_method(actor, method, params).await;
        }
        if method == "agents.open_origin" {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            return self.open_origin(params).await;
        }
        if method == "runtimes.open_project" {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            policy::authorize(actor, method)?;
            return self.open_project(actor, params).await;
        }
        if method == "assistant.check" {
            policy::authorize(actor, method)?;
            return self.check_provider(actor).await;
        }
        if method == "brainstorm.send" {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            policy::authorize(actor, method)?;
            return self.brainstorm(actor, params).await;
        }
        if method.starts_with("chat.") {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            return self.chat(actor, method, params).await;
        }
        // Runs another program, so it stays outside the database transaction.
        if method.starts_with("mcp.") {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            policy::authorize(actor, method)?;
            return self.mcp(actor, method, params).await;
        }
        if method.starts_with("phone.") {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            policy::authorize(actor, method)?;
            return self.phone_admin(actor, method, params).await;
        }
        if method == "agents.screen" {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            policy::authorize(actor, method)?;
            return self.screen(params).await;
        }
        // Downloads and synthesis take seconds, so they never hold the write lock.
        if matches!(
            method,
            "voice.capabilities"
                | "voice.speak"
                | "voice.synthesize"
                | "voice.cancel"
                | "voice.warm"
        ) || method.starts_with("voice.models.")
        {
            if let Some(o) = params.as_object_mut() {
                o.remove("idempotency_key");
            }
            return self.voice(actor, method, params).await;
        }
        if method == "system.health" {
            return self.health(actor).await;
        }
        let shaped = actor.kind.is_ai();
        let out = if is_mutation(method) {
            let key = params
                .as_object_mut()
                .and_then(|o| o.remove("idempotency_key"))
                .and_then(|v| v.as_str().map(str::to_string))
                .filter(|k| (8..=128).contains(&k.len()))
                .ok_or_else(|| AppError::bad("idempotency_key (8..128 chars) is required"))?;
            self.mutate(actor, method, &key, params).await
        } else {
            self.read(actor, method, params).await
        }?;
        Ok(if shaped {
            tools::shape(method, out)
        } else {
            out
        })
    }

    /// Daemon heartbeat: expiry, connection supervision and queued sends.
    pub async fn tick(self: &std::sync::Arc<Self>) -> Result<()> {
        let actor = Actor::owner(ActorKind::OwnerUi);
        let due = self
            .query("SELECT COUNT(*) AS n FROM approval_requests a LEFT JOIN approval_decisions d ON d.approval_id=a.id LEFT JOIN jobs j ON j.decision_id=d.id \
                    WHERE a.expires_at<=? AND (a.status='pending' OR j.state='queued')", &[json!(fmt_instant(Utc::now()))])
            .await?;
        if due.first().is_some_and(|r| r.i("n") > 0) {
            let mut tx = self.begin(&actor).await?;
            approvals::expire(&mut tx.ctx()).await?;
            tx.commit().await?;
        }
        if let Some(engine) = self.voice_engine.get() {
            engine.tick().await;
        }
        self.supervise_runtimes().await?;
        self.drain_chats().await?;
        // In the background: a runtime that is slow to answer holds up only the sends.
        if let Ok(turn) = self.sending.clone().try_lock_owned() {
            let app = self.clone();
            tokio::spawn(async move {
                if let Err(e) = app.run_jobs().await {
                    tracing::warn!(error = %e, "could not send queued work");
                }
                drop(turn);
            });
        }
        self.run_automation().await
    }

    async fn read(&self, actor: &Actor, method: &str, params: Value) -> Result<Value> {
        let db = self.db.read().await;
        let mut tx = db.pool.begin().await.map_err(db_err)?;
        let mut ctx = Ctx {
            actor,
            now: Utc::now(),
            tx: &mut tx,
            correlation: new_id(),
            last_seq: 0,
        };
        let mut out = self.dispatch(&mut ctx, method, params).await?;
        if method == "snapshot.get" {
            out["epoch"] = json!(self.epoch().await);
        }
        Ok(out)
    }

    async fn mutate(&self, actor: &Actor, method: &str, key: &str, params: Value) -> Result<Value> {
        let _guard = self.write.lock().await;
        let db = self.db.read().await;
        // serde_json maps are ordered, so this digest is canonical.
        let digest = digest(&params.to_string());
        let mut tx = db.pool.begin().await.map_err(db_err)?;
        let prior = opt(
            &mut tx,
            "SELECT request_digest,result_json FROM idempotency_keys WHERE actor_id=? AND method=? AND key=?",
            &[json!(actor.id), json!(method), json!(key)],
        )
        .await?;
        if let Some(prior) = prior {
            return if prior.s("request_digest") == digest {
                Ok(prior["result"].clone())
            } else {
                Err(AppError::new(
                    Code::IdempotencyConflict,
                    "idempotency_key was used with a different request",
                ))
            };
        }
        let now = Utc::now();
        let mut ctx = Ctx {
            actor,
            now,
            tx: &mut tx,
            correlation: new_id(),
            last_seq: 0,
        };
        let out = self.dispatch(&mut ctx, method, params).await?;
        let seq = ctx.last_seq;
        // One-time secrets are never cached.
        let mut cached = out.clone();
        if let Some(o) = cached.as_object_mut() {
            o.remove("secret");
        }
        exec(
            &mut tx,
            "INSERT INTO idempotency_keys VALUES(?,?,?,?,?,?,?)",
            &[
                json!(actor.id),
                json!(method),
                json!(key),
                json!(digest),
                json!(cached.to_string()),
                json!(fmt_instant(now)),
                json!(fmt_instant(now + Duration::days(7))),
            ],
        )
        .await?;
        tx.commit().await.map_err(db_err)?;
        if seq > 0 {
            let _ = self.events.send(seq);
        }
        Ok(out)
    }

    async fn dispatch(&self, ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
        match method.split('.').next().unwrap_or_default() {
            "runtimes" | "agents" => runtime::handle(self, ctx, method, p).await,
            "workspaces" if method.contains("runtime") || method == "workspaces.links" => {
                runtime::handle(self, ctx, method, p).await
            }
            "workspaces" => workspaces::handle(ctx, method, p).await,
            "runs" | "reviews" => runs::handle(self, ctx, method, p).await,
            "approvals" | "security" => approvals::handle(ctx, method, p).await,
            "automation" => automation::handle(ctx, method, p).await,
            "attachments" => attachments::handle(ctx, &self.data_dir, method, p).await,
            "notes" | "templates" | "library" | "focus" | "schedule" | "analytics" => {
                productivity::handle(ctx, method, p).await
            }
            "assistant" | "conversations" | "memory" => {
                assistant::handle(self, ctx, method, p).await
            }
            "reports" => reports::handle(ctx, method, p).await,
            "tools_data" => toolbox::handle(ctx, method, p).await,
            "tasks" | "subtasks" | "snapshot" | "events" => tasks::handle(ctx, method, p).await,
            "voice" => voice::handle(ctx, method, p).await,
            "settings" | "widgets" => system::handle(ctx, method, p).await,
            "grants" => auth::handle(ctx, &self.data_dir, method, p).await,
            _ => Err(AppError::new(
                Code::UnsupportedCapability,
                format!("unknown method {method}"),
            )),
        }
    }

    async fn health(&self, actor: &Actor) -> Result<Value> {
        let db = self.db.read().await;
        let ok = sqlx::query("SELECT 1").execute(&db.pool).await.is_ok();
        let mut out = json!({
            "daemon": "ok", "version": env!("CARGO_PKG_VERSION"),
            "database": if ok { "ok" } else { "unavailable" },
        });
        if actor.kind.is_owner() {
            out["data_dir"] = json!(self.data_dir);
            out["pid"] = json!(std::process::id());
        }
        Ok(out)
    }

    async fn ensure_inbox(&self) -> Result<()> {
        let db = self.db.read().await;
        let now = json!(fmt_instant(Utc::now()));
        let mut c = db.pool.acquire().await.map_err(db_err)?;
        exec(
            &mut c,
            "INSERT OR IGNORE INTO workspaces(id,name,mode,timezone,created_at,updated_at) \
             SELECT ?,'Inbox','inbox','Asia/Jakarta',?,? WHERE NOT EXISTS \
             (SELECT 1 FROM workspaces WHERE mode='inbox' AND archived_at IS NULL)",
            &[json!(new_id()), now.clone(), now],
        )
        .await?;
        Ok(())
    }
}

impl App {
    /// Startup recovery: a send that was in flight may have happened (docs/03 §3.9).
    pub async fn recover(&self) -> Result<()> {
        let db = self.db.read().await;
        let mut c = db.pool.acquire().await.map_err(db_err)?;
        exec(
            &mut c,
            "UPDATE jobs SET state='unknown' WHERE state='claimed'",
            &[],
        )
        .await?;
        exec(
            &mut c,
            "UPDATE messages SET status='failed' WHERE status='queued' AND id IN (SELECT message_id FROM jobs WHERE state='unknown')",
            &[],
        )
        .await?;
        drop(c);
        drop(db);
        self.recover_chats().await
    }
}
