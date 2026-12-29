//! Health, settings, widget layout, backup/restore and retention.

use crate::sql::{all, count, exec, one, opt, Get};
use crate::{new_id, params, Actor, App, Ctx};
use alena_domain::{self as domain, fmt_instant, AppError, Code, Result};
use alena_storage::{self as storage, db_err, io_err, Db};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Connection;
use std::path::PathBuf;

/// Preference keys the owner may change, each with its validator.
fn check_setting(key: &str, v: &Value) -> Result<()> {
    let ok = match key {
        "timezone" => v.as_str().is_some_and(|s| domain::timezone(s).is_ok()),
        "locale" => v.is_null() || matches!(v.as_str(), Some("id" | "en")),
        "layout_profile" => v
            .as_str()
            .is_some_and(|s| (1..=40).contains(&s.chars().count())),
        "assistant_mode" => matches!(v.as_str(), Some("off" | "external_pm" | "internal")),
        "assistant_allow_writes"
        | "direct_approval"
        | "notifications"
        | "onboarded"
        | "dialog_parser"
        | "calendar"
        | "island"
        | "island_fullscreen"
        | "brainstorm_consent" => v.is_boolean(),
        "widgets_all_spaces" => v.is_boolean(),
        // Off unless the owner turns it on; the only setting that opens a network listener.
        // `repo`: questions from the phone may also read the project files the owner allowed.
        // `work`: a tap on the phone may send the assistant's plan to Claude, and watch and stop it.
        "phone" => {
            v["enabled"].is_boolean()
                && v.as_object().is_some_and(|o| {
                    o.iter().all(|(k, v)| {
                        matches!(k.as_str(), "enabled" | "repo" | "work") && v.is_boolean()
                    })
                })
        }
        "profile" => matches!(v.as_str(), Some("developer" | "marketing" | "design")),
        "theme" => matches!(
            v.as_str(),
            Some("dark" | "light" | "pastel" | "anime" | "comic")
        ),
        // Workspace id to the folder whose files the assistant may read.
        "moodboard" | "assistant_repo" | "quiet_hours" | "herdr" | "assistant_provider"
        | "pm_target" | "git" | "update" => v.is_object() || v.is_null(),
        "agent_grant_days" => matches!(v.as_i64(), Some(1 | 7 | 30)),
        "retention_days" => v.as_i64().is_some_and(|d| (7..=3650).contains(&d)),
        "backup_keep" => v.as_i64().is_some_and(|d| (1..=60).contains(&d)),
        _ => false,
    };
    if ok && v.to_string().len() <= 4096 {
        Ok(())
    } else {
        Err(AppError::bad(format!(
            "unsupported setting or value: {key}"
        )))
    }
}

