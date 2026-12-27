//! Deterministic daily summary (docs/07 §7.6). No model involved.

use crate::sql::{all, Get};
use crate::{params, Ctx};
use alena_domain::{self as domain, AppError, Code, Result};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Daily {
    workspace_id: Option<String>,
    local_date: String,
    timezone: String,
}

/// Stored text is data: keep it on one line and out of Markdown structure.
fn md(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace('<', "&lt;")
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    if method != "reports.daily" {
        return Err(AppError::new(Code::UnsupportedCapability, "unknown method"));
    }
    let p: Daily = params(p)?;
    if ctx.actor.workspaces.is_some() && p.workspace_id.is_none() {
        return Err(AppError::forbidden("workspace_id is required"));
    }
    if let Some(w) = &p.workspace_id {
        ctx.scope(w)?;
    }
    let tz = domain::timezone(&p.timezone)?;
    let day: NaiveDate = domain::date("local_date", &p.local_date)?
        .parse()
        .map_err(|_| AppError::bad("local_date"))?;
    let (start, end) = domain::day_bounds(day, tz);
    let range = [
        json!(domain::fmt_instant(start)),
        json!(domain::fmt_instant(end)),
        json!(p.workspace_id),
    ];
    let events = all(
        ctx.tx,
        "SELECT e.seq, e.event_type, e.entity_id, t.title, t.kind, w.name AS workspace FROM domain_events e \
         JOIN tasks t ON t.id=e.entity_id JOIN workspaces w ON w.id=t.workspace_id \
         WHERE e.event_type IN ('task.completed','task.reopened') AND e.occurred_at>=?1 AND e.occurred_at<?2 \
         AND (?3 IS NULL OR t.workspace_id=?3) ORDER BY e.seq",
        &range,
    )
    .await?;
    // The last event per task decides whether the completion still stands.
    let mut last = std::collections::BTreeMap::new();
    for e in &events {
        last.insert(e.s("entity_id").to_string(), e.clone());
    }
    let completed: Vec<Value> = last
        .values()
        .filter(|e| e.s("event_type") == "task.completed")
        .cloned()
        .collect();
    let reopened = events
        .iter()
        .filter(|e| e.s("event_type") == "task.reopened")
        .count();
    let open = all(
        ctx.tx,
        "SELECT t.id, t.title, t.status, t.priority, t.plan_date, t.due_date, t.waiting_reason, w.name AS workspace FROM tasks t \
         JOIN workspaces w ON w.id=t.workspace_id WHERE t.status NOT IN ('completed','cancelled') AND w.archived_at IS NULL \
         AND (?1 IS NULL OR t.workspace_id=?1) ORDER BY (t.plan_date IS NULL), t.plan_date, t.created_at LIMIT 500",
        &[json!(p.workspace_id)],
    )
    .await?;
    let decisions = all(
        ctx.tx,
        "SELECT d.decision, a.question, j.state AS delivery_state FROM approval_decisions d JOIN approval_requests a ON a.id=d.approval_id \
         JOIN task_runs r ON r.id=a.run_id JOIN tasks t ON t.id=r.task_id LEFT JOIN jobs j ON j.decision_id=d.id \
         WHERE d.decided_at>=?1 AND d.decided_at<?2 AND (?3 IS NULL OR t.workspace_id=?3) ORDER BY d.decided_at",
        &range,
    )
    .await?;
    let pending = all(
        ctx.tx,
        "SELECT a.id FROM approval_requests a JOIN task_runs r ON r.id=a.run_id JOIN tasks t ON t.id=r.task_id \
         WHERE a.status='pending' AND a.expires_at>?1 AND (?2 IS NULL OR t.workspace_id=?2)",
        &[ctx.stamp(), json!(p.workspace_id)],
    )
    .await?;
    let reports = all(
        ctx.tx,
        "SELECT p.id, p.kind, p.outcome, p.summary, p.evidence_json, p.limitations_json, t.title AS task_title FROM reports p \
         JOIN task_runs r ON r.id=p.run_id JOIN tasks t ON t.id=r.task_id WHERE p.submitted_at>=?1 AND p.submitted_at<?2 \
         AND (?3 IS NULL OR t.workspace_id=?3) ORDER BY p.submitted_at",
        &range,
    )
    .await?;
    let comments = all(
        ctx.tx,
        "SELECT c.id, c.author, c.body, c.created_at, t.title AS task_title FROM task_comments c JOIN tasks t ON t.id=c.task_id \
         WHERE c.created_at>=?1 AND c.created_at<?2 AND (?3 IS NULL OR t.workspace_id=?3) ORDER BY c.created_at LIMIT 500",
        &range,
    )
    .await?;
    let focus = all(
        ctx.tx,
        "SELECT COALESCE(SUM(f.accumulated_ms),0) AS ms FROM focus_sessions f LEFT JOIN tasks t ON t.id=f.task_id \
         WHERE f.state='ended' AND f.ended_at>=?1 AND f.ended_at<?2 AND (?3 IS NULL OR t.workspace_id=?3)",
        &range,
    )
    .await?;
    let focus_ms = focus.first().map(|f| f.i("ms")).unwrap_or(0);
    let mut limitations = vec![
        "Open items reflect the moment this report was made, not the end of that day".to_string(),
    ];
    if reports.iter().any(|r| {
        r["evidence"]["tests"]
            .as_array()
            .is_some_and(|t| !t.is_empty())
    }) {
        limitations.push(
            "Test results in agent reports are asserted by the agent, not verified".to_string(),
        );
    }

    let mut text = format!("# Daily report {} ({})\n", day, p.timezone);
    text.push_str(&format!("\n## Completed ({})\n", completed.len()));
    for t in &completed {
        text.push_str(&format!(
            "- {} — {} ({})\n",
            md(t.s("title")),
            md(t.s("workspace")),
            t.s("kind")
        ));
    }
    for (title, status) in [
        ("Blocked or waiting", "waiting"),
        ("Waiting for your review", "awaiting_review"),
    ] {
        let matching: Vec<&Value> = open.iter().filter(|t| t.s("status") == status).collect();
        text.push_str(&format!("\n## {title} ({})\n", matching.len()));
        for t in matching {
            let why = t
                .so("waiting_reason")
                .map_or(String::new(), |r| format!(" ({r})"));
            text.push_str(&format!(
                "- {} — {}{why}\n",
                md(t.s("title")),
                md(t.s("workspace"))
            ));
        }
    }
    text.push_str(&format!("\n## Open now ({})\n", open.len()));
    for t in &open {
        text.push_str(&format!(
            "- [{}] {} — {}\n",
            t.s("status"),
            md(t.s("title")),
            md(t.s("workspace"))
        ));
    }
    text.push_str(&format!(
        "\n## Decisions ({} today, {} pending)\n",
        decisions.len(),
        pending.len()
    ));
    for d in &decisions {
        text.push_str(&format!(
            "- {}: {} (delivery: {})\n",
            d.s("decision"),
            md(d.s("question")),
            d.so("delivery_state").unwrap_or("none")
        ));
    }
    text.push_str(&format!("\n## Agent reports ({})\n", reports.len()));
    for r in &reports {
        text.push_str(&format!(
            "- {} [{}/{}]: {}\n",
            md(r.s("task_title")),
            r.s("kind"),
            r.so("outcome").unwrap_or("-"),
            md(r.s("summary"))
        ));
        for test in r["evidence"]["tests"].as_array().into_iter().flatten() {
            text.push_str(&format!(
                "  - agent says test {}: {}\n",
                md(test["name"]
                    .as_str()
                    .or(test["command"].as_str())
                    .unwrap_or("?")),
                md(test["status"].as_str().unwrap_or("?"))
            ));
        }
        for limit in r["limitations"].as_array().into_iter().flatten() {
            text.push_str(&format!(
                "  - limitation: {}\n",
                md(limit.as_str().unwrap_or("?"))
            ));
        }
    }
    text.push_str(&format!("\n## Task comments ({})\n", comments.len()));
    for c in &comments {
        text.push_str(&format!(
            "- {}: {}\n",
            md(c.s("task_title")),
            md(c.s("body"))
        ));
    }
    if focus_ms > 0 {
        text.push_str(&format!(
            "\nFocus time (recorded sessions): {} min\n",
            focus_ms / 60_000
        ));
    }
    text.push_str("\n## Limitations\n");
    for l in &limitations {
        text.push_str(&format!("- {l}\n"));
    }

    Ok(json!({
        "local_date": day.to_string(), "timezone": p.timezone,
        "completed_count": completed.len(), "open_count_current": open.len(), "reopened_count": reopened,
        "completed": completed, "open": open, "decisions": decisions, "pending_decisions": pending.len(),
        "reports": reports, "comments": comments, "focus_ms": focus_ms, "limitations": limitations, "markdown": text,
    }))
}
