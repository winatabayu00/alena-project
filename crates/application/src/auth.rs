//! Credential -> actor. Actor identity never comes from request parameters.

use crate::sql::{all, exec, one, opt, Get};
use crate::{digest, new_id, params, Actor, ActorKind, App, Ctx};
use alena_domain::{self as domain, fmt_instant, AppError, Code, Result};
use alena_storage::{db_err, io_err, restrict};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

pub const OWNER_UI_TOKEN: &str = "owner_ui.token";
pub const OWNER_CLI_TOKEN: &str = "owner_cli.token";

/// 256-bit random secret as hex.
pub fn new_secret() -> Result<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b)
        .map_err(|_| AppError::new(Code::InternalError, "no system randomness"))?;
    Ok(hex::encode(b))
}

pub(crate) fn load_or_create_token(dir: &Path, name: &str) -> Result<String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = dir.join(name);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let t = existing.trim().to_string();
        if t.len() == 64 {
            restrict(&path)?;
            return Ok(t);
        }
        std::fs::remove_file(&path).map_err(io_err)?;
    }
    let secret = new_secret()?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(secret.as_bytes()))
        .map_err(io_err)?;
    Ok(secret)
}

/// Where the `alena` CLI is: inside the app bundle, or beside the daemon in a source build.
pub(crate) fn cli_path() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|exe| cli_in(exe.parent()?))
        .unwrap_or_else(|| "alena".into())
}

fn cli_in(dir: &Path) -> Option<String> {
    // Order matters: `MacOS/Alena` (the app) equals `alena` on a case-insensitive disk.
    ["../Resources/alena", "alena"]
        .iter()
        .map(|p| dir.join(p))
        .find(|p| p.is_file())
        .map(|p| p.canonicalize().unwrap_or(p).display().to_string())
}

pub(crate) fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Private (0600) credential file under `grants/`, replacing any previous one.
pub(crate) fn write_grant_file(dir: &Path, name: &str, secret: &str) -> Result<String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = dir.join("grants");
    std::fs::create_dir_all(&dir).map_err(io_err)?;
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(secret.as_bytes()))
        .map_err(io_err)?;
    Ok(path.display().to_string())
}