pub async fn setting(ctx: &mut Ctx<'_>, key: &str) -> Result<Value> {
    Ok(opt(
        ctx.tx,
        "SELECT value_json FROM settings WHERE key=?",
        &[json!(key)],
    )
    .await?
    .map(|r| r["value"].clone())
    .unwrap_or(Value::Null))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingUpdate {
    key: String,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Widget {
    id: Option<String>,
    widget_type: String,
    workspace_id: Option<String>,
    visible: bool,
    locked: bool,
    mode: String,
    layout_profile: Option<String>,
    display_ref: Option<String>,
    frame: Value,
    #[serde(default)]
    config: Value,
    expected_version: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WidgetId {
    id: String,
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "settings.get" => {
            let rows = all(
                ctx.tx,
                "SELECT key,value_json,version FROM settings ORDER BY key",
                &[],
            )
            .await?;
            let mut values = serde_json::Map::new();
            for r in &rows {
                values.insert(r.s("key").into(), r["value"].clone());
            }
            Ok(json!({ "values": values }))
        }
        "settings.update" => {
            let p: SettingUpdate = params(p)?;
            check_setting(&p.key, &p.value)?;
            exec(
                ctx.tx,
                "INSERT INTO settings(key,value_json,version,updated_at) VALUES(?,?,1,?) \
                 ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, version=version+1, updated_at=excluded.updated_at",
                &[json!(p.key), json!(p.value.to_string()), ctx.stamp()],
            )
            .await?;
            let version = count(
                ctx.tx,
                "SELECT version FROM settings WHERE key=?",
                &[json!(p.key)],
            )
            .await?;
            ctx.emit(
                "settings.changed",
                "settings",
                &p.key,
                version,
                None,
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&p.key, version))
        }
        "widgets.list" => Ok(
            json!({ "items": all(ctx.tx, "SELECT * FROM widget_instances ORDER BY created_at, id", &[]).await? }),
        ),
        "widgets.upsert" => {
            let p: Widget = params(p)?;
            if !["desktop", "floating"].contains(&p.mode.as_str()) {
                return Err(AppError::bad("mode must be desktop or floating"));
            }
            for k in ["x", "y", "w", "h"] {
                if !p.frame[k]
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n.abs() < 100_000.0)
                {
                    return Err(AppError::bad("frame needs finite x,y,w,h"));
                }
            }
            if p.config.to_string().len() > 4096 || p.frame.to_string().len() > 1024 {
                return Err(AppError::bad("widget config too large"));
            }
            if let Some(w) = &p.workspace_id {
                crate::workspaces::find(ctx, w).await?;
            }
            let id = p.id.unwrap_or_else(new_id);
            let prior = opt(
                ctx.tx,
                "SELECT version FROM widget_instances WHERE id=?",
                &[json!(id)],
            )
            .await?;
            let version = match &prior {
                Some(w) => {
                    if p.expected_version.is_some_and(|v| v != w.i("version")) {
                        return Err(AppError::conflict(w.i("version")));
                    }
                    w.i("version") + 1
                }
                None => 1,
            };
            let now = ctx.stamp();
            exec(
                ctx.tx,
                "INSERT INTO widget_instances(id,widget_type,workspace_id,visible,locked,mode,layout_profile,display_ref,frame_json,config_json,version,created_at,updated_at) \
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET workspace_id=excluded.workspace_id, visible=excluded.visible, \
                 locked=excluded.locked, mode=excluded.mode, layout_profile=excluded.layout_profile, display_ref=excluded.display_ref, \
                 frame_json=excluded.frame_json, config_json=excluded.config_json, version=excluded.version, updated_at=excluded.updated_at",
                &[
                    json!(id),
                    json!(domain::text("widget_type", &p.widget_type, 40)?),
                    json!(p.workspace_id),
                    json!(p.visible),
                    json!(p.locked),
                    json!(p.mode),
                    json!(p.layout_profile.unwrap_or_else(|| "default".into())),
                    json!(p.display_ref),
                    json!(p.frame.to_string()),
                    json!(if p.config.is_null() { "{}".into() } else { p.config.to_string() }),
                    json!(version),
                    now.clone(),
                    now,
                ],
            )
            .await?;
            ctx.emit("widget.changed", "widget", &id, version, None, json!({}))
                .await?;
            Ok(ctx.ack(&id, version))
        }
        "widgets.delete" => {
            let p: WidgetId = params(p)?;
            one(
                ctx.tx,
                "widget",
                "SELECT id FROM widget_instances WHERE id=?",
                &[json!(p.id)],
            )
            .await?;
            exec(
                ctx.tx,
                "DELETE FROM widget_instances WHERE id=?",
                &[json!(p.id)],
            )
            .await?;
            ctx.emit("widget.deleted", "widget", &p.id, 0, None, json!({}))
                .await?;
            Ok(ctx.ack(&p.id, 0))
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupCreate {
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    path: String,
    #[serde(default)]
    confirm: bool,
}

impl App {
    pub(crate) fn backup_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    /// Backup and restore run outside the command transaction.
    pub(crate) async fn backup_method(
        &self,
        _actor: &Actor,
        method: &str,
        p: Value,
    ) -> Result<Value> {
        match method {
            "backup.create" => {
                let p: BackupCreate = params(p)?;
                let auto = p.label.as_deref() == Some("auto");
                let path = self
                    .create_backup(if auto { "auto" } else { "manual" })
                    .await?;
                Ok(json!({ "path": path }))
            }
            "backup.list" => {
                let mut items: Vec<String> = std::fs::read_dir(self.backup_dir())
                    .map(|d| {
                        d.flatten()
                            .map(|e| e.path().display().to_string())
                            .filter(|p| p.ends_with(".db"))
                            .collect()
                    })
                    .unwrap_or_default();
                items.sort();
                Ok(json!({ "items": items }))
            }
            "backup.restore_preview" => {
                let p: Restore = params(p)?;
                let (ok, workspaces, tasks, version) =
                    storage::inspect(PathBuf::from(&p.path).as_path()).await?;
                Ok(json!({
                    "integrity_ok": ok, "workspaces": workspaces, "tasks": tasks,
                    "schema_version": version, "compatible": ok && version <= storage::supported_version(),
                }))
            }
            "backup.restore_confirm" => {
                let p: Restore = params(p)?;
                if !p.confirm {
                    return Err(AppError::new(
                        Code::RequiresUserAction,
                        "confirm=true is required",
                    ));
                }
                let source = PathBuf::from(&p.path);
                let (ok, _, _, version) = storage::inspect(&source).await?;
                if !ok || version > storage::supported_version() {
                    return Err(AppError::bad("Backup is damaged or from a newer version"));
                }
                let mut db = self.db.write().await;
                let live = db.path.clone();
                let candidate = live.with_extension("restore-check.db");
                let trust = {
                    let mut c = db.pool.acquire().await.map_err(db_err)?;
                    all(
                        &mut c,
                        "SELECT key, value_json, version, updated_at FROM settings WHERE key IN ('owner_key','direct_approval','phone','assistant_repo','assistant_allow_writes','brainstorm_consent')",
                        &[],
                    )
                    .await?
                };
                let files = self.data_dir.join("attachments");
                let prepared = prepare_restore(&source, &candidate, &trust, &files).await;
                // Opening an older backup keeps a copy of it, which is the backup itself.
                remove_database(&candidate.with_extension("pre-migration.db"));
                if let Err(e) = prepared {
                    remove_database(&candidate);
                    return Err(e);
                }
                db.close().await;
                let stamp = Utc::now().format("%Y%m%dT%H%M%S").to_string();
                let kept = storage::swap_in(&live, &candidate, &stamp);
                *db = Db::open(&live).await?;
                remove_database(&candidate);
                let kept = kept?;
                *self.epoch.write().await = new_id();
                Ok(json!({ "restored": true, "previous_database": kept }))
            }
            _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
        }
    }

    pub async fn create_backup(&self, label: &str) -> Result<String> {
        let dir = self.backup_dir();
        std::fs::create_dir_all(&dir).map_err(io_err)?;
        let stamp = Utc::now().format("%Y%m%dT%H%M%S%3f");
        let path = dir.join(format!("alena-{label}-{stamp}.db"));
        let db = self.db.read().await;
        db.backup_to(&path).await?;
        if let Err(e) = embed_attachments(&path, &self.data_dir.join("attachments")).await {
            remove_database(&path);
            return Err(e);
        }
        Ok(path.display().to_string())
    }

    /// Daily rolling backup, event pruning and key expiry (docs/04 §4.6).
    pub async fn maintain(&self) -> Result<()> {
        let today = Utc::now().format("%Y%m%d").to_string();
        let prefix = "alena-auto-";
        let mut autos: Vec<PathBuf> = std::fs::read_dir(self.backup_dir())
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        autos.retain(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix))
        });
        autos.sort();
        let has_today = autos
            .iter()
            .any(|p| p.to_string_lossy().contains(&format!("{prefix}{today}")));
        if !has_today {
            autos.push(PathBuf::from(self.create_backup("auto").await?));
        }
        // A command writes its credential or attachment file before it commits the row.
        let _guard = self.write.lock().await;
        let db = self.db.read().await;
        let mut c = db.pool.acquire().await.map_err(db_err)?;
        crate::auth::sweep_grant_files(&mut c, &self.data_dir).await?;
        let number = |v: Option<Value>, d: i64| v.and_then(|r| r["value"].as_i64()).unwrap_or(d);
        let keep = number(
            opt(
                &mut c,
                "SELECT value_json FROM settings WHERE key='backup_keep'",
                &[],
            )
            .await?,
            7,
        );
        let days = number(
            opt(
                &mut c,
                "SELECT value_json FROM settings WHERE key='retention_days'",
                &[],
            )
            .await?,
            90,
        );
        let excess = autos.len().saturating_sub(keep as usize);
        for old in autos.into_iter().take(excess) {
            let _ = std::fs::remove_file(old);
        }
        // Decrypted imports and copies of MCP settings may hold secrets. They do not stay around
        // once there has been time to use them.
        let week = std::time::Duration::from_secs(7 * 24 * 3600);
        for (dir, prefix) in [
            (self.backup_dir(), "alena-imported-"),
            (self.data_dir.join("mcp-backups"), ""),
        ] {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > week));
                if stale && entry.file_name().to_string_lossy().starts_with(prefix) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        // Files whose row is gone (a deleted conversation) are removed.
        let kept: std::collections::HashSet<String> =
            all(&mut c, "SELECT managed_rel_path FROM attachments", &[])
                .await?
                .iter()
                .map(|r| r.s("managed_rel_path").to_string())
                .collect();
        for entry in std::fs::read_dir(self.data_dir.join("attachments"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.path().is_file()
                && !kept.contains(entry.file_name().to_string_lossy().as_ref())
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let now = Utc::now();
        exec(
            &mut c,
            "DELETE FROM idempotency_keys WHERE expires_at<?",
            &[json!(fmt_instant(now))],
        )
        .await?;
        // Decisions and reviews keep their audit events; only routine change events are pruned.
        exec(
            &mut c,
            "DELETE FROM domain_events WHERE occurred_at<? AND event_type NOT LIKE 'approval.%' AND event_type NOT LIKE 'review.%' \
             AND event_type NOT IN ('task.completed','task.reopened')",
            &[json!(fmt_instant(now - Duration::days(days)))],
        )
        .await?;
        Ok(())
    }
}

fn remove_database(path: &std::path::Path) {
    for suffix in ["", "-wal", "-shm"] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        let _ = std::fs::remove_file(file);
    }
}

