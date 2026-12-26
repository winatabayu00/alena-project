//! Herdr adapter. Speaks Herdr's own newline JSON over its Unix socket.
//! Verified against Herdr 0.9.5, protocol 22 (fixtures in tests/fixtures/herdr).

use alena_application::runtime::*;
use alena_domain::{AppError, Code, Result, RuntimeState};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

/// Protocols whose send semantics were observed. Others are read-only.
pub const VERIFIED_PROTOCOLS: &[i64] = &[22];
const MAX_LINE: u64 = 4 * 1024 * 1024;

pub struct HerdrAdapter {
    socket: PathBuf,
}

#[derive(Default)]
pub struct HerdrFactory {
    /// Overrides `~/.config/herdr` (tests).
    pub root: Option<PathBuf>,
}

impl HerdrFactory {
    fn root(&self) -> PathBuf {
        self.root.clone().unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/herdr")
        })
    }
}

impl AdapterFactory for HerdrFactory {
    fn discover(&self) -> Vec<Endpoint> {
        let root = self.root();
        let mut found = vec![("default".to_string(), root.join("herdr.sock"))];
        for entry in std::fs::read_dir(root.join("sessions"))
            .into_iter()
            .flatten()
            .flatten()
        {
            found.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.path().join("herdr.sock"),
            ));
        }
        found
            .into_iter()
            .filter(|(_, p)| check_socket(p).is_ok())
            .map(|(name, p)| Endpoint {
                kind: "herdr".into(),
                name,
                endpoint: p.display().to_string(),
            })
            .collect()
    }

    fn create(&self, endpoint: &Endpoint) -> Result<Arc<dyn RuntimeAdapter>> {
        if endpoint.kind != "herdr" {
            return Err(AppError::new(
                Code::UnsupportedCapability,
                "unknown runtime kind",
            ));
        }
        let socket = PathBuf::from(&endpoint.endpoint);
        if !socket.is_absolute() || !socket.extension().is_some_and(|e| e == "sock") {
            return Err(AppError::bad(
                "endpoint must be an absolute path to a Herdr socket",
            ));
        }
        Ok(Arc::new(HerdrAdapter { socket }))
    }
}

fn offline(what: impl std::fmt::Display) -> AppError {
    AppError::new(
        Code::AdapterUnavailable,
        format!("Herdr unavailable: {what}"),
    )
}

/// A real socket, owned by us, not reached through a symlink.
fn check_socket(path: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(path).map_err(offline)?;
    let home = std::fs::metadata(std::env::var_os("HOME").unwrap_or_default()).map_err(offline)?;
    if !meta.file_type().is_socket() || meta.uid() != home.uid() {
        return Err(offline("not a socket owned by this user"));
    }
    Ok(())
}

