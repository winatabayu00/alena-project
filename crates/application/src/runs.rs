//! Assignment, durable dispatch, structured reports and review (docs/04 §4.3, docs/06 §6.3–6.4).

use crate::auth::new_secret;
use crate::provider::ProviderError;
use crate::runtime::{self, Delivery};
use crate::sql::{all, count, exec, one, opt, Get};
use crate::{digest, new_id, params, tasks, ActorKind, App, Ctx};
use alena_domain::{
    self as domain, fmt_instant, AppError, Code, Outcome, ReportKind, Result, TaskEvent, TaskKind,
    WaitingReason,
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

const ACTIVE: &str = "('assigned','running','blocked')";
/// How long an enrolled run credential lasts.
const GRANT_HOURS: i64 = 24;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Propose {
    task_id: String,
    target_session_id: String,
    prompt: String,
    expected_version: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    task_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dispatch {
    task_id: String,
    target_session_id: String,
    prompt: String,
    expected_version: i64,
    /// The exact fingerprint the owner saw in the preview.
    target_fingerprint: String,
    owner_confirmation: String,
    #[serde(default = "yes")]
    enroll: bool,
    proposal_id: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunId {
    run_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunList {
    task_id: Option<String>,
    workspace_id: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    run_id: String,
    expected_version: i64,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reconcile {
    run_id: String,
    /// "sent" or "lost"
    outcome: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    run_id: String,
    seq: i64,
    kind: String,
    outcome: Option<String>,
    summary: String,
    #[serde(default)]
    evidence: Value,
    #[serde(default)]
    limitations: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportId {
    report_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    task_id: String,
    run_id: String,
    report_id: String,
    decision: String,
    notes: Option<String>,
    override_reason: Option<String>,
    expected_version: i64,
}

async fn run_row(ctx: &mut Ctx<'_>, id: &str) -> Result<(Value, Value)> {
    if ctx.actor.run_id.as_deref().is_some_and(|r| r != id) {
        return Err(AppError::forbidden(
            "This credential is bound to another run",
        ));
    }
    let run = one(
        ctx.tx,
        "run",
        "SELECT * FROM task_runs WHERE id=?",
        &[json!(id)],
    )
    .await?;
    let task = tasks::find(ctx, run.s("task_id")).await?;
    Ok((run, task))
}

async fn set_run(
    ctx: &mut Ctx<'_>,
    run: &Value,
    state: &str,
    failure: Option<&str>,
    seq: Option<i64>,
    workspace: &str,
) -> Result<i64> {
    let version = run.i("version") + 1;
    let now = ctx.stamp();
    let ended = !matches!(state, "assigned" | "running" | "blocked");
    exec(
        ctx.tx,
        "UPDATE task_runs SET state=?, failure_reason=COALESCE(?,failure_reason), latest_report_seq=COALESCE(?,latest_report_seq), \
         started_at=CASE WHEN ?='running' THEN COALESCE(started_at,?) ELSE started_at END, ended_at=?, version=?, updated_at=? WHERE id=?",
        &[
            json!(state), json!(failure), json!(seq), json!(state), now.clone(),
            json!(ended.then(|| now.clone())), json!(version), now.clone(), json!(run.s("id")),
        ],
    )
    .await?;
    if ended {
        exec(
            ctx.tx,
            "UPDATE agent_grants SET revoked_at=? WHERE run_id=? AND revoked_at IS NULL",
            &[now, json!(run.s("id"))],
        )
        .await?;
        crate::approvals::close_for_run(ctx, run.s("id")).await?;
    }
    ctx.emit(
        "run.changed",
        "run",
        run.s("id"),
        version,
        Some(workspace),
        json!({ "state": state, "task_id": run.s("task_id") }),
    )
    .await?;
    Ok(version)
}

/// Owner cancellation: stop local jobs only; never touch the external process.
pub async fn cancel_for_task(ctx: &mut Ctx<'_>, task_id: &str) -> Result<()> {
    let runs = all(ctx.tx, &format!("SELECT r.*, t.workspace_id FROM task_runs r JOIN tasks t ON t.id=r.task_id WHERE r.task_id=? AND r.state IN {ACTIVE}"), &[json!(task_id)]).await?;
    for run in runs {
        cancel_jobs(ctx, run.s("id")).await?;
        set_run(ctx, &run, "cancelled", None, None, run.s("workspace_id")).await?;
    }
    Ok(())
}

async fn cancel_jobs(ctx: &mut Ctx<'_>, run_id: &str) -> Result<()> {
    exec(ctx.tx, "UPDATE jobs SET state='cancelled', payload_json='{}', updated_at=? WHERE run_id=? AND state='queued'", &[ctx.stamp(), json!(run_id)]).await?;
    Ok(())
}

fn prompt_text(value: &str) -> Result<String> {
    domain::text("prompt", value, 16_000)
}

/// What Alena adds under the owner's prompt, so the run can report back.
fn report_instructions(run_id: &str, task_id: &str) -> String {
    let cli = crate::auth::shell_quote(&crate::auth::cli_path());
    format!(
        "\n\n---\nAlena run {run_id} (task {task_id}). Report with:\n  {cli} agent report --run {run_id} --seq 1 --kind progress --summary \"...\"\n\
         Finish with --kind completion --outcome success|partial|failure|unknown. \n\
         Need the owner to decide? Write FILE as JSON: {{\"external_request_id\":\"q1\",\"kind\":\"permission\" or \"choice\",\"question\":\"...\",\
         \"action_details\":{{\"command\":\"the exact action\"}},\"options\":[{{\"id\":\"yes\",\"label\":\"Yes\",\"meaning\":\"what it allows\"}}]}}\n\
         then run `{cli} agent request --run {run_id} --request-file FILE` and poll `{cli} agent decision --run {run_id} --request APPROVAL_ID` \
         until it returns a decision. No decision, or an expired request, means do not do it.\n\
         A report never completes the task; the owner reviews it."
    )
}

/// A chat takes a task: the same run, report and review as a dispatched agent. The chat stands in
/// as an agent session under a connection no runtime watches. Returns what to add to the message.
pub(crate) async fn assign_chat(
    app: &App,
    ctx: &mut Ctx<'_>,
    chat: &str,
    workspace: &str,
    task_id: &str,
    expected_version: i64,
) -> Result<String> {
    let task = tasks::find(ctx, task_id).await?;
    if task.i("version") != expected_version {
        return Err(AppError::conflict(task.i("version")));
    }
    if TaskKind::parse(task.s("kind"))? != TaskKind::Delegated
        || task.s("workspace_id") != workspace
    {
        return Err(AppError::transition(
            "Only this project's delegated tasks can be sent to its chat",
        ));
    }
    let busy = count(ctx.tx, &format!("SELECT COUNT(*) FROM task_runs WHERE (task_id=? OR agent_session_id=?) AND state IN {ACTIVE}"),
        &[json!(task_id), json!(chat)]).await?;
    if busy > 0 {
        return Err(AppError::transition(
            "The task or the chat already has an active run",
        ));
    }
    let now = ctx.stamp();
    exec(
        ctx.tx,
        "INSERT OR IGNORE INTO runtime_connections(id,kind,name,endpoint_ref,generation,status,created_at,updated_at) \
         VALUES('alena-chat','alena','Alena','','alena-chat','online',?,?)",
        &[now.clone(), now.clone()],
    )
    .await?;
    exec(
        ctx.tx,
        "INSERT OR IGNORE INTO agent_sessions(id,connection_id,external_session_id,external_pane_id,occupant_key,\
         connection_generation,provider,display_name,observed_state,observed_at,created_at,updated_at) \
         VALUES(?,'alena-chat','chat',?,?,'alena-chat','claude','Alena chat','idle',?,?,?)",
        &[json!(chat), json!(chat), json!(chat), now.clone(), now.clone(), now.clone()],
    )
    .await?;
    let run_id = new_id();
    exec(
        ctx.tx,
        "INSERT INTO task_runs(id,task_id,agent_session_id,target_fingerprint,state,created_at,updated_at) VALUES(?,?,?,'chat','assigned',?,?)",
        &[json!(run_id), json!(task_id), json!(chat), now.clone(), now],
    )
    .await?;
    tasks::apply(ctx, &task, TaskEvent::Dispatch, json!({ "run_id": run_id })).await?;
    enroll(app, ctx, &run_id).await?;
    ctx.emit(
        "run.changed",
        "run",
        &run_id,
        1,
        Some(workspace),
        json!({ "state": "assigned", "task_id": task_id }),
    )
    .await?;
    let cli = crate::auth::shell_quote(&crate::auth::cli_path());
    Ok(format!(
        "\n\n---\nAlena run {run_id} (task {task_id}). Report with:\n  {cli} agent report --run {run_id} --seq 1 --kind progress --summary \"...\"\n\
         Finish with --kind completion --outcome success|partial|failure|unknown.\n\
         A report never completes the task; the owner reviews it."
    ))
}

/// The credential goes to a private file, never into a prompt, argv or log.
async fn enroll(app: &App, ctx: &mut Ctx<'_>, run_id: &str) -> Result<String> {
    let secret = new_secret()?;
    exec(
        ctx.tx,
        "UPDATE agent_grants SET revoked_at=? WHERE run_id=? AND revoked_at IS NULL",
        &[ctx.stamp(), json!(run_id)],
    )
    .await?;
    exec(
        ctx.tx,
        "INSERT INTO agent_grants(id,run_id,token_hash,scopes_json,expires_at,created_at) VALUES(?,?,?,?,?,?)",
        &[
            json!(new_id()), json!(run_id), json!(digest(&secret)),
            json!(r#"["run:report","approval:request"]"#),
            json!(fmt_instant(ctx.now + Duration::hours(GRANT_HOURS))), ctx.stamp(),
        ],
    )
    .await?;
    crate::auth::write_grant_file(&app.data_dir, &format!("{run_id}.token"), &secret)
}

async fn check_target(
    ctx: &mut Ctx<'_>,
    task: &Value,
    expected: i64,
    target: &str,
) -> Result<Value> {
    if task.i("version") != expected {
        return Err(AppError::conflict(task.i("version")));
    }
    if TaskKind::parse(task.s("kind"))? != TaskKind::Delegated {
        return Err(AppError::transition(
            "Only delegated tasks can be dispatched",
        ));
    }
    let session = runtime::session(ctx, target).await?;
    if session.so("ended_at").is_some() || session["fresh"] != json!(true) {
        return Err(AppError::new(
            Code::TargetStale,
            "Target agent is gone or its state is stale",
        ));
    }
    if !matches!(session.s("observed_state"), "idle" | "done") {
        return Err(AppError::new(
            Code::TargetStale,
            format!(
                "Target agent is {}; it must be idle",
                session.s("observed_state")
            ),
        ));
    }
    Ok(session)
}

async fn dispatch_cmd(app: &App, ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Dispatch = params(p)?;
    if p.owner_confirmation.trim().is_empty() {
        return Err(AppError::new(
            Code::RequiresUserAction,
            "Owner confirmation is required",
        ));
    }
    let task = tasks::find(ctx, &p.task_id).await?;
    let session = check_target(ctx, &task, p.expected_version, &p.target_session_id).await?;
    let fingerprint = runtime::target_fingerprint(&session);
    if fingerprint != p.target_fingerprint {
        return Err(AppError::new(
            Code::TargetStale,
            "The target changed since the preview",
        ));
    }
    let prompt = prompt_text(&p.prompt)?;
    let run_id = new_id();
    let job_id = new_id();
    let now = ctx.stamp();
    let busy = count(ctx.tx, &format!("SELECT COUNT(*) FROM task_runs WHERE (task_id=? OR agent_session_id=?) AND state IN {ACTIVE}"),
        &[json!(p.task_id), json!(p.target_session_id)]).await?;
    if busy > 0 {
        return Err(AppError::transition(
            "The task or the agent already has an active run",
        ));
    }
    exec(
        ctx.tx,
        "INSERT INTO task_runs(id,task_id,agent_session_id,target_fingerprint,state,created_at,updated_at) VALUES(?,?,?,?,'assigned',?,?)",
        &[json!(run_id), json!(p.task_id), json!(p.target_session_id), json!(fingerprint), now.clone(), now.clone()],
    )
    .await?;
    let version =
        tasks::apply(ctx, &task, TaskEvent::Dispatch, json!({ "run_id": run_id })).await?;
    let mut text = prompt;
    if p.enroll {
        enroll(app, ctx, &run_id).await?;
        text.push_str(&report_instructions(&run_id, &p.task_id));
    }
    exec(
        ctx.tx,
        "INSERT INTO jobs(id,kind,run_id,dedupe_key,target_fingerprint,payload_json,state,created_at,updated_at) VALUES(?,'dispatch',?,?,?,?,'queued',?,?)",
        &[json!(job_id), json!(run_id), json!(format!("dispatch:{run_id}")), json!(fingerprint), json!(json!({ "prompt": text }).to_string()), now.clone(), now.clone()],
    )
    .await?;
    if let Some(pid) = p.proposal_id {
        exec(
            ctx.tx,
            "UPDATE dispatch_proposals SET used_at=? WHERE id=? AND task_id=?",
            &[now, json!(pid), json!(p.task_id)],
        )
        .await?;
    }
    ctx.emit(
        "run.changed",
        "run",
        &run_id,
        1,
        task.so("workspace_id"),
        json!({ "state": "assigned", "task_id": p.task_id }),
    )
    .await?;
    let mut out = ctx.ack(&run_id, 1);
    out["run_id"] = json!(run_id);
    out["job_id"] = json!(job_id);
    out["delivery_state"] = json!("queued");
    out["task_status"] = json!("waiting");
    out["task_version"] = json!(version);
    Ok(out)
}

/// Evidence is agent-asserted. Reject anything that could later be used as a path or link attack.
fn check_evidence(v: &Value) -> Result<String> {
    let v = if v.is_null() { &json!({}) } else { v };
    let text = v.to_string();
    if !v.is_object() || text.len() > 32_000 {
        return Err(AppError::bad("evidence must be an object under 32 KB"));
    }
    for p in v["changed_paths"].as_array().into_iter().flatten() {
        let ok = p.as_str().is_some_and(|p| {
            !p.starts_with('/') && !p.split('/').any(|s| s == "..") && p.len() < 500
        });
        if !ok {
            return Err(AppError::bad(
                "changed_paths must be relative paths inside the project",
            ));
        }
    }
    if let Some(url) = v["pr_url"].as_str() {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(AppError::bad("pr_url must be http(s)"));
        }
    }
    Ok(text)
}

async fn report(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Report = params(p)?;
    if ctx.actor.kind != ActorKind::AgentBridge {
        return Err(AppError::forbidden("Only an enrolled agent may report"));
    }
    let (run, task) = run_row(ctx, &p.run_id).await?;
    let kind = ReportKind::parse(&p.kind)?;
    let outcome = p.outcome.as_deref().map(Outcome::parse).transpose()?;
    if kind == ReportKind::Completion && outcome.is_none() {
        return Err(AppError::bad("completion requires an outcome"));
    }
    if p.seq < 1 || p.limitations.len() > 20 {
        return Err(AppError::bad("invalid seq or too many limitations"));
    }
    let summary = domain::text("summary", &p.summary, 16_000)?;
    let limitations: Vec<String> = p
        .limitations
        .iter()
        .map(|l| domain::bounded("limitation", l, 500))
        .collect::<Result<_>>()?;
    let evidence = check_evidence(&p.evidence)?;
    let content = digest(
        &json!([
            kind.as_str(),
            outcome.map(Outcome::as_str),
            summary,
            evidence,
            limitations
        ])
        .to_string(),
    );
    if let Some(prior) = opt(
        ctx.tx,
        "SELECT * FROM reports WHERE run_id=? AND seq=?",
        &[json!(p.run_id), json!(p.seq)],
    )
    .await?
    {
        return if prior.s("content_digest") == content {
            Ok(
                json!({ "report_id": prior.s("id"), "run_id": p.run_id, "task_status": task.s("status"), "event_seq": 0 }),
            )
        } else {
            Err(AppError::new(
                Code::IdempotencyConflict,
                "A different report already uses this seq",
            ))
        };
    }
    if !matches!(run.s("state"), "assigned" | "running" | "blocked") {
        return Err(AppError::transition(
            "This run has ended; late reports are not applied",
        ));
    }
    if p.seq <= run.i("latest_report_seq") {
        return Err(AppError::transition(
            "Report seq is older than the latest report",
        ));
    }
    let report_id = new_id();
    exec(
        ctx.tx,
        "INSERT INTO reports(id,run_id,seq,kind,outcome,summary,evidence_json,limitations_json,content_digest,submitted_by,submitted_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
        &[
            json!(report_id), json!(p.run_id), json!(p.seq), json!(kind.as_str()), json!(outcome.map(Outcome::as_str)),
            json!(summary), json!(evidence), json!(json!(limitations).to_string()), json!(content), json!(ctx.actor.id), ctx.stamp(),
        ],
    )
    .await?;
    let workspace = task.s("workspace_id").to_string();
    let pending = count(
        ctx.tx,
        "SELECT COUNT(*) FROM approval_requests WHERE run_id=? AND status='pending'",
        &[json!(p.run_id)],
    )
    .await?;
    let waiting = task.s("status") == "waiting";
    let (run_state, event, failure) = match (kind, outcome) {
        (ReportKind::Progress, _) if pending > 0 => ("blocked", None, None),
        (ReportKind::Progress, _) => (
            "running",
            // The owner's pause outlasts whatever the agent says.
            ((waiting && task.s("waiting_reason") != "paused") || task.s("status") == "todo")
                .then_some(TaskEvent::RunStarted),
            None,
        ),
        (ReportKind::Block, _) => (
            "blocked",
            Some(TaskEvent::Block(WaitingReason::AgentBlocked)),
            None,
        ),
        (ReportKind::Completion, Some(Outcome::Success)) => {
            if pending > 0 {
                return Err(AppError::transition(
                    "A decision is still pending for this run",
                ));
            }
            ("reported", Some(TaskEvent::CompletionReported), None)
        }
        (ReportKind::Completion | ReportKind::Failure, o) => (
            "failed",
            Some(TaskEvent::RunLost),
            Some(o.map_or("failure", Outcome::as_str)),
        ),
    };
    if let Some(event) = event {
        tasks::apply(
            ctx,
            &task,
            event,
            json!({ "run_id": p.run_id, "report_id": report_id }),
        )
        .await?;
    }
    set_run(ctx, &run, run_state, failure, Some(p.seq), &workspace).await?;
    // Any new report shows the agent saw the answers it was given.
    exec(
        ctx.tx,
        "UPDATE approval_requests SET resolution='observed' WHERE run_id=? AND status='decided'",
        &[json!(p.run_id)],
    )
    .await?;
    ctx.emit(
        "report.submitted",
        "report",
        &report_id,
        1,
        Some(&workspace),
        json!({ "run_id": p.run_id, "kind": kind.as_str(), "task_id": task.s("id") }),
    )
    .await?;
    let status = tasks::find(ctx, task.s("id")).await?;
    Ok(
        json!({ "report_id": report_id, "run_id": p.run_id, "task_status": status.s("status"), "event_seq": ctx.ack("", 0)["event_seq"] }),
    )
}

async fn review(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Review = params(p)?;
    let (run, task) = run_row(ctx, &p.run_id).await?;
    if task.s("id") != p.task_id {
        return Err(AppError::bad("run does not belong to this task"));
    }
    if task.i("version") != p.expected_version {
        return Err(AppError::conflict(task.i("version")));
    }
    let report = one(
        ctx.tx,
        "report",
        "SELECT * FROM reports WHERE id=? AND run_id=? AND kind='completion'",
        &[json!(p.report_id), json!(p.run_id)],
    )
    .await?;
    if run.s("state") != "reported" || report.i("seq") != run.i("latest_report_seq") {
        return Err(AppError::transition(
            "Only the current completion report can be reviewed",
        ));
    }
    let notes = p
        .notes
        .as_deref()
        .map(|n| domain::bounded("notes", n, 4000))
        .transpose()?;
    let reason = p
        .override_reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    let event = match p.decision.as_str() {
        "accept" => {
            let tests = report["evidence"]["tests"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let unverified = tests.is_empty()
                || tests.iter().any(|t| t["status"] != "passed")
                || report["limitations"]
                    .as_array()
                    .is_some_and(|l| !l.is_empty());
            let open = count(
                ctx.tx,
                "SELECT COUNT(*) FROM subtasks WHERE task_id=? AND required=1 AND checked=0",
                &[json!(p.task_id)],
            )
            .await?;
            if (unverified || open > 0) && reason.is_none() {
                return Err(AppError::new(
                    Code::RequiresUserAction,
                    "Evidence is incomplete or has limitations; give an override reason to accept",
                ));
            }
            TaskEvent::ReviewAccept
        }
        "revise" => TaskEvent::ReviewRevise,
        _ => return Err(AppError::bad("decision must be accept or revise")),
    };
    exec(
        ctx.tx,
        "INSERT INTO review_records VALUES(?,?,?,?,?,?,?,?,?)",
        &[
            json!(new_id()),
            json!(p.task_id),
            json!(p.run_id),
            json!(p.report_id),
            json!(p.decision),
            json!(notes),
            json!(reason
                .map(|r| domain::bounded("override_reason", r, 1000))
                .transpose()?),
            json!(ctx.actor.id),
            ctx.stamp(),
        ],
    )
    .await?;
    ctx.emit(
        "review.submitted",
        "task",
        &p.task_id,
        task.i("version"),
        task.so("workspace_id"),
        json!({ "decision": p.decision, "run_id": p.run_id }),
    )
    .await?;
    let version = tasks::apply(ctx, &task, event, json!({ "run_id": p.run_id })).await?;
    let mut out = ctx.ack(&p.task_id, version);
    out["status"] = json!(if event == TaskEvent::ReviewAccept {
        "completed"
    } else {
        "todo"
    });
    Ok(out)
}

pub async fn handle(app: &App, ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "runs.propose_dispatch" => {
            let p: Propose = params(p)?;
            let task = tasks::find(ctx, &p.task_id).await?;
            check_target(ctx, &task, p.expected_version, &p.target_session_id).await?;
            let id = new_id();
            let expires = fmt_instant(ctx.now + Duration::minutes(30));
            exec(
                ctx.tx,
                "INSERT INTO dispatch_proposals VALUES(?,?,?,?,?,?,?,?,NULL)",
                &[
                    json!(id),
                    json!(p.task_id),
                    json!(p.target_session_id),
                    json!(prompt_text(&p.prompt)?),
                    json!(p.expected_version),
                    json!(ctx.actor.id),
                    ctx.stamp(),
                    json!(expires),
                ],
            )
            .await?;
            ctx.emit(
                "proposal.created",
                "proposal",
                &id,
                1,
                task.so("workspace_id"),
                json!({ "task_id": p.task_id }),
            )
            .await?;
            Ok(
                json!({ "proposal_id": id, "state": "requires_owner_confirmation", "target_session_id": p.target_session_id, "expires_at": expires }),
            )
        }
        "runs.proposals.list" => Ok(json!({ "items": all(
            ctx.tx,
            "SELECT p.*, t.title AS task_title FROM dispatch_proposals p JOIN tasks t ON t.id=p.task_id WHERE p.used_at IS NULL AND p.expires_at>? ORDER BY p.created_at DESC",
            &[ctx.stamp()],
        ).await? })),
        "runs.dispatch" => dispatch_cmd(app, ctx, p).await,
        "runs.enroll" => {
            let p: RunId = params(p)?;
            let (run, task) = run_row(ctx, &p.run_id).await?;
            if !matches!(run.s("state"), "assigned" | "running" | "blocked") {
                return Err(AppError::transition("This run has ended"));
            }
            let path = enroll(app, ctx, &p.run_id).await?;
            ctx.emit(
                "run.changed",
                "run",
                &p.run_id,
                run.i("version"),
                task.so("workspace_id"),
                json!({ "enrolled": true }),
            )
            .await?;
            let mut out = ctx.ack(&p.run_id, run.i("version"));
            out["token_file"] = json!(path);
            Ok(out)
        }
        "runs.report" => report(ctx, p).await,
        "reviews.submit" => review(ctx, p).await,
        "runs.dispatch_preview" => {
            let p: Preview = params(p)?;
            let task = tasks::find(ctx, &p.task_id).await?;
            Ok(
                json!({ "appended": report_instructions("<run-id>", task["id"].as_str().unwrap_or_default()) }),
            )
        }
        "runs.get" => {
            let p: RunId = params(p)?;
            let (mut run, task) = run_row(ctx, &p.run_id).await?;
            run["task"] = json!({ "id": task["id"], "title": task["title"], "status": task["status"], "version": task["version"] });
            run["reports"] = json!(
                all(
                    ctx.tx,
                    "SELECT * FROM reports WHERE run_id=? ORDER BY seq DESC LIMIT 100",
                    &[json!(p.run_id)]
                )
                .await?
            );
            // Every decision on the task, so a revision's history stays visible on the next run.
            run["reviews"] = json!(
                all(
                    ctx.tx,
                    "SELECT run_id,report_id,decision,notes,override_reason,reviewed_at FROM review_records WHERE task_id=? ORDER BY reviewed_at DESC LIMIT 50",
                    &[task["id"].clone()]
                )
                .await?
            );
            if ctx.actor.kind.is_owner() {
                run["jobs"] = json!(all(ctx.tx, "SELECT id,kind,state,outcome_json,updated_at FROM jobs WHERE run_id=? ORDER BY created_at", &[json!(p.run_id)]).await?);
            }
            Ok(run)
        }
        "runs.list" => {
            let p: RunList = params(p)?;
            let items = all(
                ctx.tx,
                "SELECT r.*, t.title AS task_title, t.workspace_id, t.status AS task_status, t.version AS task_version, a.display_name AS agent_name, \
                 (SELECT state FROM jobs j WHERE j.run_id=r.id AND j.kind='dispatch') AS delivery_state, \
                 (SELECT id FROM reports p WHERE p.run_id=r.id ORDER BY seq DESC LIMIT 1) AS latest_report_id \
                 FROM task_runs r JOIN tasks t ON t.id=r.task_id JOIN agent_sessions a ON a.id=r.agent_session_id \
                 WHERE (?1 IS NULL OR r.task_id=?1) AND (?2 IS NULL OR t.workspace_id=?2) ORDER BY r.created_at DESC LIMIT ?3",
                &[json!(p.task_id), json!(p.workspace_id), json!(p.limit.unwrap_or(50).clamp(1, 200))],
            )
            .await?;
            Ok(json!({ "items": items }))
        }
        "runs.cancel_local" => {
            let p: Cancel = params(p)?;
            let (run, task) = run_row(ctx, &p.run_id).await?;
            if run.i("version") != p.expected_version {
                return Err(AppError::conflict(run.i("version")));
            }
            if !matches!(run.s("state"), "assigned" | "running" | "blocked") {
                return Err(AppError::transition("This run has already ended"));
            }
            let reason = domain::text("reason", &p.reason, 1000)?;
            cancel_jobs(ctx, &p.run_id).await?;
            let version = set_run(
                ctx,
                &run,
                "cancelled",
                Some(&reason),
                None,
                task.s("workspace_id"),
            )
            .await?;
            if matches!(task.s("status"), "waiting" | "in_progress") {
                tasks::apply(
                    ctx,
                    &task,
                    TaskEvent::RunLost,
                    json!({ "run_id": p.run_id, "reason": reason }),
                )
                .await?;
            }
            Ok(ctx.ack(&p.run_id, version))
        }
        "runs.reconcile" => {
            let p: Reconcile = params(p)?;
            let (run, task) = run_row(ctx, &p.run_id).await?;
            let job = one(
                ctx.tx,
                "delivery",
                "SELECT * FROM jobs WHERE run_id=? AND kind='dispatch'",
                &[json!(p.run_id)],
            )
            .await?;
            if job.s("state") != "unknown" {
                return Err(AppError::transition(
                    "Only an unknown delivery can be reconciled",
                ));
            }
            let reason = domain::text("reason", &p.reason, 1000)?;
            let (job_state, version) = match p.outcome.as_str() {
                "sent" => ("succeeded", run.i("version")),
                "lost" => {
                    let v = set_run(
                        ctx,
                        &run,
                        "lost",
                        Some(&reason),
                        None,
                        task.s("workspace_id"),
                    )
                    .await?;
                    if matches!(task.s("status"), "waiting" | "in_progress") {
                        tasks::apply(
                            ctx,
                            &task,
                            TaskEvent::RunLost,
                            json!({ "run_id": p.run_id }),
                        )
                        .await?;
                    }
                    ("failed", v)
                }
                _ => return Err(AppError::bad("outcome must be sent or lost")),
            };
            exec(
                ctx.tx,
                "UPDATE jobs SET state=?, outcome_json=?, updated_at=? WHERE id=?",
                &[
                    json!(job_state),
                    json!(json!({ "reconciled_by_owner": reason }).to_string()),
                    ctx.stamp(),
                    json!(job.s("id")),
                ],
            )
            .await?;
            ctx.emit(
                "job.changed",
                "job",
                job.s("id"),
                1,
                task.so("workspace_id"),
                json!({ "state": job_state }),
            )
            .await?;
            Ok(ctx.ack(&p.run_id, version))
        }
        "reports.get" => {
            let p: ReportId = params(p)?;
            let report = one(
                ctx.tx,
                "report",
                "SELECT * FROM reports WHERE id=?",
                &[json!(p.report_id)],
            )
            .await?;
            run_row(ctx, report.s("run_id")).await?;
            Ok(report)
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}

impl App {
    /// Claim queued sends one at a time. A claimed job is never claimed again.
    pub async fn run_jobs(self: &Arc<Self>) -> Result<()> {
        let queued = self.query("SELECT id FROM jobs WHERE state='queued' AND kind IN ('dispatch','assistant_send') ORDER BY created_at LIMIT 8", &[]).await?;
        for job in queued {
            self.deliver(job.s("id")).await?;
        }
        Ok(())
    }

    async fn deliver(self: &Arc<Self>, job_id: &str) -> Result<()> {
        let claimed = {
            let actor = crate::Actor::owner(ActorKind::OwnerUi);
            let mut tx = self.begin(&actor).await?;
            let ctx = tx.ctx();
            let n = exec(ctx.tx, "UPDATE jobs SET state='claimed', claimed_by=?, claimed_at=?, attempt=attempt+1, updated_at=? WHERE id=? AND state='queued'",
                &[json!(std::process::id().to_string()), ctx.stamp(), ctx.stamp(), json!(job_id)]).await?;
            tx.commit().await?;
            n == 1
        };
        if !claimed {
            return Ok(());
        }
        // The claim is durable before any bytes leave, so a crash here yields "unknown".
        let internal = self
            .query("SELECT message_id FROM jobs WHERE id=? AND kind='assistant_send' AND target_fingerprint IS NULL", &[json!(job_id)])
            .await?
            .pop();
        if let Some(job) = internal {
            // A model turn takes minutes; it must not hold up the worker.
            let (app, job_id, message) = (
                self.clone(),
                job_id.to_string(),
                job.s("message_id").to_string(),
            );
            tokio::spawn(async move {
                let (outcome, reply) = match app.assistant_turn(&message).await {
                    Ok(text) => (Delivery::Sent, Some(text)),
                    Err(ProviderError::Failed(e)) => (Delivery::NotSent(e), None),
                    Err(ProviderError::Unknown(e)) => (Delivery::Unknown(e), None),
                };
                if let Err(e) = app.finish_job(&job_id, outcome, reply).await {
                    tracing::warn!(error = %e, "could not record the assistant turn");
                }
                // Only now: until the reply is stored, the partial text stands in for it.
                app.partials.remove(&message);
            });
            return Ok(());
        }
        let outcome = self.send_job(job_id).await;
        self.finish_job(job_id, outcome, None).await
    }

    async fn send_job(&self, job_id: &str) -> Delivery {
        let attempt: Result<Delivery> = async {
            let job = self
                .query("SELECT * FROM jobs WHERE id=?", &[json!(job_id)])
                .await?
                .pop()
                .ok_or_else(|| AppError::not_found("job"))?;
            let session_id = match job.s("kind") {
                "dispatch" => self
                    .query(
                        "SELECT agent_session_id FROM task_runs WHERE id=? AND state='assigned'",
                        &[json!(job.s("run_id"))],
                    )
                    .await?
                    .pop()
                    .map(|r| r.s("agent_session_id").to_string()),
                _ => job["payload"]["agent_session_id"]
                    .as_str()
                    .map(str::to_string),
            };
            let Some(session_id) = session_id else {
                return Ok(Delivery::NotSent("run is no longer active".into()));
            };
            let session = self
                .query(
                    "SELECT * FROM agent_sessions WHERE id=?",
                    &[json!(session_id)],
                )
                .await?
                .pop()
                .ok_or_else(|| AppError::not_found("agent"))?;
            let connection = session.s("connection_id").to_string();
            let adapter = self.adapter(&connection).await?;
            // Revalidate against the live runtime immediately before sending.
            let info = adapter.probe().await?;
            if !info.verified {
                return Ok(Delivery::NotSent(format!(
                    "runtime protocol {} is not verified for sending",
                    info.protocol
                )));
            }
            let live = adapter.snapshot().await?;
            let Some(agent) = live
                .agents
                .iter()
                .find(|a| a.pane_id == session.s("external_pane_id"))
            else {
                return Ok(Delivery::NotSent("target pane is gone".into()));
            };
            let mut now_session = session.clone();
            now_session["occupant_key"] = json!(runtime::same_occupant(agent, Some(&session)).0);
            let current = self
                .query(
                    "SELECT generation FROM runtime_connections WHERE id=?",
                    &[json!(connection)],
                )
                .await?
                .pop()
                .unwrap_or_default();
            now_session["connection_generation"] = json!(current.s("generation"));
            if runtime::target_fingerprint(&now_session) != job.s("target_fingerprint") {
                return Ok(Delivery::NotSent(
                    "target changed since confirmation".into(),
                ));
            }
            if !matches!(agent.state.as_str(), "idle" | "done") {
                return Ok(Delivery::NotSent(format!(
                    "target is {}",
                    agent.state.as_str()
                )));
            }
            // The checks above can take seconds; the owner may have cancelled the run meanwhile.
            if job.s("kind") == "dispatch"
                && self
                    .query(
                        "SELECT id FROM task_runs WHERE id=? AND state='assigned'",
                        &[json!(job.s("run_id"))],
                    )
                    .await?
                    .is_empty()
            {
                return Ok(Delivery::NotSent("run is no longer active".into()));
            }
            let text = job["payload"]["prompt"].as_str().unwrap_or_default();
            Ok(adapter.prompt(&agent.pane_id, text).await)
        }
        .await;
        // Failing before `prompt` was called proves nothing was sent.
        attempt.unwrap_or_else(|e| Delivery::NotSent(e.message))
    }

    async fn finish_job(
        &self,
        job_id: &str,
        outcome: Delivery,
        reply: Option<String>,
    ) -> Result<()> {
        let actor = crate::Actor::owner(ActorKind::OwnerUi);
        let mut tx = self.begin(&actor).await?;
        let mut ctx = tx.ctx();
        let job = one(
            ctx.tx,
            "job",
            "SELECT * FROM jobs WHERE id=?",
            &[json!(job_id)],
        )
        .await?;
        if job.s("state") != "claimed" {
            return Ok(()); // cancelled while running
        }
        let (state, detail) = match &outcome {
            Delivery::Sent => ("succeeded", None),
            Delivery::NotSent(why) => ("failed", Some(why.clone())),
            Delivery::Unknown(why) => ("unknown", Some(why.clone())),
        };
        exec(
            ctx.tx,
            "UPDATE jobs SET state=?, outcome_json=?, payload_json='{}', updated_at=? WHERE id=?",
            &[
                json!(state),
                json!(json!({ "detail": detail }).to_string()),
                ctx.stamp(),
                json!(job_id),
            ],
        )
        .await?;
        if let Some(text) = reply {
            let origin = one(ctx.tx, "message", "SELECT m.id, m.conversation_id, m.correlation_id, c.workspace_id FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE m.id=?", &[json!(job.s("message_id"))]).await?;
            let id = crate::new_id();
            exec(ctx.tx, "INSERT INTO messages(id,conversation_id,sender_kind,content,correlation_id,reply_to_id,status,created_at,updated_at) VALUES(?,?,'assistant',?,?,?,'received',?,?)",
                &[json!(id), json!(origin.s("conversation_id")), json!(text), json!(origin.s("correlation_id")), json!(origin.s("id")), ctx.stamp(), ctx.stamp()]).await?;
            ctx.emit(
                "message.received",
                "message",
                &id,
                1,
                origin.so("workspace_id"),
                json!({ "conversation_id": origin["conversation_id"] }),
            )
            .await?;
        }
        if job.s("kind") == "assistant_send" {
            let status = match state {
                "succeeded" => "sent",
                other => other,
            };
            exec(
                ctx.tx,
                "UPDATE messages SET status=?, updated_at=? WHERE id=?",
                &[json!(status), ctx.stamp(), json!(job.s("message_id"))],
            )
            .await?;
        } else if state == "failed" {
            let (run, task) = run_row(&mut ctx, job.s("run_id")).await?;
            if run.s("state") == "assigned" {
                set_run(
                    &mut ctx,
                    &run,
                    "failed",
                    detail.as_deref(),
                    None,
                    task.s("workspace_id"),
                )
                .await?;
                if task.s("status") == "waiting" {
                    tasks::apply(
                        &mut ctx,
                        &task,
                        TaskEvent::RunLost,
                        json!({ "reason": detail }),
                    )
                    .await?;
                }
            }
        }
        ctx.emit(
            "job.changed",
            "job",
            job_id,
            1,
            None,
            json!({ "state": state, "run_id": job["run_id"], "at": fmt_instant(Utc::now()) }),
        )
        .await?;
        tx.commit().await
    }
}
