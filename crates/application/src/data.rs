//! Owner data export, erasure and content-free diagnostics (docs/09).

use crate::sql::{all, count};
use crate::sql::{exec, opt};
use crate::{new_id, Actor, App};
use alena_domain::{fmt_instant, redact, AppError, Code, Result};
use alena_storage::{self as storage, db_err, io_err, Db};
use chrono::Utc;
use serde_json::{json, Map, Value};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Owner content only. Credentials, grant hashes and job payloads are never exported.
const EXPORTED: &[&str] = &[
    "workspaces",
    "tasks",
    "subtasks",
    "task_comments",
    "task_runs",
    "reports",
    "approval_requests",
    "approval_decisions",
    "conversations",
    "messages",
    "notes",
    "task_templates",
    "focus_sessions",
    "time_blocks",
    "memory_facts",
    "chat_sessions",
    "chat_items",
    "attachments",
    "tool_items",
];

impl App {
    /// With `path`, the export is written there and nothing large crosses the socket.
    pub(crate) async fn export_data(&self, p: &Value) -> Result<Value> {
        let db = self.db.read().await;
        let mut tx = db.pool.begin().await.map_err(db_err)?;
        let mut tables = Map::new();
        for table in EXPORTED {
            tables.insert(
                (*table).into(),
                json!(all(&mut tx, &format!("SELECT * FROM {table}"), &[]).await?),
            );
        }
        let settings = all(
            &mut tx,
            "SELECT key, value_json FROM settings WHERE key<>'owner_key'",
            &[],
        )
        .await?;
        tables.insert("settings".into(), json!(settings));
        let export = json!({ "format": "alena-export-1", "exported_at": fmt_instant(Utc::now()), "tables": tables });
        let Some(path) = p["path"].as_str() else {
            return Ok(export);
        };
        let path = std::path::Path::new(path);
        if !path.is_absolute() {
            return Err(AppError::bad("path must be absolute"));
        }
        let text =
            serde_json::to_vec_pretty(&export).map_err(|_| AppError::bad("export failed"))?;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .and_then(|mut f| f.write_all(&text))
            .map_err(io_err)?;
        Ok(json!({ "path": path, "bytes": text.len() }))
    }

    /// Counts and states only, so it can be attached to a bug report.
    pub(crate) async fn diagnostics(&self) -> Result<Value> {
        let db = self.db.read().await;
        let mut tx = db.pool.begin().await.map_err(db_err)?;
        let mut counts = Map::new();
        for table in EXPORTED.iter().chain(&[
            "domain_events",
            "jobs",
            "agent_sessions",
            "runtime_connections",
        ]) {
            counts.insert(
                (*table).into(),
                json!(count(&mut tx, &format!("SELECT COUNT(*) FROM {table}"), &[]).await?),
            );
        }
        let jobs = all(
            &mut tx,
            "SELECT kind, state, COUNT(*) AS n FROM jobs GROUP BY kind, state",
            &[],
        )
        .await?;
        let runtimes = all(
            &mut tx,
            "SELECT kind, status, protocol_version FROM runtime_connections",
            &[],
        )
        .await?;
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"), "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
            "schema": storage::supported_version(), "counts": counts, "jobs": jobs, "runtimes": runtimes,
            "data_dir": redact(&self.data_dir.display().to_string().replace(&std::env::var("HOME").unwrap_or_default(), "~")),
        }))
    }

    /// Erase the database, backups and run credentials. There is no undo.
    pub(crate) async fn delete_data(&self, actor: &Actor, params: Value) -> Result<Value> {
        if params["confirm"] != json!("DELETE") {
            return Err(AppError::new(
                Code::RequiresUserAction,
                "confirm must be the word DELETE",
            ));
        }
        // The sign-in names the owner, so it goes with the data.
        if let Some(provider) = self.provider() {
            provider.logout()?;
        }
        tracing::warn!(actor = %actor.id, "erasing all local data");
        for chat in self.query("SELECT id FROM chat_sessions", &[]).await? {
            let _ = std::fs::remove_dir_all(crate::chat::files_dir(
                chat["id"].as_str().unwrap_or("none"),
            ));
        }
        let erased = {
            let mut db = self.db.write().await;
            let live = db.path.clone();
            // Kept so that erasing data does not let someone else become the approver.
            let owner_key = {
                let mut c = db.pool.acquire().await.map_err(db_err)?;
                opt(
                    &mut c,
                    "SELECT value_json FROM settings WHERE key='owner_key'",
                    &[],
                )
                .await?
            };
            db.close().await;
            let erased = erase_files(&live, &self.data_dir);
            *db = Db::open(&live).await?;
            if let Some(row) = owner_key {
                let mut c = db.pool.acquire().await.map_err(db_err)?;
                exec(
                    &mut c,
                    "INSERT OR IGNORE INTO settings(key,value_json,version,updated_at) VALUES('owner_key',?,1,?)",
                    &[json!(row["value"].to_string()), json!(fmt_instant(Utc::now()))],
                )
                .await?;
            }
            erased
        };
        self.adapters.write().await.clear();
        self.chats.lock().await.clear();
        self.ensure_inbox().await?;
        *self.epoch.write().await = new_id();
        erased.map_err(|e| {
            tracing::error!(error = %e, "could not erase everything");
            AppError::new(
                Code::DbUnavailable,
                "Some files in Alena's data folder could not be removed; the rest is erased",
            )
        })?;
        Ok(json!({ "deleted": true }))
    }
}

/// Everything that holds the owner's data. One that is stuck does not keep the others.
fn erase_files(database: &Path, data_dir: &Path) -> std::io::Result<()> {
    let name = database.file_stem().unwrap_or_default().to_string_lossy();
    let mut outcome = Ok(());
    for entry in std::fs::read_dir(data_dir)?.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let removed = if file.starts_with(&*name) && file.contains(".db") {
            std::fs::remove_file(entry.path())
        } else if ["backups", "grants", "attachments", "mcp-backups"].contains(&file.as_str()) {
            std::fs::remove_dir_all(entry.path())
        } else {
            continue;
        };
        outcome = outcome.and(removed);
    }
    outcome
}
