//! Owner-imported files copied under the data directory (docs/09 §9.3). Agents cannot add them.

use crate::sql::{all, count, exec, one, Get};
use crate::{new_id, params, Ctx};
use alena_domain::{self as domain, AppError, Code, Result};
use alena_storage::io_err;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const MAX_FILE: u64 = 20 * 1024 * 1024;
const MAX_WORKSPACE: i64 = 500 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    report_id: Option<String>,
    message_id: Option<String>,
    path: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct List {
    report_id: Option<String>,
    message_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

fn media_type(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" | "diff" | "patch" => "text/plain",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

/// Open without following a symlink and check the same handle that is read.
fn read_source(path: &Path) -> Result<Vec<u8>> {
    if !path.is_absolute() {
        return Err(AppError::bad("path must be absolute"));
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| AppError::bad("file cannot be read (links are not followed)"))?;
    let meta = file.metadata().map_err(io_err)?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(AppError::bad("only regular files up to 20 MiB"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(io_err)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(AppError::bad("only regular files up to 20 MiB"));
    }
    Ok(bytes)
}

pub async fn handle(ctx: &mut Ctx<'_>, root: &Path, method: &str, p: Value) -> Result<Value> {
    let dir = root.join("attachments");
    match method {
        "attachments.list" => {
            let p: List = params(p)?;
            let mut items = all(ctx.tx, "SELECT * FROM attachments WHERE (?1 IS NULL OR report_id=?1) AND (?2 IS NULL OR message_id=?2) ORDER BY created_at LIMIT 200", &[json!(p.report_id), json!(p.message_id)]).await?;
            for item in &mut items {
                item["path"] = json!(dir.join(item.s("managed_rel_path")));
            }
            Ok(json!({ "items": items }))
        }
        "attachments.add" => {
            let p: Add = params(p)?;
            let workspace = match (&p.report_id, &p.message_id) {
                (Some(report), None) => one(ctx.tx, "report", "SELECT t.workspace_id FROM reports p JOIN task_runs r ON r.id=p.run_id JOIN tasks t ON t.id=r.task_id WHERE p.id=?", &[json!(report)]).await?,
                (None, Some(message)) => one(ctx.tx, "message", "SELECT c.workspace_id FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE m.id=?", &[json!(message)]).await?,
                _ => return Err(AppError::bad("give exactly one of report_id or message_id")),
            };
            let workspace = workspace.s("workspace_id").to_string();
            let source = Path::new(&p.path);
            let bytes = read_source(source)?;
            let used = count(
                ctx.tx,
                "SELECT COALESCE(SUM(byte_size),0) FROM attachments WHERE workspace_id=?",
                &[json!(workspace)],
            )
            .await?;
            if used + bytes.len() as i64 > MAX_WORKSPACE {
                return Err(AppError::new(
                    Code::RequiresUserAction,
                    "attachment space for this workspace is full",
                ));
            }
            let name = domain::text(
                "name",
                source
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file"),
                200,
            )?;
            let id = new_id();
            std::fs::create_dir_all(&dir).map_err(io_err)?;
            // The stored name is generated here; the source name never becomes a path.
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(dir.join(&id))
                .and_then(|mut f| f.write_all(&bytes))
                .map_err(io_err)?;
            let digest = hex::encode(Sha256::digest(&bytes));
            exec(
                ctx.tx,
                "INSERT INTO attachments VALUES(?,?,?,?,?,?,?,?,?,?)",
                &[
                    json!(id),
                    json!(workspace),
                    json!(p.report_id),
                    json!(p.message_id),
                    json!(id),
                    json!(digest),
                    json!(bytes.len()),
                    json!(media_type(&name)),
                    json!(name),
                    ctx.stamp(),
                ],
            )
            .await?;
            ctx.emit(
                "attachment.added",
                "attachment",
                &id,
                1,
                Some(&workspace),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&id, 1))
        }
        "attachments.delete" => {
            let p: Id = params(p)?;
            let item = one(
                ctx.tx,
                "attachment",
                "SELECT * FROM attachments WHERE id=?",
                &[json!(p.id)],
            )
            .await?;
            exec(ctx.tx, "DELETE FROM attachments WHERE id=?", &[json!(p.id)]).await?;
            // A leftover file is harmless; a row pointing at a removed file is not.
            let _ = std::fs::remove_file(dir.join(item.s("managed_rel_path")));
            ctx.emit(
                "attachment.removed",
                "attachment",
                &p.id,
                0,
                item.so("workspace_id"),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&p.id, 0))
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}
