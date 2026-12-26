//! Adapters besides Herdr: a file-inbox "standalone" target and a read-only tmux view.

use alena_application::runtime::*;
use alena_domain::{AppError, Code, Result, RuntimeState};
use async_trait::async_trait;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const AGENTS: &[&str] = &["claude", "codex", "opencode", "aider", "gemini"];

/// Prompts are handed over as files; progress comes back only through the run bridge.
pub struct Standalone {
    inbox: PathBuf,
}

#[async_trait]
impl RuntimeAdapter for Standalone {
    async fn probe(&self) -> Result<RuntimeInfo> {
        Ok(RuntimeInfo {
            version: "1".into(),
            protocol: 1,
            verified: true,
        })
    }

    async fn snapshot(&self) -> Result<Snapshot> {
        Ok(Snapshot {
            workspaces: vec![("inbox".into(), "Standalone inbox".into())],
            agents: vec![AgentObservation {
                external_workspace_id: "inbox".into(),
                pane_id: "inbox".into(),
                terminal_id: self.inbox.display().to_string(),
                agent: "standalone".into(),
                session_ref: None,
                name: Some("File inbox".into()),
                // It can always accept a file; this says nothing about an agent working.
                state: RuntimeState::Idle,
                cwd: Some(self.inbox.display().to_string()),
            }],
        })
    }

    async fn wait_for_change(&self, _: &[String]) -> Result<()> {
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok(())
    }

    async fn prompt(&self, _: &str, text: &str) -> Delivery {
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%3f");
        let made = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.inbox);
        let written = made.and_then(|_| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(self.inbox.join(format!("prompt-{stamp}.md")))
                .and_then(|mut f| f.write_all(text.as_bytes()))
        });
        match written {
            Ok(()) => Delivery::Sent,
            Err(e) => Delivery::NotSent(e.to_string()),
        }
    }

    async fn focus(&self, _: &str) -> Result<()> {
        Err(AppError::new(
            Code::UnsupportedCapability,
            "a file inbox has no window to focus",
        ))
    }
}

/// tmux exposes no agent state, so it is observed and focused, never typed into.
pub struct Tmux {
    socket: PathBuf,
}

const FORMAT: &str =
    "#{session_name}\t#{pane_id}\t#{pane_pid}\t#{pane_current_command}\t#{pane_current_path}";

/// Parse `list-panes -a -F FORMAT` output.
pub fn parse_panes(out: &str) -> Snapshot {
    let mut snapshot = Snapshot {
        workspaces: vec![],
        agents: vec![],
    };
    for line in out.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let [session, pane, pid, command, path] = f[..] else {
            continue;
        };
        if !snapshot.workspaces.iter().any(|(id, _)| id == session) {
            snapshot.workspaces.push((session.into(), session.into()));
        }
        if AGENTS.contains(&command) {
            snapshot.agents.push(AgentObservation {
                external_workspace_id: session.into(),
                pane_id: pane.into(),
                terminal_id: pid.into(),
                agent: command.into(),
                session_ref: None,
                name: None,
                state: RuntimeState::Unknown,
                cwd: Some(path.into()),
            });
        }
    }
    snapshot
}

impl Tmux {
    async fn run(&self, args: &[&str]) -> Result<String> {
        let offline = || AppError::new(Code::AdapterUnavailable, "tmux is unavailable");
        let run = tokio::process::Command::new("tmux")
            .arg("-S")
            .arg(&self.socket)
            .args(args)
            .kill_on_drop(true)
            .output();
        let out = tokio::time::timeout(Duration::from_secs(5), run)
            .await
            .map_err(|_| offline())?
            .map_err(|_| offline())?;
        if !out.status.success() {
            return Err(offline());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[async_trait]
impl RuntimeAdapter for Tmux {
    async fn probe(&self) -> Result<RuntimeInfo> {
        let version = self.run(&["display-message", "-p", "#{version}"]).await?;
        Ok(RuntimeInfo {
            version: version.trim().into(),
            protocol: 0,
            verified: false,
        })
    }

    async fn snapshot(&self) -> Result<Snapshot> {
        Ok(parse_panes(
            &self.run(&["list-panes", "-a", "-F", FORMAT]).await?,
        ))
    }

    async fn wait_for_change(&self, _: &[String]) -> Result<()> {
        tokio::time::sleep(Duration::from_secs(5)).await;
        Ok(())
    }

    async fn prompt(&self, _: &str, _: &str) -> Delivery {
        Delivery::NotSent("sending through tmux is not supported".into())
    }

    async fn focus(&self, pane_id: &str) -> Result<()> {
        self.run(&["select-pane", "-t", pane_id]).await.map(drop)
    }
}

/// Routes by kind: `standalone` and `tmux` here, everything else to `fallback`.
pub struct Adapters {
    pub fallback: Box<dyn AdapterFactory>,
}

impl AdapterFactory for Adapters {
    fn discover(&self) -> Vec<Endpoint> {
        self.fallback.discover()
    }

    fn create(&self, endpoint: &Endpoint) -> Result<Arc<dyn RuntimeAdapter>> {
        let path = PathBuf::from(&endpoint.endpoint);
        match endpoint.kind.as_str() {
            "standalone" | "tmux" if !path.is_absolute() => {
                Err(AppError::bad("endpoint must be an absolute path"))
            }
            "standalone" => Ok(Arc::new(Standalone { inbox: path })),
            "tmux" => Ok(Arc::new(Tmux { socket: path })),
            _ => self.fallback.create(endpoint),
        }
    }
}
