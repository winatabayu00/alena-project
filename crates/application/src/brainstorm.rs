//! The owner talks an idea through with a read-only agent in the project folder. It only
//! proposes; tasks are created by the owner's own `tasks.create`.

use crate::sql::Get;
use crate::{params, Actor, App};
use alena_domain::{AppError, Code, Result, TaskKind};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

const MAX_MESSAGE: usize = 8000;

#[async_trait]
pub trait Brainstormer: Send + Sync {
    /// One exchange. `session` continues an earlier one. Nothing in `folder` may be changed.
    async fn turn(
        &self,
        folder: &Path,
        session: Option<&str>,
        message: &str,
    ) -> Result<BrainstormTurn>;
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BrainstormTurn {
    pub session_id: String,
    pub reply: String,
    pub tasks: Vec<ProposedTask>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ProposedTask {
    pub title: String,
    pub description: String,
    pub kind: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    workspace_id: String,
    message: String,
    session_id: Option<String>,
}

/// Frees the project for the next turn when this one ends. A caller hanging up does not end it:
/// the turn runs on until it answers or times out.
struct Busy<'a>(&'a App, String);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if let Ok(mut busy) = self.0.brainstorming.lock() {
            busy.remove(&self.1);
        }
    }
}

/// The id goes onto a command line, so it must not be able to look like an option.
fn session_id(id: &str) -> bool {
    id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_hexdigit())
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

impl App {
    /// Runs outside any transaction: a turn can take minutes.
    pub(crate) async fn brainstorm(&self, actor: &Actor, p: Value) -> Result<Value> {
        let p: Turn = params(p)?;
        if p.message.trim().is_empty() || p.message.chars().count() > MAX_MESSAGE {
            return Err(AppError::bad("write a message of up to 8000 characters"));
        }
        if p.session_id.as_deref().is_some_and(|id| !session_id(id)) {
            return Err(AppError::bad("unknown conversation"));
        }
        let w = self
            .read_as(
                actor,
                "workspaces.get",
                json!({ "workspace_id": p.workspace_id }),
            )
            .await?;
        let folder = w
            .so("local_path")
            .filter(|f| Path::new(f).is_dir())
            .ok_or_else(|| AppError::bad("this workspace has no folder on this Mac"))?;
        // The message and whatever Claude reads go to Anthropic: only after the owner said so.
        let settings = self.read_as(actor, "settings.get", json!({})).await?;
        if settings["values"]["brainstorm_consent"] != json!(true) {
            return Err(AppError::new(
                Code::RequiresUserAction,
                "Allow Brainstorm to send to Anthropic first",
            ));
        }
        let claude = self.brainstormer.get().ok_or_else(|| {
            AppError::new(
                Code::UnsupportedCapability,
                "brainstorming is not available",
            )
        })?;
        let first = self
            .brainstorming
            .lock()
            .is_ok_and(|mut busy| busy.insert(p.workspace_id.clone()));
        if !first {
            return Err(AppError::new(
                Code::RateLimit,
                "still thinking about your last message",
            ));
        }
        let _busy = Busy(self, p.workspace_id);
        let mut turn = claude
            .turn(Path::new(folder), p.session_id.as_deref(), &p.message)
            .await?;
        turn.tasks
            .retain(|t| !t.title.trim().is_empty() && TaskKind::parse(&t.kind).is_ok());
        // `tasks.create` refuses longer titles and descriptions.
        for t in &mut turn.tasks {
            t.title = t.title.chars().take(200).collect();
            t.description = t.description.chars().take(16_000).collect();
        }
        Ok(json!(turn))
    }
}
