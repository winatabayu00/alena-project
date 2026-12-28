use crate::sql::{all, count, exec, one, Get};
use crate::{new_id, params, Ctx};
use alena_domain::{self as domain, AppError, Result, WorkspaceMode};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    name: String,
    mode: String,
    timezone: Option<String>,
    color: Option<String>,
    local_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    workspace_id: String,
    expected_version: i64,
    #[serde(default)]
    patch: Patch,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Patch {
    name: Option<String>,
    color: Option<String>,
    local_path: Option<String>,
    timezone: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct List {
    #[serde(default)]
    include_archived: bool,
    cursor: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    workspace_id: String,
}

fn path(value: &str) -> Result<String> {
    let v = domain::bounded("local_path", value, 1024)?;
    // Stored in full: nothing that uses the folder later knows what `~` means.
    let v = match (v.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => v,
    };
    if !v.is_empty() && !v.starts_with('/') {
        return Err(AppError::bad("local_path must be absolute"));
    }
    Ok(v)
}

pub async fn find(ctx: &mut Ctx<'_>, id: &str) -> Result<Value> {
    ctx.scope(id)?;
    one(
        ctx.tx,
        "workspace",
        "SELECT * FROM workspaces WHERE id=?",
        &[json!(id)],
    )
    .await
}

/// Workspace that accepts new work.
pub async fn active(ctx: &mut Ctx<'_>, id: &str) -> Result<Value> {
    let w = find(ctx, id).await?;
    if w.so("archived_at").is_some() {
        return Err(AppError::transition("Workspace is archived"));
    }
    Ok(w)
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "workspaces.create" => {
            let p: Create = params(p)?;
            let mode = WorkspaceMode::parse(&p.mode)?;
            if mode == WorkspaceMode::Inbox {
                return Err(AppError::bad("Inbox is created by the system"));
            }
            let tz = p.timezone.unwrap_or_else(|| "Asia/Jakarta".into());
            domain::timezone(&tz)?;
            let id = new_id();
            let now = ctx.stamp();
            exec(
                ctx.tx,
                "INSERT INTO workspaces(id,name,mode,color,local_path,timezone,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?)",
                &[
                    json!(id),
                    json!(domain::text("name", &p.name, 120)?),
                    json!(mode.as_str()),
                    json!(p.color.map(|c| domain::text("color", &c, 32)).transpose()?),
                    json!(p.local_path.as_deref().map(path).transpose()?),
                    json!(tz),
                    now.clone(),
                    now,
                ],
            )
            .await?;
            ctx.emit(
                "workspace.created",
                "workspace",
                &id,
                1,
                Some(&id),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&id, 1))
        }
        "workspaces.list" => {
            let p: List = params(p)?;
            let limit = p.limit.unwrap_or(50).clamp(1, 200);
            let offset: i64 = p.cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
            let archived = if p.include_archived {
                "1"
            } else {
                "archived_at IS NULL"
            };
            let allowed = ctx.actor.workspaces.clone();
            let mut items = all(
                ctx.tx,
                &format!(
                    "SELECT w.*, (SELECT COUNT(*) FROM tasks t WHERE t.workspace_id=w.id AND t.status NOT IN ('completed','cancelled')) AS open_count \
                     FROM workspaces w WHERE {archived} ORDER BY (mode<>'inbox'), name, id"
                ),
                &[],
            )
            .await?;
            if let Some(a) = allowed {
                items.retain(|w| a.iter().any(|id| id == w.s("id")));
            }
            let total = items.len() as i64;
            let page: Vec<Value> = items
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .collect();
            let next = (offset + limit < total).then(|| (offset + limit).to_string());
            Ok(json!({ "items": page, "next_cursor": next }))
        }
        "workspaces.get" => {
            let p: Id = params(p)?;
            find(ctx, &p.workspace_id).await
        }
        "workspaces.update" => {
            let p: Update = params(p)?;
            let w = active(ctx, &p.workspace_id).await?;
            if w.i("version") != p.expected_version {
                return Err(AppError::conflict(w.i("version")));
            }
            let patch = p.patch;
            if let Some(tz) = &patch.timezone {
                domain::timezone(tz)?;
            }
            let version = p.expected_version + 1;
            exec(
                ctx.tx,
                "UPDATE workspaces SET name=COALESCE(?,name), color=COALESCE(?,color), local_path=COALESCE(?,local_path), \
                 timezone=COALESCE(?,timezone), version=?, updated_at=? WHERE id=?",
                &[
                    json!(patch.name.map(|n| domain::text("name", &n, 120)).transpose()?),
                    json!(patch.color.map(|c| domain::bounded("color", &c, 32)).transpose()?),
                    json!(patch.local_path.as_deref().map(path).transpose()?),
                    json!(patch.timezone),
                    json!(version),
                    ctx.stamp(),
                    json!(p.workspace_id),
                ],
            )
            .await?;
            ctx.emit(
                "workspace.changed",
                "workspace",
                &p.workspace_id,
                version,
                Some(&p.workspace_id),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&p.workspace_id, version))
        }
        "workspaces.archive" => {
            let p: Update = params(p)?;
            let w = active(ctx, &p.workspace_id).await?;
            if w.s("mode") == "inbox" {
                return Err(AppError::transition("Inbox cannot be archived"));
            }
            if w.i("version") != p.expected_version {
                return Err(AppError::conflict(w.i("version")));
            }
            let running = count(
                ctx.tx,
                "SELECT COUNT(*) FROM task_runs r JOIN tasks t ON t.id=r.task_id WHERE t.workspace_id=? AND r.state IN ('assigned','running','blocked')",
                &[json!(p.workspace_id)],
            )
            .await?;
            if running > 0 {
                return Err(AppError::transition("Workspace has active agent runs"));
            }
            let version = p.expected_version + 1;
            let now = ctx.stamp();
            exec(
                ctx.tx,
                "UPDATE workspaces SET archived_at=?, version=?, updated_at=? WHERE id=?",
                &[now.clone(), json!(version), now, json!(p.workspace_id)],
            )
            .await?;
            ctx.emit(
                "workspace.archived",
                "workspace",
                &p.workspace_id,
                version,
                Some(&p.workspace_id),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&p.workspace_id, version))
        }
        _ => Err(AppError::new(
            domain::Code::UnsupportedCapability,
            "unknown method",
        )),
    }
}
