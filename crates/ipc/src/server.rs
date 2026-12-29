use crate::{read_frame, socket_path};
use alena_application::{Actor, App};
use alena_domain::{AppError, Code};
use alena_protocol::*;
use serde_json::{json, Value};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Semaphore;

const MAX_CONNECTIONS: usize = 64;

/// Bind the private socket and serve until the future is dropped.
/// The caller must already hold the single-instance lock.
pub async fn serve(app: Arc<App>) -> std::io::Result<()> {
    let dir = app.data_dir.clone();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    let path = socket_path(&dir);
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let uid = std::fs::metadata(&path)?.uid();
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let (stream, _) = listener.accept().await?;
        // Only the owner of the socket may talk to it.
        if stream.peer_cred().map(|c| c.uid()).ok() != Some(uid) {
            continue;
        }
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = connection(app, stream).await {
                tracing::debug!(error = %e, "connection closed");
            }
            drop(slot);
        });
    }
}

async fn send(w: &mut OwnedWriteHalf, value: &impl serde::Serialize) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    tokio::time::timeout(Duration::from_secs(10), w.write_all(&line))
        .await
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?
}

fn reply(id: Value, result: Result<Value, AppError>) -> Response {
    let (result, error) = match result {
        Ok(v) => (Some(v), None),
        Err(e) => (
            None,
            Some(RpcError {
                code: e.code.rpc(),
                message: e.message,
                data: ErrorData {
                    error_code: e.code.as_str().into(),
                    retryable: matches!(e.code, Code::DbUnavailable | Code::RateLimit),
                    current_version: e.current_version,
                },
            }),
        ),
    };
    Response {
        jsonrpc: "2.0".into(),
        id,
        result,
        error,
    }
}

async fn connection(app: Arc<App>, stream: UnixStream) -> std::io::Result<()> {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut session: Option<(Actor, String)> = None;
    loop {
        // Only the handshake is timed: closing an idle client would fail its next call as "unknown".
        let frame = if session.is_some() {
            Ok(read_frame(&mut read, MAX_FRAME).await)
        } else {
            tokio::time::timeout(Duration::from_secs(10), read_frame(&mut read, MAX_FRAME)).await
        };
        let line = match frame {
            Ok(Ok(Some(line))) => line,
            Ok(Ok(None)) | Err(_) => return Ok(()),
            Ok(Err(e)) => {
                send(
                    &mut write,
                    &reply(Value::Null, Err(AppError::bad(e.to_string()))),
                )
                .await?;
                return Ok(());
            }
        };
        let request: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(_) => {
                send(
                    &mut write,
                    &reply(Value::Null, Err(AppError::bad("invalid request"))),
                )
                .await?;
                continue;
            }
        };
        let id = request.id.clone();
        if request.method == "session.hello" {
            let result = hello(&app, &request.params).await;
            let result = match result {
                Ok((actor, token, info)) => {
                    session = Some((actor, token));
                    Ok(info)
                }
                Err(e) => Err(e),
            };
            send(&mut write, &reply(id, result)).await?;
            continue;
        }
        let Some((_, token)) = &session else {
            let err = AppError::new(Code::AuthRequired, "send session.hello first");
            send(&mut write, &reply(id, Err(err))).await?;
            continue;
        };
        // Re-authenticate every request so revocation and expiry apply at once.
        let actor = match app.authenticate(token).await {
            Ok(a) => a,
            Err(e) => {
                send(&mut write, &reply(id, Err(e))).await?;
                return Ok(());
            }
        };
        if request.method == "events.subscribe" {
            return subscribe(&app, actor, request, write).await;
        }
        let result = app.execute(&actor, &request.method, request.params).await;
        send(&mut write, &reply(id, result)).await?;
    }
}

async fn hello(app: &App, params: &Value) -> Result<(Actor, String, Value), AppError> {
    let version = params["protocol_version"].as_str().unwrap_or_default();
    if !compatible(version) {
        return Err(AppError::new(
            Code::UnsupportedCapability,
            format!("unsupported protocol version; daemon speaks {PROTOCOL_VERSION}"),
        ));
    }
    let token = params["token"].as_str().unwrap_or_default().to_string();
    let actor = app.authenticate(&token).await?;
    let info = json!({
        "protocol_version": PROTOCOL_VERSION,
        "actor_id": actor.id,
        "actor_kind": actor.kind.as_str(),
        "run_id": actor.run_id,
        "workspaces": actor.workspaces,
        "event_epoch": app.epoch().await,
        "max_frame_bytes": MAX_FRAME,
        "daemon_version": env!("CARGO_PKG_VERSION"),
    });
    Ok((actor, token, info))
}

/// Dedicated event connection: replay from the cursor, then follow.
async fn subscribe(
    app: &App,
    actor: Actor,
    request: Request,
    mut write: OwnedWriteHalf,
) -> std::io::Result<()> {
    let epoch = app.epoch().await;
    let mut cursor = request.params["after_seq"].as_i64().unwrap_or(0);
    let mut live = app.events.subscribe();
    let start: Result<Value, AppError> = async {
        if request.params["epoch"].as_str().is_some_and(|e| e != epoch) {
            return Err(AppError::new(Code::ResyncRequired, "event epoch changed"));
        }
        app.execute(
            &actor,
            "events.list",
            json!({ "after_seq": cursor, "limit": 1 }),
        )
        .await?;
        Ok(json!({ "epoch": epoch, "after_seq": cursor }))
    }
    .await;
    let failed = start.is_err();
    send(&mut write, &reply(request.id, start)).await?;
    if failed {
        return Ok(());
    }
    loop {
        loop {
            let page = app
                .execute(
                    &actor,
                    "events.list",
                    json!({ "after_seq": cursor, "limit": 500 }),
                )
                .await;
            let Ok(page) = page else { return Ok(()) };
            let items = page["items"].as_array().cloned().unwrap_or_default();
            if items.is_empty() {
                break;
            }
            for mut event in items {
                cursor = event["seq"].as_i64().unwrap_or(cursor);
                event["epoch"] = json!(epoch);
                let note = Notification {
                    jsonrpc: "2.0".into(),
                    method: "event".into(),
                    params: event,
                };
                send(&mut write, &note).await?;
            }
        }
        // Wake on commit; the periodic tick notices restore and keeps dead peers out.
        let _ = tokio::time::timeout(Duration::from_secs(15), live.recv()).await;
        if app.epoch().await != epoch {
            return Ok(());
        }
        let beat = Notification {
            jsonrpc: "2.0".into(),
            method: "heartbeat".into(),
            params: json!({ "seq": cursor }),
        };
        send(&mut write, &beat).await?;
    }
}
