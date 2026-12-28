//! Claude chats the owner drives from Alena. The engine is Claude Code in its auto mode; what it
//! asks permission for waits for one click here (docs/superpowers/specs/
//! 2026-12-27-claude-chat-design.md).

use crate::sql::{all, exec, opt, Get};
use crate::{fmt_instant, new_id, params, Actor, ActorKind, App};
use alena_domain::{AppError, Code, Result};
use async_trait::async_trait;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const MAX_MESSAGE: usize = 32_000;
const MAX_DIFF: usize = 200_000;
const MAX_FILES: usize = 10;
const MAX_FILE: u64 = 20 * 1024 * 1024;

/// Copies of what the owner attached. Outside the data folder, which Claude must not be given.
/// shortcut: macOS clears the temp folder after some days; move it if old attachments are missed.
pub(crate) fn files_dir(chat: &str) -> PathBuf {
    std::env::temp_dir().join("alena-chat").join(chat)
}

/// Every file is checked before any is copied, so a refused message leaves nothing behind.
fn attach(chat: &str, files: &[String]) -> Result<Vec<PathBuf>> {
    let dir = files_dir(chat);
    if files.len() > MAX_FILES {
        return Err(AppError::bad("attach up to 10 files at a time"));
    }
    for file in files {
        let path = Path::new(file);
        let meta = std::fs::metadata(path)
            .map_err(|_| AppError::bad(format!("cannot read the file: {file}")))?;
        if !path.is_absolute() || !meta.is_file() || meta.len() > MAX_FILE {
            return Err(AppError::bad(format!(
                "attach files of up to 20 MB, not folders: {file}"
            )));
        }
    }
    let mut copied = Vec::new();
    for file in files {
        // One folder per file keeps the name, and two files of the same name apart.
        let own = dir.join(new_id());
        std::fs::create_dir_all(&own).map_err(alena_storage::io_err)?;
        let to = own.join(Path::new(file).file_name().unwrap_or_default());
        std::fs::copy(file, &to).map_err(alena_storage::io_err)?;
        copied.push(to);
    }
    Ok(copied)
}
/// An unanswered permission request is refused after this.
const ASK_LIMIT: Duration = Duration::from_secs(600);
/// A quiet process is stopped after this; the next message resumes the conversation.
const IDLE_LIMIT: Duration = Duration::from_secs(900);
/// A process that ignores Stop this long is ended.
const STOP_LIMIT: Duration = Duration::from_secs(10);