async fn line(reader: &mut BufReader<UnixStream>) -> std::io::Result<Option<Value>> {
    let mut buf = String::new();
    let n = (&mut *reader).take(MAX_LINE).read_line(&mut buf).await?;
    if n == 0 {
        return Ok(None);
    }
    serde_json::from_str(&buf)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

enum Failure {
    /// Nothing reached Herdr.
    Before(String),
    /// Herdr may have acted.
    After(String),
}

impl HerdrAdapter {
    async fn open(
        &self,
        method: &str,
        params: Value,
    ) -> std::result::Result<(BufReader<UnixStream>, Value), Failure> {
        check_socket(&self.socket).map_err(|e| Failure::Before(e.message))?;
        let stream =
            tokio::time::timeout(Duration::from_secs(3), UnixStream::connect(&self.socket))
                .await
                .map_err(|_| Failure::Before("connect timed out".into()))?
                .map_err(|e| Failure::Before(e.to_string()))?;
        let mut stream = BufReader::new(stream);
        let mut request = json!({ "id": "alena", "method": method, "params": params }).to_string();
        request.push('\n');
        stream
            .get_mut()
            .write_all(request.as_bytes())
            .await
            .map_err(|e| Failure::After(e.to_string()))?;
        let response = tokio::time::timeout(Duration::from_secs(10), line(&mut stream))
            .await
            .map_err(|_| Failure::After("response timed out".into()))?
            .map_err(|e| Failure::After(e.to_string()))?
            .ok_or_else(|| Failure::After("connection closed before a response".into()))?;
        Ok((stream, response))
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value> {
        match self.open(method, params).await {
            Ok((_, r)) if r.get("error").is_some() => {
                Err(offline(r["error"]["message"].as_str().unwrap_or("error")))
            }
            Ok((_, r)) => Ok(r["result"].clone()),
            Err(Failure::Before(m) | Failure::After(m)) => Err(offline(m)),
        }
    }
}

fn state(value: &str) -> RuntimeState {
    match value {
        "working" => RuntimeState::Working,
        "idle" => RuntimeState::Idle,
        "done" => RuntimeState::Done,
        "blocked" => RuntimeState::Blocked,
        _ => RuntimeState::Unknown,
    }
}

/// Parse a `session.snapshot` result.
pub fn parse_snapshot(result: &Value) -> Result<Snapshot> {
    let snapshot = &result["snapshot"];
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let (Some(workspaces), Some(agents), Some(panes)) = (
        snapshot["workspaces"].as_array(),
        snapshot["agents"].as_array(),
        snapshot["panes"].as_array(),
    ) else {
        return Err(AppError::new(
            Code::UnsupportedCapability,
            "unrecognized Herdr snapshot",
        ));
    };
    Ok(Snapshot {
        workspaces: workspaces
            .iter()
            .map(|w| (text(&w["workspace_id"]), text(&w["label"])))
            .collect(),
        agents: agents
            .iter()
            .filter(|a| a["pane_id"].is_string() && a["agent"].is_string())
            .map(|a| {
                let pane = panes.iter().find(|p| p["pane_id"] == a["pane_id"]);
                AgentObservation {
                    external_workspace_id: text(&a["workspace_id"]),
                    pane_id: text(&a["pane_id"]),
                    terminal_id: text(&a["terminal_id"]),
                    agent: text(&a["agent"]),
                    session_ref: a["agent_session"]["value"]
                        .as_str()
                        .or_else(|| pane.and_then(|p| p["agent_session"]["value"].as_str()))
                        .map(str::to_string),
                    name: a["name"].as_str().map(str::to_string),
                    state: state(a["agent_status"].as_str().unwrap_or_default()),
                    cwd: a["cwd"].as_str().map(str::to_string),
                }
            })
            .collect(),
    })
}

#[async_trait]
impl RuntimeAdapter for HerdrAdapter {
    async fn probe(&self) -> Result<RuntimeInfo> {
        let pong = self.call("ping", json!({})).await?;
        if pong["type"] != "pong" {
            return Err(AppError::new(
                Code::UnsupportedCapability,
                "unrecognized Herdr ping",
            ));
        }
        let protocol = pong["protocol"].as_i64().unwrap_or(0);
        Ok(RuntimeInfo {
            version: pong["version"].as_str().unwrap_or_default().into(),
            protocol,
            verified: VERIFIED_PROTOCOLS.contains(&protocol),
        })
    }

    async fn snapshot(&self) -> Result<Snapshot> {
        parse_snapshot(&self.call("session.snapshot", json!({})).await?)
    }

    async fn wait_for_change(&self, panes: &[String]) -> Result<()> {
        let mut subscriptions: Vec<Value> = [
            "workspace.created",
            "workspace.closed",
            "workspace.renamed",
            "pane.created",
            "pane.closed",
            "pane.agent_detected",
        ]
        .iter()
        .map(|t| json!({ "type": t }))
        .collect();
        subscriptions.extend(
            panes
                .iter()
                .map(|p| json!({ "type": "pane.agent_status_changed", "pane_id": p })),
        );
        let (mut stream, ack) = self
            .open(
                "events.subscribe",
                json!({ "subscriptions": subscriptions }),
            )
            .await
            .map_err(|e| match e {
                Failure::Before(m) | Failure::After(m) => offline(m),
            })?;
        if ack["result"]["type"] != "subscription_started" {
            return Err(offline("subscription refused"));
        }
        // Any line (event or events_lost) only means: read the snapshot again.
        match line(&mut stream).await {
            Ok(Some(_)) => {
                // Coalesce bursts before re-reading.
                tokio::time::sleep(Duration::from_millis(200)).await;
                Ok(())
            }
            Ok(None) => Err(offline("event stream closed")),
            Err(e) => Err(offline(e)),
        }
    }

    async fn prompt(&self, pane_id: &str, text: &str) -> Delivery {
        match self
            .open("agent.prompt", json!({ "target": pane_id, "text": text }))
            .await
        {
            Ok((_, r)) => match r.get("error") {
                // An explicit refusal such as agent_blocked proves nothing was typed.
                Some(e) => Delivery::NotSent(e["message"].as_str().unwrap_or("refused").into()),
                None => Delivery::Sent,
            },
            Err(Failure::Before(m)) => Delivery::NotSent(m),
            Err(Failure::After(m)) => Delivery::Unknown(m),
        }
    }

    async fn open_project(&self, path: &str, label: &str, mcp_config: &str) -> Result<String> {
        let out = self
            .call(
                "workspace.create",
                json!({ "cwd": path, "label": label, "focus": true }),
            )
            .await?;
        let (Some(workspace), Some(pane)) = (
            out["workspace"]["workspace_id"].as_str(),
            out["root_pane"]["pane_id"].as_str(),
        ) else {
            return Err(offline("workspace.create returned no pane"));
        };
        // Typed into the new shell; Claude's own trust prompt stays with the owner.
        let command = format!(
            "claude --mcp-config '{}'",
            mcp_config.replace('\'', r"'\''")
        );
        self.call(
            "pane.send_input",
            json!({ "pane_id": pane, "text": command, "keys": ["enter"] }),
        )
        .await?;
        Ok(workspace.to_string())
    }

    async fn screen(&self, pane_id: &str) -> Result<String> {
        let out = self
            .call(
                "pane.read",
                json!({ "pane_id": pane_id, "source": "recent_unwrapped", "lines": 60 }),
            )
            .await?;
        out["read"]["text"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| offline("pane.read returned no text"))
    }

    async fn focus(&self, pane_id: &str) -> Result<()> {
        self.call("agent.focus", json!({ "target": pane_id }))
            .await
            .map(|_| ())
    }
}