/// Delete credential files whose grant is gone, revoked or expired. A file is named after its client
/// grant, its run, or its conversation (`pm-`), and ends in `.token` or `.mcp.json`.
/// The caller holds the write lock: a file is written before its grant is committed.
pub(crate) async fn sweep_grant_files(c: &mut sqlx::SqliteConnection, dir: &Path) -> Result<()> {
    let live: std::collections::HashSet<String> = all(
        c,
        "SELECT id FROM client_grants WHERE revoked_at IS NULL AND expires_at>?1 \
         UNION SELECT conversation_id FROM client_grants WHERE conversation_id IS NOT NULL AND revoked_at IS NULL AND expires_at>?1 \
         UNION SELECT run_id FROM agent_grants WHERE revoked_at IS NULL AND expires_at>?1",
        &[json!(fmt_instant(Utc::now()))],
    )
    .await?
    .iter()
    .map(|r| r.s("id").to_string())
    .collect();
    for entry in std::fs::read_dir(dir.join("grants"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let id = name
            .strip_suffix(".token")
            .or_else(|| name.strip_suffix(".mcp.json"))
            .map(|id| id.strip_prefix("pm-").unwrap_or(id));
        if id.is_some_and(|id| uuid::Uuid::parse_str(id).is_ok() && !live.contains(id)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

fn denied() -> AppError {
    AppError::new(
        Code::AuthRequired,
        "Credential is missing, expired or revoked",
    )
}

impl App {
    pub async fn authenticate(&self, token: &str) -> Result<Actor> {
        // Compare digests so the comparison time does not depend on the secret.
        let hash = digest(token);
        if hash == self.owner_ui_hash {
            return Ok(Actor::owner(ActorKind::OwnerUi));
        }
        if hash == self.owner_cli_hash {
            return Ok(Actor::owner(ActorKind::OwnerCli));
        }
        let db = self.db.read().await;
        let mut c = db.pool.acquire().await.map_err(db_err)?;
        let now = json!(fmt_instant(Utc::now()));
        if let Some(g) = opt(
            &mut c,
            "SELECT g.id, g.run_id, t.workspace_id FROM agent_grants g JOIN task_runs r ON r.id=g.run_id \
             JOIN tasks t ON t.id=r.task_id WHERE g.token_hash=? AND g.revoked_at IS NULL AND g.expires_at>?",
            &[json!(hash), now.clone()],
        )
        .await?
        {
            return Ok(Actor {
                kind: ActorKind::AgentBridge,
                id: format!("grant:{}", g.s("id")),
                workspaces: Some(vec![g.s("workspace_id").into()]),
                run_id: Some(g.s("run_id").into()),
                conversation_id: None,
            });
        }
        let g = opt(
            &mut c,
            "SELECT * FROM client_grants WHERE token_hash=? AND revoked_at IS NULL AND expires_at>?",
            &[json!(hash), now],
        )
        .await?
        .ok_or_else(denied)?;
        let kind = match g.s("kind") {
            "external_pm" => ActorKind::ExternalPm,
            "external_pm_bridge" => ActorKind::ExternalPmBridge,
            "internal_assistant" => ActorKind::InternalAssistant,
            _ => return Err(denied()),
        };
        Ok(Actor {
            kind,
            id: format!("grant:{}", g.s("id")),
            workspaces: serde_json::from_value(g["workspaces"].clone()).map_err(|_| denied())?,
            run_id: None,
            conversation_id: g.so("conversation_id").map(str::to_string),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    kind: String,
    label: String,
    workspace_ids: Vec<String>,
    conversation_id: Option<String>,
    ttl_hours: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Renew {
    grant_id: String,
    ttl_hours: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    grant_id: String,
}

/// Owner-managed grants for PM and MCP clients. The secret is returned exactly once.
pub async fn handle(ctx: &mut Ctx<'_>, dir: &Path, method: &str, p: Value) -> Result<Value> {
    match method {
        "grants.create" => {
            let p: Create = params(p)?;
            if !["external_pm", "external_pm_bridge", "internal_assistant"]
                .contains(&p.kind.as_str())
            {
                return Err(AppError::bad("unsupported grant kind"));
            }
            if p.workspace_ids.is_empty() {
                return Err(AppError::bad("select at least one workspace"));
            }
            for w in &p.workspace_ids {
                crate::workspaces::active(ctx, w).await?;
            }
            let id = new_id();
            let secret = new_secret()?;
            let ttl = p.ttl_hours.unwrap_or(24).clamp(1, 24 * 30);
            exec(
                ctx.tx,
                "INSERT INTO client_grants VALUES(?,?,?,?,?,?,?,NULL,?)",
                &[
                    json!(id),
                    json!(p.kind),
                    json!(domain::text("label", &p.label, 80)?),
                    json!(digest(&secret)),
                    json!(serde_json::to_string(&p.workspace_ids).unwrap_or_default()),
                    json!(p.conversation_id),
                    json!(fmt_instant(ctx.now + Duration::hours(ttl))),
                    ctx.stamp(),
                ],
            )
            .await?;
            ctx.emit(
                "grant.created",
                "grant",
                &id,
                1,
                None,
                json!({ "kind": p.kind }),
            )
            .await?;
            let mut out = ctx.ack(&id, 1);
            if p.kind == "external_pm" {
                let file = write_grant_file(dir, &format!("{id}.token"), &secret)?;
                // Alena only prints the command; the owner runs it (no third-party config edits).
                out["mcp_command"] = json!(format!(
                    "claude mcp add alena -e ALENA_HOME={} -- {} mcp serve --token-file {}",
                    shell_quote(&dir.display().to_string()),
                    shell_quote(&cli_path()),
                    shell_quote(&file),
                ));
                // For an agent Alena itself starts: passed as `claude --mcp-config`, so nothing
                // in the owner's own Claude configuration changes.
                let config = json!({ "mcpServers": { "alena": {
                    "command": cli_path(),
                    "args": ["mcp", "serve", "--token-file", file],
                    "env": { "ALENA_HOME": dir },
                } } });
                out["mcp_config"] = json!(write_grant_file(
                    dir,
                    &format!("{id}.mcp.json"),
                    &config.to_string()
                )?);
            }
            out["secret"] = json!(secret);
            Ok(out)
        }
        "grants.list" => Ok(json!({ "items": all(
            ctx.tx,
            "SELECT id,kind,label,workspaces_json,conversation_id,expires_at,revoked_at,created_at FROM client_grants ORDER BY created_at DESC",
            &[],
        ).await? })),
        "grants.revoke" => {
            let p: Id = params(p)?;
            one(
                ctx.tx,
                "grant",
                "SELECT id FROM client_grants WHERE id=?",
                &[json!(p.grant_id)],
            )
            .await?;
            exec(
                ctx.tx,
                "UPDATE client_grants SET revoked_at=? WHERE id=?",
                &[ctx.stamp(), json!(p.grant_id)],
            )
            .await?;
            // The id is known to exist, so it is safe as a file name.
            for ext in ["token", "mcp.json"] {
                let _ =
                    std::fs::remove_file(dir.join("grants").join(format!("{}.{ext}", p.grant_id)));
            }
            ctx.emit("grant.revoked", "grant", &p.grant_id, 1, None, json!({}))
                .await?;
            Ok(ctx.ack(&p.grant_id, 1))
        }
        "grants.renew" => {
            let p: Renew = params(p)?;
            let grant = one(
                ctx.tx,
                "grant",
                "SELECT * FROM client_grants WHERE id=?",
                &[json!(p.grant_id)],
            )
            .await?;
            if !grant["revoked_at"].is_null() {
                return Err(AppError::transition("Revoked access cannot be renewed"));
            }
            // Same secret, later end: a running agent keeps working.
            let until = ctx.now + Duration::hours(p.ttl_hours.clamp(1, 24 * 30));
            exec(
                ctx.tx,
                "UPDATE client_grants SET expires_at=? WHERE id=?",
                &[json!(fmt_instant(until)), json!(p.grant_id)],
            )
            .await?;
            ctx.emit("grant.renewed", "grant", &p.grant_id, 1, None, json!({}))
                .await?;
            Ok(ctx.ack(&p.grant_id, 1))
        }
        "grants.remove_inactive" => {
            exec(
                ctx.tx,
                "DELETE FROM client_grants WHERE revoked_at IS NOT NULL OR expires_at<=?",
                &[ctx.stamp()],
            )
            .await?;
            ctx.emit("grant.removed", "grant", "inactive", 1, None, json!({}))
                .await?;
            Ok(ctx.ack("inactive", 1))
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cli_is_found_in_a_bundle_and_paths_are_quoted() {
        let app = tempfile::tempdir().unwrap();
        for dir in ["MacOS", "Resources"] {
            std::fs::create_dir(app.path().join(dir)).unwrap();
        }
        std::fs::write(app.path().join("MacOS/Alena"), "gui").unwrap();
        std::fs::write(app.path().join("Resources/alena"), "cli").unwrap();
        let found = cli_in(&app.path().join("MacOS")).unwrap();
        assert!(found.ends_with("/Resources/alena"), "{found}");
        assert_eq!(cli_in(&app.path().join("Nowhere")), None);
        assert_eq!(shell_quote("a b's"), r"'a b'\''s'");
    }

    /// The file is written before its row is committed.
    #[tokio::test]
    async fn maintenance_does_not_sweep_a_credential_being_issued() {
        let dir = tempfile::tempdir().unwrap();
        let app = std::sync::Arc::new(App::open(dir.path().into()).await.unwrap());
        let owner = Actor::owner(ActorKind::OwnerUi);
        app.maintain().await.unwrap();
        let id = new_id();
        let mut tx = app.begin(&owner).await.unwrap();
        exec(
            tx.ctx().tx,
            "INSERT INTO client_grants VALUES(?,'external_pm','x','h','[]',NULL,'2999-01-01T00:00:00.000Z',NULL,'2026-01-01T00:00:00.000Z')",
            &[json!(id)],
        )
        .await
        .unwrap();
        let file = write_grant_file(dir.path(), &format!("{id}.token"), "secret").unwrap();
        let sweeping = tokio::spawn({
            let app = app.clone();
            async move { app.maintain().await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        tx.commit().await.unwrap();
        sweeping.await.unwrap().unwrap();
        assert!(Path::new(&file).exists());
    }
}