pub struct ChatStart {
    pub folder: PathBuf,
    /// Claude's own id of an earlier conversation.
    pub resume: Option<String>,
    pub mcp_config: Option<String>,
    /// Where attached files are put; readable without asking.
    pub files: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatInput {
    User(String),
    Answer {
        request_id: String,
        allow: bool,
        input: Value,
    },
    Interrupt,
}

#[derive(Debug, Clone)]
pub enum ChatEvent {
    Session(String),
    /// A piece of the reply being written.
    Delta(String),
    /// A finished block of reply text.
    Text(String),
    Tool(String),
    Ask {
        request_id: String,
        tool: String,
        input: Value,
    },
    AskCancelled(String),
    Done {
        error: Option<String>,
    },
}

/// Dropping `input` stops the process. `events` closing means it is gone.
pub struct ChatProcess {
    pub input: mpsc::UnboundedSender<ChatInput>,
    pub events: mpsc::UnboundedReceiver<ChatEvent>,
}

#[async_trait]
pub trait ChatEngine: Send + Sync {
    async fn start(&self, spec: ChatStart) -> Result<ChatProcess>;
}

struct Ask {
    id: String,
    tool: String,
    input: Value,
    since: Instant,
}

pub(crate) struct Live {
    process: ChatProcess,
    workspace: String,
    partial: String,
    running: bool,
    /// When Stop was pressed.
    stopping: Option<Instant>,
    /// The folder the process was started in.
    folder: String,
    /// A task run was just started and Claude has not answered yet.
    unheard_run: bool,
    /// Entries a failed database write has still to keep.
    unsaved: Vec<(&'static str, String)>,
    asks: Vec<Ask>,
    used: Instant,
    grant: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceRef {
    workspace_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatRef {
    chat_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outgoing {
    chat_id: String,
    message: String,
    /// Absolute paths the owner attached.
    #[serde(default)]
    files: Vec<String>,
    /// Makes this message the start of a tracked run for that task.
    task_id: Option<String>,
    expected_version: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    chat_id: String,
    request_id: String,
    allow: bool,
    /// Replies to Claude's own questions, by question text.
    answers: Option<Value>,
}

fn owner() -> Actor {
    Actor::owner(ActorKind::OwnerUi)
}

impl App {
    pub fn set_chat_engine(&self, engine: std::sync::Arc<dyn ChatEngine>) {
        let _ = self.chat_engine.set(engine);
    }

    /// Owner window only (policy), outside the command path: it drives a process.
    pub(crate) async fn chat(&self, actor: &Actor, method: &str, p: Value) -> Result<Value> {
        match method {
            "chat.list" => self.chat_list(actor, params(p)?).await,
            "chat.trust" => self.chat_trust(actor, params(p)?).await,
            "chat.start" => self.chat_start(actor, params(p)?).await,
            "chat.get" => self.chat_get(params(p)?).await,
            "chat.send" => self.chat_send(actor, params(p)?).await,
            "chat.answer" => self.chat_answer(params(p)?).await,
            "chat.stop" => self.chat_stop(params(p)?).await,
            "chat.delete" => self.chat_delete(params(p)?).await,
            "chat.changes" => self.chat_changes(actor, params(p)?).await,
            _ => Err(AppError::new(
                Code::UnsupportedCapability,
                format!("unknown method {method}"),
            )),
        }
    }

    async fn chat_folder(&self, actor: &Actor, workspace: &str) -> Result<(String, String)> {
        let w = self
            .read_as(
                actor,
                "workspaces.get",
                json!({ "workspace_id": workspace }),
            )
            .await?;
        let folder = w
            .so("local_path")
            .filter(|f| Path::new(f).is_dir())
            .ok_or_else(|| AppError::bad("this workspace has no folder on this Mac"))?;
        Ok((folder.to_string(), w.s("name").to_string()))
    }

    async fn trusted(&self, workspace: &str, folder: &str) -> Result<bool> {
        Ok(!self
            .query(
                "SELECT 1 AS n FROM chat_trust WHERE workspace_id=? AND folder=?",
                &[json!(workspace), json!(folder)],
            )
            .await?
            .is_empty())
    }

    async fn must_trust(&self, workspace: &str, folder: &str) -> Result<()> {
        if self.trusted(workspace, folder).await? {
            return Ok(());
        }
        Err(AppError::new(
            Code::RequiresUserAction,
            "Trust this project's folder first",
        ))
    }

    async fn chat_list(&self, actor: &Actor, p: WorkspaceRef) -> Result<Value> {
        self.drain_chats().await?;
        let (folder, _) = self.chat_folder(actor, &p.workspace_id).await?;
        let trusted = self.trusted(&p.workspace_id, &folder).await?;
        let mut items = self
            .query(
                "SELECT id,title,updated_at FROM chat_sessions WHERE workspace_id=? ORDER BY updated_at DESC",
                &[json!(p.workspace_id)],
            )
            .await?;
        let chats = self.chats.lock().await;
        for item in &mut items {
            let live = chats.get(item.s("id"));
            item["running"] = json!(live.is_some_and(|l| l.running));
            item["waiting"] = json!(live.is_some_and(|l| !l.asks.is_empty()));
        }
        Ok(json!({ "items": items, "trusted": trusted, "folder": folder }))
    }

    async fn chat_trust(&self, actor: &Actor, p: WorkspaceRef) -> Result<Value> {
        let (folder, _) = self.chat_folder(actor, &p.workspace_id).await?;
        let owner = owner();
        let mut tx = self.begin(&owner).await?;
        let mut ctx = tx.ctx();
        let now = ctx.stamp();
        exec(
            ctx.tx,
            "INSERT OR REPLACE INTO chat_trust(workspace_id,folder,trusted_at) VALUES(?,?,?)",
            &[json!(p.workspace_id), json!(folder), now],
        )
        .await?;
        ctx.emit(
            "chat.folder_trusted",
            "workspace",
            &p.workspace_id,
            1,
            Some(&p.workspace_id),
            json!({ "folder": folder }),
        )
        .await?;
        tx.commit().await?;
        Ok(json!({ "trusted": true }))
    }

    async fn chat_start(&self, actor: &Actor, p: WorkspaceRef) -> Result<Value> {
        self.chat_folder(actor, &p.workspace_id).await?;
        let id = new_id();
        let now = json!(fmt_instant(Utc::now()));
        let owner = owner();
        let mut tx = self.begin(&owner).await?;
        let ctx = tx.ctx();
        exec(
            ctx.tx,
            "INSERT INTO chat_sessions(id,workspace_id,title,created_at,updated_at) VALUES(?,?,'',?,?)",
            &[json!(id), json!(p.workspace_id), now.clone(), now],
        )
        .await?;
        tx.commit().await?;
        Ok(json!({ "id": id }))
    }

    async fn chat_row(&self, chat: &str) -> Result<Value> {
        self.query("SELECT * FROM chat_sessions WHERE id=?", &[json!(chat)])
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| AppError::not_found("chat"))
    }

    async fn chat_get(&self, p: ChatRef) -> Result<Value> {
        self.drain_chats().await?;
        let row = self.chat_row(&p.chat_id).await?;
        let db = self.db.read().await;
        let mut c = db.pool.acquire().await.map_err(alena_storage::db_err)?;
        // shortcut: the newest 500 entries; page older ones when a chat outgrows that.
        let mut items = all(
            &mut c,
            "SELECT id,kind,body,created_at FROM chat_items WHERE chat_id=? ORDER BY id DESC LIMIT 500",
            &[json!(p.chat_id)],
        )
        .await?;
        items.reverse();
        // Released first: whoever holds `chats` may be waiting for the database.
        drop(c);
        drop(db);
        let data = self.data_dir.to_string_lossy().into_owned();
        let chats = self.chats.lock().await;
        let live = chats.get(&p.chat_id);
        let asks: Vec<Value> = live
            .map(|l| &l.asks[..])
            .unwrap_or_default()
            .iter()
            .map(|a| {
                let shown = a.input.to_string();
                let sensitive = [data.as_str(), "owner_ui.token", "owner_cli.token", "Application Support/Alena"]
                    .iter()
                    .any(|needle| shown.contains(needle));
                json!({ "request_id": a.id, "tool": a.tool, "input": a.input, "touches_alena": sensitive })
            })
            .collect();
        Ok(json!({
            "id": p.chat_id, "workspace_id": row["workspace_id"], "title": row["title"],
            "items": items, "asks": asks,
            "running": live.is_some_and(|l| l.running),
            "partial": live.map(|l| l.partial.clone()).unwrap_or_default(),
        }))
    }

    async fn chat_send(&self, actor: &Actor, p: Outgoing) -> Result<Value> {
        let empty = p.message.trim().is_empty() && p.files.is_empty();
        if empty || p.message.chars().count() > MAX_MESSAGE {
            return Err(AppError::bad("write a message of up to 32000 characters"));
        }
        self.drain_chats().await?;
        let row = self.chat_row(&p.chat_id).await?;
        let workspace = row.s("workspace_id").to_string();
        let (folder, name) = self.chat_folder(actor, &workspace).await?;
        self.must_trust(&workspace, &folder).await?;
        let engine = self.chat_engine.get().ok_or_else(|| {
            AppError::new(Code::UnsupportedCapability, "Claude chat is not available")
        })?;
        let mut chats = self.chats.lock().await;
        // A moved project: the old process still works in the old folder.
        if chats.get(&p.chat_id).is_some_and(|l| l.folder != folder) {
            if let Some(old) = chats.remove(&p.chat_id) {
                self.revoke_chat_grant(&old.grant).await;
            }
        }
        if chats.get(&p.chat_id).is_some_and(|l| l.running) {
            return Err(AppError::new(
                Code::RateLimit,
                "Claude is still working on your last message",
            ));
        }
        if !chats.contains_key(&p.chat_id) {
            let (grant, mcp_config) = self.chat_grant(actor, &workspace, &name).await?;
            let files = files_dir(&p.chat_id);
            std::fs::create_dir_all(&files).map_err(alena_storage::io_err)?;
            let started = engine
                .start(ChatStart {
                    files,
                    folder: PathBuf::from(&folder),
                    resume: row.so("claude_session_id").map(str::to_string),
                    mcp_config: Some(mcp_config),
                })
                .await;
            let process = match started {
                Ok(process) => process,
                Err(e) => {
                    self.revoke_chat_grant(&grant).await;
                    return Err(e);
                }
            };
            chats.insert(
                p.chat_id.clone(),
                Live {
                    process,
                    workspace: workspace.clone(),
                    partial: String::new(),
                    running: false,
                    stopping: None,
                    folder: folder.clone(),
                    unheard_run: false,
                    unsaved: Vec::new(),
                    asks: Vec::new(),
                    used: Instant::now(),
                    grant,
                },
            );
        }
        let copied = attach(&p.chat_id, &p.files)?;
        let mut text = p.message.clone();
        let mut kept = p.message.clone();
        if !copied.is_empty() {
            text.push_str("\n\nAttached files (read them):");
            for file in &copied {
                text.push_str(&format!("\n- {}", file.display()));
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                kept.push_str(&format!("\n📎 {name}"));
            }
        }
        let title: String = kept.trim().chars().take(60).collect();
        if let Some(task) = &p.task_id {
            let owner = owner();
            let mut tx = self.begin(&owner).await?;
            let version = p.expected_version.unwrap_or_default();
            let added = crate::runs::assign_chat(
                self,
                &mut tx.ctx(),
                &p.chat_id,
                &workspace,
                task,
                version,
            )
            .await?;
            tx.commit().await?;
            text.push_str(&added);
        }
        self.chat_write(
            &p.chat_id,
            &workspace,
            &[("user", kept.trim().to_string())],
            Some(&title),
        )
        .await?;
        if let Some(live) = chats.get_mut(&p.chat_id) {
            (live.running, live.stopping, live.used) = (true, None, Instant::now());
            live.unheard_run = p.task_id.is_some();
            live.partial.clear();
            // A closed channel is noticed by the next drain, which records the failure.
            let _ = live.process.input.send(ChatInput::User(text));
        }
        Ok(json!({ "sent": true }))
    }

    /// The same scoped Alena access an agent opened by Alena gets; revoked with the process.
    async fn chat_grant(
        &self,
        actor: &Actor,
        workspace: &str,
        name: &str,
    ) -> Result<(String, String)> {
        let settings = self.read_as(actor, "settings.get", json!({})).await?;
        let days = settings["values"]["agent_grant_days"]
            .as_i64()
            .unwrap_or(30);
        let label: String = format!("chat · {name}").chars().take(60).collect();
        let grant = Box::pin(self.execute(
            actor,
            "grants.create",
            json!({
                "kind": "external_pm", "label": label, "workspace_ids": [workspace],
                "ttl_hours": 24 * days, "idempotency_key": format!("chat-grant-{}", new_id()),
            }),
        ))
        .await?;
        Ok((grant.s("id").to_string(), grant.s("mcp_config").to_string()))
    }

    async fn revoke_chat_grant(&self, grant: &str) {
        let done = Box::pin(self.execute(
            &owner(),
            "grants.revoke",
            json!({ "grant_id": grant, "idempotency_key": format!("chat-revoke-{}", new_id()) }),
        ))
        .await;
        if let Err(e) = done {
            tracing::warn!(error = %e, "could not revoke a chat's access");
        }
    }

    async fn chat_answer(&self, p: Answer) -> Result<Value> {
        self.drain_chats().await?;
        let mut chats = self.chats.lock().await;
        let gone = || AppError::new(Code::TargetStale, "that request is no longer waiting");
        let live = chats.get_mut(&p.chat_id).ok_or_else(gone)?;
        let at = live
            .asks
            .iter()
            .position(|a| a.id == p.request_id)
            .ok_or_else(gone)?;
        let ask = live.asks.remove(at);
        live.used = Instant::now();
        let mut input = ask.input;
        if let (true, Some(answers), Some(o)) = (p.allow, p.answers, input.as_object_mut()) {
            if ask.tool == "AskUserQuestion" {
                o.insert("answers".into(), answers);
            }
        }
        let _ = live.process.input.send(ChatInput::Answer {
            request_id: ask.id,
            allow: p.allow,
            input,
        });
        let workspace = live.workspace.clone();
        let verdict = if p.allow { "allowed" } else { "denied" };
        self.chat_write(
            &p.chat_id,
            &workspace,
            &[("note", format!("{verdict}:{}", ask.tool))],
            None,
        )
        .await?;
        Ok(json!({ "answered": true }))
    }

    async fn chat_stop(&self, p: ChatRef) -> Result<Value> {
        let mut chats = self.chats.lock().await;
        if let Some(live) = chats.get_mut(&p.chat_id).filter(|l| l.running) {
            live.stopping.get_or_insert_with(Instant::now);
            live.asks.clear();
            let _ = live.process.input.send(ChatInput::Interrupt);
        }
        Ok(json!({ "stopping": true }))
    }

    async fn chat_delete(&self, p: ChatRef) -> Result<Value> {
        let row = self.chat_row(&p.chat_id).await?;
        let live = self.chats.lock().await.remove(&p.chat_id);
        if let Some(live) = live {
            self.revoke_chat_grant(&live.grant).await;
        }
        // Nothing to remove for a chat without attachments.
        let _ = std::fs::remove_dir_all(files_dir(&p.chat_id));
        self.cancel_chat_runs(&p.chat_id, "the chat was deleted")
            .await?;
        let owner = owner();
        let mut tx = self.begin(&owner).await?;
        let mut ctx = tx.ctx();
        exec(
            ctx.tx,
            "DELETE FROM chat_sessions WHERE id=?",
            &[json!(p.chat_id)],
        )
        .await?;
        ctx.emit(
            "chat.deleted",
            "chat",
            &p.chat_id,
            1,
            Some(row.s("workspace_id")),
            json!({}),
        )
        .await?;
        tx.commit().await?;
        Ok(json!({ "deleted": true }))
    }

    async fn chat_write(
        &self,
        chat: &str,
        workspace: &str,
        items: &[(&str, String)],
        title: Option<&str>,
    ) -> Result<()> {
        let owner = owner();
        let mut tx = self.begin(&owner).await?;
        let mut ctx = tx.ctx();
        let now = ctx.stamp();
        // A chat deleted meanwhile takes nothing more.
        if opt(
            ctx.tx,
            "SELECT 1 AS n FROM chat_sessions WHERE id=?",
            &[json!(chat)],
        )
        .await?
        .is_none()
        {
            return Ok(());
        }
        for (kind, body) in items {
            exec(
                ctx.tx,
                "INSERT INTO chat_items(chat_id,kind,body,created_at) VALUES(?,?,?,?)",
                &[json!(chat), json!(kind), json!(body), now.clone()],
            )
            .await?;
        }
        exec(
            ctx.tx,
            "UPDATE chat_sessions SET updated_at=?, title=CASE WHEN title='' THEN ? ELSE title END WHERE id=?",
            &[now, json!(title.unwrap_or_default()), json!(chat)],
        )
        .await?;
        // No message text in the event log: the chat can be deleted, events cannot.
        ctx.emit("chat.updated", "chat", chat, 1, Some(workspace), json!({}))
            .await?;
        tx.commit().await
    }

    /// A run that can no longer report goes back to the owner.
    async fn cancel_chat_runs(&self, chat: &str, reason: &str) -> Result<()> {
        let runs = self
            .query(
                "SELECT id,version FROM task_runs WHERE agent_session_id=? AND state IN ('assigned','running','blocked')",
                &[json!(chat)],
            )
            .await?;
        for run in runs {
            Box::pin(self.execute(
                &owner(),
                "runs.cancel_local",
                json!({
                    "run_id": run["id"], "expected_version": run["version"], "reason": reason,
                    "idempotency_key": format!("chat-run-{}", new_id()),
                }),
            ))
            .await?;
        }
        Ok(())
    }

    async fn keep_session(&self, chat: &str, session: Option<&str>) -> Result<()> {
        let _guard = self.write.lock().await;
        let db = self.db.read().await;
        let mut c = db.pool.acquire().await.map_err(alena_storage::db_err)?;
        exec(
            &mut c,
            "UPDATE chat_sessions SET claude_session_id=? WHERE id=?",
            &[json!(session), json!(chat)],
        )
        .await?;
        Ok(())
    }

    /// Takes what the processes have said, expires unanswered requests and stops idle ones.
    pub(crate) async fn drain_chats(&self) -> Result<()> {
        let mut chats = self.chats.lock().await;
        let (ask_limit, idle_limit, stop_limit) = self
            .chat_limits
            .get()
            .copied()
            .unwrap_or((ASK_LIMIT, IDLE_LIMIT, STOP_LIMIT));
        let mut finished = Vec::new();
        for (id, live) in chats.iter_mut() {
            let mut items = std::mem::take(&mut live.unsaved);
            let mut session = None;
            let mut lost = false;
            let mut unanswered_run = false;
            let gone = loop {
                let event = match live.process.events.try_recv() {
                    Ok(event) => event,
                    Err(e) => break e == mpsc::error::TryRecvError::Disconnected,
                };
                live.used = Instant::now();
                if matches!(
                    event,
                    ChatEvent::Delta(_)
                        | ChatEvent::Text(_)
                        | ChatEvent::Tool(_)
                        | ChatEvent::Ask { .. }
                ) {
                    live.unheard_run = false;
                }
                match event {
                    ChatEvent::Session(s) => session = Some(s),
                    ChatEvent::Delta(text) => live.partial.push_str(&text),
                    ChatEvent::Text(text) => {
                        live.partial.clear();
                        items.push(("assistant", text));
                    }
                    ChatEvent::Tool(line) => items.push(("tool", line)),
                    ChatEvent::Ask {
                        request_id,
                        tool,
                        input,
                    } => {
                        live.asks.push(Ask {
                            id: request_id,
                            tool,
                            input,
                            since: Instant::now(),
                        });
                        // An event, so the app refreshes and can notify.
                        items.push(("note", "waiting".into()));
                    }
                    ChatEvent::AskCancelled(request) => live.asks.retain(|a| a.id != request),
                    ChatEvent::Done { error } => {
                        // What was streamed before a stop or failure stays readable.
                        let partial = std::mem::take(&mut live.partial);
                        if !partial.is_empty() {
                            items.push(("assistant", partial));
                        }
                        live.asks.clear();
                        live.running = false;
                        match error {
                            _ if live.stopping.is_some() => items.push(("note", "stopped".into())),
                            Some(why) => {
                                unanswered_run |= live.unheard_run;
                                // Claude no longer has the conversation: the next message
                                // starts a new one instead of failing forever.
                                if why.contains("No conversation found") {
                                    lost = true;
                                    items.push(("note", "lost".into()));
                                } else {
                                    items.push(("note", format!("failed:{why}")));
                                }
                            }
                            None => {}
                        }
                        live.stopping = None;
                        live.unheard_run = false;
                    }
                }
            };
            let mut late = Vec::new();
            live.asks.retain(|a| {
                let expired = a.since.elapsed() >= ask_limit;
                if expired {
                    late.push((a.id.clone(), a.tool.clone(), a.input.clone()));
                }
                !expired
            });
            for (request_id, tool, input) in late {
                let _ = live.process.input.send(ChatInput::Answer {
                    request_id,
                    allow: false,
                    input,
                });
                items.push(("note", format!("expired:{tool}")));
            }
            if gone && live.running {
                live.running = false;
                unanswered_run |= live.unheard_run;
                items.push(("note", "failed:Claude stopped unexpectedly".into()));
            }
            let ignored_stop =
                live.running && live.stopping.is_some_and(|at| at.elapsed() >= stop_limit);
            if ignored_stop {
                live.running = false;
                items.push(("note", "stopped".into()));
            }
            if lost {
                if let Err(e) = self.keep_session(id, None).await {
                    tracing::warn!(error = %e, "could not forget a lost conversation");
                }
            } else if let Some(session) = session {
                if let Err(e) = self.keep_session(id, Some(&session)).await {
                    tracing::warn!(error = %e, "could not keep a conversation id");
                }
            }
            if unanswered_run {
                if let Err(e) = self
                    .cancel_chat_runs(id, "Claude did not receive the task")
                    .await
                {
                    tracing::warn!(error = %e, "could not give a task back");
                }
            }
            if !items.is_empty() {
                // One chat's failed write must not cost it, or the others, their replies.
                if let Err(e) = self.chat_write(id, &live.workspace, &items, None).await {
                    tracing::warn!(error = %e, "could not keep chat entries yet");
                    live.unsaved = items;
                }
            }
            if gone || lost || ignored_stop || (!live.running && live.used.elapsed() >= idle_limit)
            {
                finished.push(id.clone());
            }
        }
        for id in finished {
            if let Some(live) = chats.remove(&id) {
                self.revoke_chat_grant(&live.grant).await;
            }
        }
        Ok(())
    }

    /// Shorter waits, for tests.
    pub fn set_chat_limits(&self, ask: Duration, idle: Duration, stop: Duration) {
        let _ = self.chat_limits.set((ask, idle, stop));
    }

    /// Uncommitted changes in the project folder.
    async fn chat_changes(&self, actor: &Actor, p: WorkspaceRef) -> Result<Value> {
        let (folder, _) = self.chat_folder(actor, &p.workspace_id).await?;
        self.must_trust(&p.workspace_id, &folder).await?;
        let git = crate::productivity::Git::open(&folder).await?;
        // A submodule that moved is listed; what is inside it is not read.
        let status = git
            .output(&["status", "--porcelain", "--ignore-submodules=dirty"])
            .await?;
        if !status.status.success() {
            return Ok(json!({ "repository": false, "files": "", "diff": "", "truncated": false }));
        }
        let plain = ["diff", "--no-ext-diff", "--no-textconv"];
        let head = ["--ignore-submodules=dirty", "--submodule=short", "HEAD"];
        // Fails in a repository without commits, which has nothing to compare with.
        let tracked = git.output(&[&plain[..], &head].concat()).await?;
        let mut diff = String::from_utf8_lossy(&tracked.stdout).into_owned();
        // New files are not in `diff HEAD`, and they are what Claude most often makes.
        let new = git
            .output(&["ls-files", "--others", "--exclude-standard", "-z"])
            .await?;
        let new = String::from_utf8_lossy(&new.stdout).into_owned();
        // shortcut: the first 50 new files; the file list above names them all.
        for file in new.split('\0').filter(|f| !f.is_empty()).take(50) {
            if diff.len() > MAX_DIFF {
                break;
            }
            let one = git
                .output(&[&plain[..], &["--no-index", "--", "/dev/null", file]].concat())
                .await?;
            diff.push_str(&String::from_utf8_lossy(&one.stdout));
        }
        let shown: String = diff.chars().take(MAX_DIFF).collect();
        Ok(json!({
            "repository": true,
            "files": String::from_utf8_lossy(&status.stdout),
            "truncated": shown.len() < diff.len(),
            "diff": shown,
        }))
    }

    /// After a restart no process survives: say so in the chats and drop their access.
    pub(crate) async fn recover_chats(&self) -> Result<()> {
        let now = json!(fmt_instant(Utc::now()));
        let db = self.db.read().await;
        let mut c = db.pool.acquire().await.map_err(alena_storage::db_err)?;
        exec(
            &mut c,
            "INSERT INTO chat_items(chat_id,kind,body,created_at) \
             SELECT chat_id,'note','interrupted',? FROM chat_items i WHERE (kind IN ('user','tool') \
             OR body='waiting' OR body LIKE 'allowed:%' OR body LIKE 'denied:%') \
             AND id=(SELECT MAX(id) FROM chat_items WHERE chat_id=i.chat_id)",
            std::slice::from_ref(&now),
        )
        .await?;
        exec(
            &mut c,
            "UPDATE client_grants SET revoked_at=? WHERE revoked_at IS NULL AND label LIKE 'chat · %'",
            &[now],
        )
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn keeping_a_conversation_id_waits_for_other_writes() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path().into()).await.unwrap();
        let owner = owner();
        let other = app.begin(&owner).await.unwrap();
        let early = app.keep_session("chat", None);
        assert!(tokio::time::timeout(Duration::from_millis(200), early)
            .await
            .is_err());
        drop(other);
        app.keep_session("chat", None).await.unwrap();
    }
}
