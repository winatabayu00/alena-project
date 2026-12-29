//! The phone listener (ADR-016): off unless the owner turns it on, bound only to this Mac's
//! Tailscale addresses, one request per connection. Tailscale encrypts; the application checks
//! the signature.

use crate::read_frame;
use alena_application::{phone, App};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

/// 30 seconds of speech as base64, and some room.
const MAX_REQUEST: usize = 2 * 1024 * 1024;
/// For one request or reply to cross a slow mobile network.
const TRANSFER: Duration = Duration::from_secs(25);
const MAX_CONNECTIONS: usize = 8;

/// Follows the setting and the interfaces, so turning it off or leaving the tailnet closes it.
pub async fn serve(app: Arc<App>) {
    let mut open: HashMap<Ipv4Addr, JoinHandle<()>> = HashMap::new();
    loop {
        let wanted = if app.phone_enabled().await {
            phone::addresses()
        } else {
            vec![]
        };
        open.retain(|ip, task| {
            let keep = wanted.contains(ip) && !task.is_finished();
            if !keep {
                task.abort();
            }
            keep
        });
        for ip in wanted {
            if open.contains_key(&ip) {
                continue;
            }
            match TcpListener::bind((ip, phone::PORT)).await {
                Ok(listener) => {
                    tracing::info!(%ip, "phone access is listening");
                    open.insert(
                        ip,
                        tokio::spawn(accept(app.clone(), listener, from_tailnet)),
                    );
                }
                Err(e) => tracing::warn!(%ip, error = %e, "phone listener did not start"),
            }
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

fn from_tailnet(peer: IpAddr) -> bool {
    matches!(peer, IpAddr::V4(ip) if phone::tailnet("utun", ip))
}

/// `allow` decides which peers are answered at all.
pub async fn accept(app: Arc<App>, listener: TcpListener, allow: fn(IpAddr) -> bool) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            return;
        };
        if !allow(peer.ip()) {
            continue;
        }
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let app = app.clone();
        tokio::spawn(async move {
            let (read, mut write) = stream.into_split();
            let mut read = BufReader::new(read);
            let frame = tokio::time::timeout(TRANSFER, read_frame(&mut read, MAX_REQUEST)).await;
            if let Ok(Ok(Some(line))) = frame {
                let reply: Value = match app.phone_request(&line).await {
                    Ok(result) => json!({ "result": result }),
                    Err(e) => json!({ "error": { "code": e.code.as_str(), "message": e.message } }),
                };
                let mut out = reply.to_string().into_bytes();
                out.push(b'\n');
                let _ = tokio::time::timeout(TRANSFER, write.write_all(&out)).await;
            }
            drop(slot);
        });
    }
}
