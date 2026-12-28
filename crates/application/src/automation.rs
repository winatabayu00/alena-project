//! Owner-defined rules: a small trigger list and a small action catalog. Anything that would
//! leave the app ends as a proposal the owner still has to confirm.

use crate::sql::{all, count, exec, one, Get};
use crate::{new_id, params, Actor, ActorKind, App, Ctx};
use alena_domain::{self as domain, AppError, Code, Result};
use chrono::Duration;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const TRIGGERS: &[&str] = &[
    "task.created",
    "review.submitted",
    "report.submitted",
    "approval.requested",
];

#[derive(Deserialize, Serialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    CreateTask {
        title: String,
    },
    CreateNote {
        title: String,
        body: String,
    },
    /// Records a proposal; sending still needs the owner.
    ProposeDispatch {
        target_session_id: String,
        prompt: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    id: Option<String>,
    name: String,
    workspace_id: String,
    trigger_event: String,
    action: Action,
    #[serde(default)]
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

fn check(rule: &Rule) -> Result<()> {
    if !TRIGGERS.contains(&rule.trigger_event.as_str()) {
        return Err(AppError::bad("unknown trigger"));
    }
    match &rule.action {
        Action::CreateTask { title } => domain::text("title", title, 200).map(drop),
        Action::CreateNote { title, body } => {
            domain::text("title", title, 200)?;
            domain::bounded("body", body, 4000).map(drop)
        }
        Action::ProposeDispatch { prompt, .. } => domain::text("prompt", prompt, 8000).map(drop),
    }
}

/// Events the rule would react to. Events written by automation itself are ignored (no loops).
async fn matches(
    ctx: &mut Ctx<'_>,
    workspace: &str,
    trigger: &str,
    after: i64,
) -> Result<Vec<Value>> {
    all(
        ctx.tx,
        "SELECT seq, entity_id, event_type FROM domain_events WHERE seq>? AND event_type=? AND workspace_id=? AND actor_id<>'automation' ORDER BY seq LIMIT 20",
        &[json!(after), json!(trigger), json!(workspace)],
    )
    .await
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "automation.list" => Ok(
            json!({ "items": all(ctx.tx, "SELECT * FROM automation_rules ORDER BY created_at", &[]).await?, "triggers": TRIGGERS }),
        ),
        "automation.save" => {
            let rule: Rule = params(p)?;
            crate::workspaces::active(ctx, &rule.workspace_id).await?;
            check(&rule)?;
            let id = rule.id.unwrap_or_else(new_id);
            let latest = count(
                ctx.tx,
                "SELECT COALESCE(MAX(seq),0) FROM domain_events",
                &[],
            )
            .await?;
            let now = ctx.stamp();
            exec(
                ctx.tx,
                "INSERT INTO automation_rules VALUES(?,?,?,?,?,?,?,NULL,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name, \
                 workspace_id=excluded.workspace_id, trigger_event=excluded.trigger_event, action_json=excluded.action_json, \
                 enabled=excluded.enabled, cursor=excluded.cursor, last_error=NULL, updated_at=excluded.updated_at",
                &[json!(id), json!(domain::text("name", &rule.name, 100)?), json!(rule.workspace_id), json!(rule.trigger_event),
                  json!(serde_json::to_string(&rule.action).unwrap_or_default()), json!(rule.enabled as i64), json!(latest), now.clone(), now],
            )
            .await?;
            ctx.emit(
                "automation.changed",
                "automation",
                &id,
                1,
                Some(&rule.workspace_id),
                json!({ "enabled": rule.enabled }),
            )
            .await?;
            Ok(ctx.ack(&id, 1))
        }
        "automation.delete" => {
            let p: Id = params(p)?;
            exec(
                ctx.tx,
                "DELETE FROM automation_rules WHERE id=?",
                &[json!(p.id)],
            )
            .await?;
            ctx.emit(
                "automation.changed",
                "automation",
                &p.id,
                0,
                None,
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&p.id, 0))
        }
        "automation.preview" => {
            // Dry run over the last 30 days: what would have fired, with nothing written.
            let p: Id = params(p)?;
            let rule = one(
                ctx.tx,
                "rule",
                "SELECT * FROM automation_rules WHERE id=?",
                &[json!(p.id)],
            )
            .await?;
            let since = domain::fmt_instant(ctx.now - Duration::days(30));
            let hits = all(ctx.tx, "SELECT seq, entity_id, occurred_at FROM domain_events WHERE event_type=? AND workspace_id=? AND occurred_at>=? AND actor_id<>'automation' ORDER BY seq DESC LIMIT 50",
                &[rule["trigger_event"].clone(), rule["workspace_id"].clone(), json!(since)]).await?;
            Ok(json!({ "would_fire": hits.len(), "events": hits, "action": rule["action"] }))
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}

async fn apply(ctx: &mut Ctx<'_>, workspace: &str, action: Action) -> Result<()> {
    match action {
        Action::CreateTask { title } => {
            Box::pin(crate::tasks::handle(
                ctx,
                "tasks.create",
                json!({ "workspace_id": workspace, "title": title }),
            ))
            .await?;
        }
        Action::CreateNote { title, body } => {
            Box::pin(crate::productivity::handle(
                ctx,
                "notes.save",
                json!({ "workspace_id": workspace, "title": title, "body": body }),
            ))
            .await?;
        }
        Action::ProposeDispatch {
            target_session_id,
            prompt,
        } => {
            // The proposal needs an open delegated task to attach to.
            let created = Box::pin(crate::tasks::handle(ctx, "tasks.create", json!({ "workspace_id": workspace, "title": domain::text("title", &prompt.chars().take(80).collect::<String>(), 200)?, "kind": "delegated" }))).await?;
            let id = new_id();
            let expires = domain::fmt_instant(ctx.now + Duration::hours(24));
            exec(ctx.tx, "INSERT INTO dispatch_proposals(id,task_id,agent_session_id,prompt,task_version,created_by,created_at,expires_at) VALUES(?,?,?,?,1,'automation',?,?)",
                &[json!(id), created["id"].clone(), json!(target_session_id), json!(prompt), ctx.stamp(), json!(expires)]).await?;
            ctx.emit(
                "proposal.created",
                "proposal",
                &id,
                1,
                Some(workspace),
                json!({}),
            )
            .await?;
        }
    }
    Ok(())
}

impl App {
    /// Called from the daemon tick. The cursor moves in the same transaction as the effects.
    pub(crate) async fn run_automation(&self) -> Result<()> {
        let pending = self
            .query("SELECT r.* FROM automation_rules r WHERE r.enabled=1 AND EXISTS(SELECT 1 FROM domain_events e WHERE e.seq>r.cursor AND e.event_type=r.trigger_event AND e.workspace_id=r.workspace_id AND e.actor_id<>'automation')", &[])
            .await?;
        let mut actor = Actor::owner(ActorKind::OwnerUi);
        actor.id = "automation".into();
        for rule in pending {
            let outcome: Result<()> = async {
                let mut tx = self.begin(&actor).await?;
                let mut ctx = tx.ctx();
                let hits = matches(
                    &mut ctx,
                    rule.s("workspace_id"),
                    rule.s("trigger_event"),
                    rule.i("cursor"),
                )
                .await?;
                let action: Action = serde_json::from_value(rule["action"].clone())
                    .map_err(|_| AppError::bad("stored action is invalid"))?;
                for _ in &hits {
                    apply(&mut ctx, rule.s("workspace_id"), action.clone()).await?;
                }
                if let Some(last) = hits.last() {
                    exec(
                        ctx.tx,
                        "UPDATE automation_rules SET cursor=? WHERE id=?",
                        &[json!(last.i("seq")), json!(rule.s("id"))],
                    )
                    .await?;
                }
                tx.commit().await
            }
            .await;
            if let Err(e) = outcome {
                // Nothing was saved and the rule is not to blame: the next tick tries again.
                if e.code == Code::DbUnavailable {
                    continue;
                }
                // A broken rule is switched off and shown, not retried every tick.
                let mut tx = self.begin(&actor).await?;
                let ctx = tx.ctx();
                exec(
                    ctx.tx,
                    "UPDATE automation_rules SET enabled=0, last_error=? WHERE id=?",
                    &[json!(e.message), json!(rule.s("id"))],
                )
                .await?;
                tx.commit().await?;
            }
        }
        Ok(())
    }
}