/// Migrate a copy of the backup and strip everything a file must not decide: who may approve,
/// which clients are trusted, and which sends or requests are still open.
async fn prepare_restore(
    source: &std::path::Path,
    candidate: &std::path::Path,
    trust: &[Value],
    files: &std::path::Path,
) -> Result<()> {
    remove_database(candidate);
    std::fs::copy(source, candidate).map_err(io_err)?;
    let db = Db::open(candidate).await?;
    let mut c = db.pool.acquire().await.map_err(db_err)?;
    let now = json!(fmt_instant(Utc::now()));
    exec(
        &mut c,
        "DELETE FROM settings WHERE key IN ('owner_key','direct_approval','phone','assistant_repo','assistant_allow_writes','brainstorm_consent')",
        &[],
    )
    .await?;
    // A folder trusted back then may not be trusted now; the chat screen asks again.
    exec(&mut c, "DELETE FROM chat_trust", &[]).await?;
    for row in trust {
        exec(
            &mut c,
            "INSERT INTO settings(key,value_json,version,updated_at) VALUES(?,?,?,?)",
            &[
                row["key"].clone(),
                json!(row["value"].to_string()),
                row["version"].clone(),
                row["updated_at"].clone(),
            ],
        )
        .await?;
    }
    exec(
        &mut c,
        "UPDATE jobs SET state='unknown' WHERE state IN ('queued','claimed')",
        &[],
    )
    .await?;
    for table in ["agent_grants", "client_grants", "phone_devices"] {
        exec(
            &mut c,
            &format!("UPDATE {table} SET revoked_at=? WHERE revoked_at IS NULL"),
            std::slice::from_ref(&now),
        )
        .await?;
    }
    exec(&mut c, "UPDATE approval_requests SET status='stale', closed_at=?, updated_at=? WHERE status='pending'", &[now.clone(), now]).await?;
    extract_attachments(&mut c, files).await?;
    exec(&mut c, "PRAGMA wal_checkpoint(TRUNCATE)", &[]).await?;
    drop(c);
    db.close().await;
    Ok(())
}

