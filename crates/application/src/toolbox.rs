//! Data behind the widget's Tools menu. Owner only; nothing here reaches a model.

use crate::sql::{all, exec, one, Get};
use crate::{new_id, params, Ctx};
use alena_domain::{self as domain, AppError, Code, Result};
use serde::Deserialize;
use serde_json::{json, Value};

/// Per kind, so one screen cannot fill the database.
const MAX_ITEMS: i64 = 200;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    kind: String,
    /// Items of this workspace and the ones that belong to all.
    workspace_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    id: Option<String>,
    expected_version: Option<i64>,
    kind: String,
    workspace_id: Option<String>,
    data: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Link {
    title: String,
    /// A web address, or the absolute path of a file or app.
    target: String,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Kpi {
    name: String,
    goal: f64,
    actual: f64,
    #[serde(default)]
    unit: String,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Palette {
    name: String,
    colors: Vec<String>,
}

fn kind(value: &str) -> Result<&str> {
    match value {
        "link" | "kpi" | "palette" => Ok(value),
        _ => Err(AppError::bad("kind")),
    }
}

/// The stored form of `data`, rebuilt from the fields that were checked.
fn check(kind: &str, data: Value) -> Result<Value> {
    let bad = |_| AppError::bad(format!("invalid {kind}"));
    Ok(match kind {
        "link" => {
            let mut l: Link = serde_json::from_value(data).map_err(bad)?;
            l.title = domain::text("title", &l.title, 200)?;
            l.target = domain::text("target", &l.target, 2000)?;
            let web = ["http://", "https://"]
                .iter()
                .any(|p| l.target.strip_prefix(p).is_some_and(|r| !r.is_empty()));
            if !web && !l.target.starts_with('/') {
                return Err(AppError::bad(
                    "a link is an http(s) address or a file or app on this Mac",
                ));
            }
            json!(l)
        }
        "kpi" => {
            let mut k: Kpi = serde_json::from_value(data).map_err(bad)?;
            k.name = domain::text("name", &k.name, 200)?;
            k.unit = domain::bounded("unit", &k.unit, 20)?;
            let sane = |v: f64| v.is_finite() && (0.0..=1e15).contains(&v);
            if !sane(k.goal) || k.goal == 0.0 || !sane(k.actual) {
                return Err(AppError::bad("goal must be above 0 and actual not below 0"));
            }
            json!(k)
        }
        _ => {
            let mut p: Palette = serde_json::from_value(data).map_err(bad)?;
            p.name = domain::text("name", &p.name, 100)?;
            let hex = |c: &String| {
                c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|c| c.is_ascii_hexdigit())
            };
            if p.colors.len() > 24 || !p.colors.iter().all(hex) {
                return Err(AppError::bad("up to 24 colors written as #RRGGBB"));
            }
            json!(p)
        }
    })
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "tools_data.list" => {
            let f: Filter = params(p)?;
            let items = all(
                ctx.tx,
                "SELECT * FROM tool_items WHERE kind=?1 AND (?2 IS NULL OR workspace_id=?2 OR workspace_id IS NULL) ORDER BY created_at, rowid",
                &[json!(kind(&f.kind)?), json!(f.workspace_id)],
            )
            .await?;
            Ok(json!({ "items": items }))
        }
        "tools_data.save" => {
            let s: Save = params(p)?;
            let kind = kind(&s.kind)?;
            if let Some(w) = &s.workspace_id {
                crate::workspaces::active(ctx, w).await?;
            }
            let data = check(kind, s.data)?.to_string();
            let now = ctx.stamp();
            let (id, version) = match s.id {
                Some(id) => {
                    let row = one(
                        ctx.tx,
                        "item",
                        "SELECT version FROM tool_items WHERE id=? AND kind=?",
                        &[json!(id), json!(kind)],
                    )
                    .await?;
                    let version = s
                        .expected_version
                        .ok_or_else(|| AppError::bad("expected_version"))?;
                    if row.i("version") != version {
                        return Err(AppError::conflict(row.i("version")));
                    }
                    exec(ctx.tx, "UPDATE tool_items SET workspace_id=?, data_json=?, version=version+1, updated_at=? WHERE id=?",
                        &[json!(s.workspace_id), json!(data), now, json!(id)]).await?;
                    (id, version + 1)
                }
                None => {
                    let count = crate::sql::count(
                        ctx.tx,
                        "SELECT COUNT(*) FROM tool_items WHERE kind=?",
                        &[json!(kind)],
                    )
                    .await?;
                    if count >= MAX_ITEMS {
                        return Err(AppError::new(Code::RateLimit, "too many items"));
                    }
                    let id = new_id();
                    exec(ctx.tx, "INSERT INTO tool_items(id,kind,workspace_id,data_json,created_at,updated_at) VALUES(?,?,?,?,?,?)",
                        &[json!(id), json!(kind), json!(s.workspace_id), json!(data), now.clone(), now]).await?;
                    (id, 1)
                }
            };
            ctx.emit(
                "tools_data.changed",
                "tool_item",
                &id,
                version,
                s.workspace_id.as_deref(),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&id, version))
        }
        "tools_data.delete" => {
            let p: Id = params(p)?;
            exec(ctx.tx, "DELETE FROM tool_items WHERE id=?", &[json!(p.id)]).await?;
            ctx.emit("tools_data.changed", "tool_item", &p.id, 0, None, json!({}))
                .await?;
            Ok(ctx.ack(&p.id, 0))
        }
        _ => Err(AppError::new(
            Code::UnsupportedCapability,
            format!("unknown method {method}"),
        )),
    }
}