/// Attached files ride inside the backup database, so every copy (manual, daily, encrypted,
/// synced) is one self-contained file.
/// shortcut: each backup holds its own copy of every attachment; deduplicate if disk use matters.
async fn embed_attachments(backup: &std::path::Path, files: &std::path::Path) -> Result<()> {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(backup);
    let mut c = sqlx::SqliteConnection::connect_with(&options)
        .await
        .map_err(db_err)?;
    let rows = all(&mut c, "SELECT managed_rel_path FROM attachments", &[]).await?;
    if !rows.is_empty() {
        exec(
            &mut c,
            "CREATE TABLE backup_files(rel_path TEXT PRIMARY KEY, bytes BLOB NOT NULL)",
            &[],
        )
        .await?;
        for row in &rows {
            let name = row.s("managed_rel_path");
            // A file already missing on disk cannot be saved; the rest still are.
            let Ok(bytes) = std::fs::read(files.join(name)) else {
                continue;
            };
            sqlx::query("INSERT OR IGNORE INTO backup_files VALUES(?,?)")
                .bind(name)
                .bind(bytes)
                .execute(&mut c)
                .await
                .map_err(db_err)?;
        }
    }
    c.close().await.map_err(db_err)
}

/// Only a bare file name may come out of a backup.
fn plain_name(name: &str) -> bool {
    std::path::Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        == Some(name)
}

async fn extract_attachments(
    c: &mut sqlx::SqliteConnection,
    files: &std::path::Path,
) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    // Attachment rows are later joined onto the folder to reveal or delete files.
    for row in all(c, "SELECT id, managed_rel_path FROM attachments", &[]).await? {
        if !plain_name(row.s("managed_rel_path")) {
            exec(
                c,
                "DELETE FROM attachments WHERE id=?",
                &[row["id"].clone()],
            )
            .await?;
        }
    }
    let present = all(
        c,
        "SELECT name FROM sqlite_master WHERE type='table' AND name='backup_files'",
        &[],
    )
    .await?;
    if present.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(files).map_err(io_err)?;
    for row in all(c, "SELECT rel_path FROM backup_files", &[]).await? {
        let name = row.s("rel_path");
        if !plain_name(name) || files.join(name).exists() {
            continue;
        }
        let bytes: Vec<u8> = sqlx::query_scalar("SELECT bytes FROM backup_files WHERE rel_path=?")
            .bind(name)
            .fetch_one(&mut *c)
            .await
            .map_err(db_err)?;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(files.join(name))
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(io_err)?;
    }
    exec(c, "DROP TABLE backup_files", &[]).await?;
    exec(c, "VACUUM", &[]).await?;
    Ok(())
}
