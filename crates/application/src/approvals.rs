//! Decision lifecycle (docs/06 §6.5–6.6). Alena never types into a terminal to answer a prompt:
//! an enrolled agent pulls the owner's decision, exactly once.

use crate::sql::{all, count, exec, one, opt, Get};
use crate::{digest, new_id, params, tasks, ActorKind, Ctx};
use alena_domain::{
    self as domain, fmt_instant, AppError, Code, Decision, Result, TaskEvent, WaitingReason,
};
use chrono::{DateTime, Duration};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    id: String,
    label: String,
    meaning: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    run_id: String,
    external_request_id: String,
    kind: String,
    question: String,
    action_details: Value,
    options: Vec<Choice>,
    target_fingerprint: String,
    ttl_seconds: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decide {
    approval_id: String,
    expected_version: i64,
    fingerprint: String,
    decision: String,
    option_id: Option<String>,
    reason: Option<String>,
    confirmation_id: String,
    /// Hex DER P-256 signature over `confirmation_message`.
    signature: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApprovalId {
    approval_id: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct List {
    workspace_id: Option<String>,
    status: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enroll {
    public_key: String,
    /// Signature by the currently enrolled key over the new key, required to replace it.
    signature: Option<String>,
}

/// Action-bound text the trusted UI signs.
pub fn confirmation_message(
    id: &str,
    fingerprint: &str,
    version: i64,
    decision: &str,
    option: &str,
    confirmation: &str,
) -> String {
    format!(
        "alena-approve-v1\n{id}\n{fingerprint}\n{version}\n{decision}\n{option}\n{confirmation}"
    )
}

pub(crate) fn verify(public_key_hex: &str, message: &str, signature_hex: &str) -> bool {
    let (Ok(key), Ok(sig)) = (hex::decode(public_key_hex), hex::decode(signature_hex)) else {
        return false;
    };
    let (Ok(key), Ok(sig)) = (
        VerifyingKey::from_sec1_bytes(&key),
        Signature::from_der(&sig),
    ) else {
        return false;
    };
    key.verify(message.as_bytes(), &sig).is_ok()
}

/// The server classifies risk itself; a requester can never lower it.
fn risk(question: &str, details: &Value) -> &'static str {
    const HIGH: &[&str] = &[
        "deploy",
        "production",
        "delete",
        "drop ",
        "truncate",
        "rm -",
        "destroy",
        "credential",
        "secret",
        "password",
        "token",
        "api key",
        "permission",
        "sudo",
        "chmod",
        "force push",
        "force-push",
        "--force",
        "payment",
        "transfer",
        "merge",
        "reset --hard",
        // Indonesian. Not `izin` (permission): every polite request says it.
        "hapus",
        "produksi",
        "kredensial",
        "rahasia",
        "kata sandi",
        "kunci api",
        "hak akses",
        "paksa",
        "bayar",
    ];
    let text = format!("{question} {details}").to_lowercase();
    if HIGH.iter().any(|w| text.contains(w)) || forced(&text) {
        "R3"
    } else {
        "R2"
    }
}

/// `--force` in short: a flag with `f` (`-f`, `-uf`, `-xdf`) after the word `push` or `clean`, or a
/// `+branch` to push.
fn forced(text: &str) -> bool {
    text.split(|c: char| !(c.is_alphanumeric() || "+-".contains(c)))
        .skip_while(|word| !["push", "clean"].contains(word))
        .any(|word| {
            let flags = word.strip_prefix('-').unwrap_or_default();
            let branch = word.strip_prefix('+').unwrap_or_default();
            flags.contains('f') && flags.chars().all(char::is_alphabetic)
                || branch.starts_with(char::is_alphabetic)
        })
}

async fn finish(ctx: &mut Ctx<'_>, a: &Value, status: &str) -> Result<()> {
    let version = a.i("version") + 1;
    exec(ctx.tx, "UPDATE approval_requests SET status=?, version=?, closed_at=?, updated_at=? WHERE id=? AND status='pending'",
        &[json!(status), json!(version), ctx.stamp(), ctx.stamp(), json!(a.s("id"))]).await?;
    ctx.emit(
        "approval.changed",
        "approval",
        a.s("id"),
        version,
        None,
        json!({ "status": status }),
    )
    .await?;
    Ok(())
}

/// Pane replaced or vanished: nothing may be answered for the old occupant.
pub async fn target_gone(ctx: &mut Ctx<'_>, session_id: &str) -> Result<()> {
    for a in all(
        ctx.tx,
        "SELECT * FROM approval_requests WHERE agent_session_id=? AND status='pending'",
        &[json!(session_id)],
    )
    .await?
    {
        finish(ctx, &a, "stale").await?;
    }
    exec(ctx.tx, "UPDATE jobs SET state='failed', outcome_json='{\"detail\":\"target changed\"}', updated_at=? WHERE kind='approval_delivery' AND state='queued' \
          AND decision_id IN (SELECT d.id FROM approval_decisions d JOIN approval_requests r ON r.id=d.approval_id WHERE r.agent_session_id=?)",
        &[ctx.stamp(), json!(session_id)]).await?;
    Ok(())
}

pub async fn close_for_run(ctx: &mut Ctx<'_>, run_id: &str) -> Result<()> {
    for a in all(
        ctx.tx,
        "SELECT * FROM approval_requests WHERE run_id=? AND status='pending'",
        &[json!(run_id)],
    )
    .await?
    {
        finish(ctx, &a, "cancelled").await?;
    }
    exec(ctx.tx, "UPDATE jobs SET state='cancelled', updated_at=? WHERE kind='approval_delivery' AND state='queued' AND run_id=?", &[ctx.stamp(), json!(run_id)]).await?;
    Ok(())
}

/// Called by the daemon tick.
pub async fn expire(ctx: &mut Ctx<'_>) -> Result<()> {
    for a in all(
        ctx.tx,
        "SELECT * FROM approval_requests WHERE status='pending' AND expires_at<=?",
        &[ctx.stamp()],
    )
    .await?
    {
        finish(ctx, &a, "expired").await?;
    }
    // A decision nobody collected in time can no longer be delivered; say so instead of "queued".
    exec(
        ctx.tx,
        "UPDATE jobs SET state='failed', outcome_json='{\"detail\":\"the agent did not collect the decision before it expired\"}', updated_at=? \
         WHERE kind='approval_delivery' AND state='queued' AND decision_id IN \
         (SELECT d.id FROM approval_decisions d JOIN approval_requests r ON r.id=d.approval_id WHERE r.expires_at<=?)",
        &[ctx.stamp(), ctx.stamp()],
    )
    .await?;
    Ok(())
}

fn expired(ctx: &Ctx<'_>, a: &Value) -> bool {
    DateTime::parse_from_rfc3339(a.s("expires_at")).map_or(true, |t| t.to_utc() <= ctx.now)
}

async fn find(ctx: &mut Ctx<'_>, id: &str) -> Result<Value> {
    let mut a = one(
        ctx.tx,
        "approval",
        "SELECT a.*, t.workspace_id, t.id AS task_id, t.title AS task_title, s.display_name AS agent_name, s.provider, s.external_pane_id, \
         s.ended_at AS session_ended_at, \
         w.name AS workspace_name FROM approval_requests a JOIN task_runs r ON r.id=a.run_id JOIN tasks t ON t.id=r.task_id \
         JOIN agent_sessions s ON s.id=a.agent_session_id JOIN workspaces w ON w.id=t.workspace_id WHERE a.id=?",
        &[json!(id)],
    )
    .await?;
    ctx.scope(a.s("workspace_id"))?;
    if ctx
        .actor
        .run_id
        .as_deref()
        .is_some_and(|r| r != a.s("run_id"))
    {
        return Err(AppError::forbidden(
            "This credential is bound to another run",
        ));
    }
    if let Some(d) = opt(ctx.tx, "SELECT d.decision, d.option_id, d.reason, d.decided_at, j.state AS delivery_state FROM approval_decisions d \
                                  LEFT JOIN jobs j ON j.decision_id=d.id WHERE d.approval_id=?", &[json!(id)]).await? {
        a["decision"] = d;
    }
    if a.s("status") == "pending" && expired(ctx, &a) {
        a["status"] = json!("expired");
    }
    Ok(a)
}

async fn request(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Request = params(p)?;
    if ctx.actor.run_id.as_deref() != Some(p.run_id.as_str()) {
        return Err(AppError::forbidden(
            "Only the enrolled agent of this run may ask",
        ));
    }
    if !["permission", "choice"].contains(&p.kind.as_str()) {
        return Err(AppError::bad("kind must be permission or choice"));
    }
    if p.options.is_empty() || p.options.len() > 10 {
        return Err(AppError::bad("1..10 options are required"));
    }
    let mut ids = std::collections::HashSet::new();
    for o in &p.options {
        domain::text("option id", &o.id, 200)?;
        domain::text("option label", &o.label, 200)?;
        domain::bounded("option meaning", &o.meaning, 500)?;
        if !ids.insert(o.id.as_str()) {
            return Err(AppError::bad("option ids must be unique"));
        }
    }
    let question = domain::text("question", &p.question, 4000)?;
    if !p.action_details.is_object() || p.action_details.to_string().len() > 16_000 {
        return Err(AppError::bad(
            "action_details must be an object under 16 KB",
        ));
    }
    let run = one(
        ctx.tx,
        "run",
        "SELECT * FROM task_runs WHERE id=?",
        &[json!(p.run_id)],
    )
    .await?;
    if !matches!(run.s("state"), "assigned" | "running" | "blocked") {
        return Err(AppError::transition("This run has ended"));
    }
    if run.s("target_fingerprint") != p.target_fingerprint {
        return Err(AppError::new(
            Code::TargetStale,
            "target_fingerprint does not match this run",
        ));
    }
    let external = domain::text("external_request_id", &p.external_request_id, 200)?;
    let options = serde_json::to_string(&p.options).map_err(|_| AppError::bad("options"))?;
    let fingerprint = digest(
        &json!([
            p.run_id,
            p.target_fingerprint,
            external,
            p.kind,
            question,
            p.action_details,
            options
        ])
        .to_string(),
    );
    if let Some(prior) = opt(
        ctx.tx,
        "SELECT * FROM approval_requests WHERE agent_session_id=? AND external_request_id=?",
        &[json!(run.s("agent_session_id")), json!(external)],
    )
    .await?
    {
        return if prior.s("request_fingerprint") == fingerprint {
            Ok(
                json!({ "approval_id": prior.s("id"), "status": "pending", "can_direct_respond": prior.i("can_direct_respond") == 1, "expires_at": prior.s("expires_at") }),
            )
        } else {
            Err(AppError::new(
                Code::TargetStale,
                "This request id already describes a different action; use a new id",
            ))
        };
    }
    let id = new_id();
    // Option wording is what the owner would be agreeing to, so it counts too.
    let level = risk(&question, &json!([&p.action_details, &options]));
    // Nothing can be approved here without saying exactly what it does.
    let described = p.action_details.as_object().is_some_and(|d| !d.is_empty());
    let direct = level != "R3" && described;
    let expires = fmt_instant(ctx.now + Duration::seconds(p.ttl_seconds.clamp(30, 3600)));
    exec(
        ctx.tx,
        "INSERT INTO approval_requests(id,run_id,agent_session_id,external_request_id,source,kind,risk,question,action_details_json,options_json,\
         target_fingerprint,request_fingerprint,can_direct_respond,status,observed_at,expires_at,created_by,created_at,updated_at) \
         VALUES(?,?,?,?,'structured_bridge',?,?,?,?,?,?,?,?,'pending',?,?,?,?,?)",
        &[
            json!(id), json!(p.run_id), json!(run.s("agent_session_id")), json!(external), json!(p.kind), json!(level), json!(question),
            json!(p.action_details.to_string()), json!(options), json!(p.target_fingerprint), json!(fingerprint), json!(direct),
            ctx.stamp(), json!(expires), json!(ctx.actor.id), ctx.stamp(), ctx.stamp(),
        ],
    )
    .await?;
    let task = tasks::find(ctx, run.s("task_id")).await?;
    if matches!(task.s("status"), "in_progress" | "waiting") {
        tasks::apply(
            ctx,
            &task,
            TaskEvent::Block(WaitingReason::Approval),
            json!({ "approval_id": id }),
        )
        .await?;
    }
    exec(
        ctx.tx,
        "UPDATE task_runs SET state='blocked', version=version+1, updated_at=? WHERE id=?",
        &[ctx.stamp(), json!(p.run_id)],
    )
    .await?;
    ctx.emit(
        "approval.requested",
        "approval",
        &id,
        1,
        task.so("workspace_id"),
        json!({ "run_id": p.run_id }),
    )
    .await?;
    Ok(
        json!({ "approval_id": id, "status": "pending", "can_direct_respond": direct, "expires_at": expires }),
    )
}

async fn decide(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Decide = params(p)?;
    if ctx.actor.kind != ActorKind::OwnerUi {
        return Err(AppError::forbidden("Only the owner UI may decide"));
    }
    let a = find(ctx, &p.approval_id).await?;
    match a.s("status") {
        "pending" => {}
        "expired" => return Err(AppError::new(Code::ApprovalExpired, "This request expired")),
        other => return Err(AppError::transition(format!("This request is {other}"))),
    }
    if a.i("version") != p.expected_version {
        return Err(AppError::conflict(a.i("version")));
    }
    if a.s("request_fingerprint") != p.fingerprint || a.so("session_ended_at").is_some() {
        return Err(AppError::new(
            Code::TargetStale,
            "The request or the agent changed; nothing was sent",
        ));
    }
    let decision = Decision::parse(&p.decision)?;
    let option = p.option_id.clone().unwrap_or_default();
    if decision != Decision::Reject {
        // Approving needs the verified owner channel; rejecting is always safe.
        if a.i("can_direct_respond") != 1 {
            return Err(AppError::new(
                Code::RequiresUserAction,
                "High-risk or unsupported: answer in the original terminal",
            ));
        }
        if crate::system::setting(ctx, "direct_approval").await? != json!(true) {
            return Err(AppError::new(
                Code::RequiresUserAction,
                "Direct approval is disabled; answer in the original terminal",
            ));
        }
        if !connected(ctx, &a).await? {
            return Err(AppError::new(
                Code::TargetStale,
                "The agent runtime is disconnected; nothing was sent",
            ));
        }
        let key = crate::system::setting(ctx, "owner_key").await?;
        let message = confirmation_message(
            &p.approval_id,
            &p.fingerprint,
            p.expected_version,
            decision.as_str(),
            &option,
            &p.confirmation_id,
        );
        let ok = key.as_str().is_some_and(|k| {
            p.signature
                .as_deref()
                .is_some_and(|s| verify(k, &message, s))
        });
        if !ok {
            return Err(AppError::new(
                Code::RequiresUserAction,
                "A verified owner confirmation is required",
            ));
        }
        if !a["options"]
            .as_array()
            .is_some_and(|o| o.iter().any(|o| o["id"] == json!(option)))
        {
            return Err(AppError::bad("option_id is not one of the offered options"));
        }
    }
    let decision_id = new_id();
    exec(
        ctx.tx,
        "INSERT INTO approval_decisions VALUES(?,?,?,?,?,?,?,?,?)",
        &[
            json!(decision_id),
            json!(p.approval_id),
            json!(decision.as_str()),
            json!(p.option_id),
            json!(p
                .reason
                .as_deref()
                .map(|r| domain::bounded("reason", r, 1000))
                .transpose()?),
            json!(p.fingerprint),
            json!(ctx.actor.id),
            json!(domain::text("confirmation_id", &p.confirmation_id, 100)?),
            ctx.stamp(),
        ],
    )
    .await?;
    exec(
        ctx.tx,
        "INSERT INTO jobs(id,kind,run_id,decision_id,dedupe_key,target_fingerprint,state,created_at,updated_at) VALUES(?,'approval_delivery',?,?,?,?,'queued',?,?)",
        &[json!(new_id()), json!(a.s("run_id")), json!(decision_id), json!(format!("approval:{decision_id}")), json!(a.s("target_fingerprint")), ctx.stamp(), ctx.stamp()],
    )
    .await?;
    finish(ctx, &a, "decided").await?;
    let mut out = ctx.ack(&p.approval_id, p.expected_version + 1);
    out["decision_id"] = json!(decision_id);
    out["status"] = json!("decided");
    out["delivery_state"] = json!("queued");
    Ok(out)
}

async fn connected(ctx: &mut Ctx<'_>, approval: &Value) -> Result<bool> {
    Ok(count(
        ctx.tx,
        "SELECT COUNT(*) FROM agent_sessions s JOIN runtime_connections c ON c.id=s.connection_id WHERE s.id=? AND c.status='online'",
        &[json!(approval.s("agent_session_id"))],
    )
    .await?
        == 1)
}

/// The agent collects its answer. Revalidates, then hands it over once.
async fn consume(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: ApprovalId = params(p)?;
    let a = find(ctx, &p.approval_id).await?;
    if a.s("status") != "decided" {
        return Ok(
            json!({ "approval_id": p.approval_id, "status": a["status"], "decision": Value::Null }),
        );
    }
    let job = one(ctx.tx, "delivery", "SELECT j.* FROM jobs j JOIN approval_decisions d ON d.id=j.decision_id WHERE d.approval_id=?", &[json!(p.approval_id)]).await?;
    if job.s("state") != "queued" {
        return Ok(
            json!({ "approval_id": p.approval_id, "status": "decided", "delivery_state": job["state"], "decision": Value::Null }),
        );
    }
    let rejected = count(
        ctx.tx,
        "SELECT COUNT(*) FROM approval_decisions WHERE approval_id=? AND decision='reject'",
        &[json!(p.approval_id)],
    )
    .await?;
    if rejected == 0 && !connected(ctx, &a).await? {
        return Ok(
            json!({ "approval_id": p.approval_id, "status": "decided", "delivery_state": "queued", "decision": Value::Null }),
        );
    }
    let active = count(
        ctx.tx,
        "SELECT COUNT(*) FROM task_runs WHERE id=? AND state IN ('assigned','running','blocked')",
        &[json!(a.s("run_id"))],
    )
    .await?;
    let valid = active == 1 && !expired(ctx, &a) && a.so("session_ended_at").is_none();
    let state = if valid { "succeeded" } else { "failed" };
    exec(
        ctx.tx,
        "UPDATE jobs SET state=?, attempt=attempt+1, updated_at=? WHERE id=? AND state='queued'",
        &[json!(state), ctx.stamp(), json!(job.s("id"))],
    )
    .await?;
    ctx.emit(
        "job.changed",
        "job",
        job.s("id"),
        1,
        a.so("workspace_id"),
        json!({ "state": state, "approval_id": p.approval_id }),
    )
    .await?;
    Ok(json!({
        "approval_id": p.approval_id, "status": "decided", "delivery_state": state,
        "decision": if valid { a["decision"]["decision"].clone() } else { Value::Null },
        "option_id": if valid { a["decision"]["option_id"].clone() } else { Value::Null },
    }))
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "approvals.request" => request(ctx, p).await,
        "approvals.decide" => decide(ctx, p).await,
        "approvals.consume" => consume(ctx, p).await,
        "approvals.get" => {
            let p: ApprovalId = params(p)?;
            find(ctx, &p.approval_id).await
        }
        "approvals.list" => {
            let p: List = params(p)?;
            if ctx.actor.workspaces.is_some() {
                let w = p
                    .workspace_id
                    .as_deref()
                    .ok_or_else(|| AppError::forbidden("workspace_id is required"))?;
                ctx.scope(w)?;
            }
            let limit = p.limit.unwrap_or(50).clamp(1, 200);
            let offset: i64 = p.cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
            let mut items = all(
                ctx.tx,
                "SELECT a.id, a.kind, a.risk, a.question, a.expires_at, a.created_at, a.can_direct_respond, a.run_id, a.agent_session_id, t.title AS task_title, t.workspace_id, \
                 w.name AS workspace_name, s.display_name AS agent_name, d.decision, j.state AS delivery_state, \
                 CASE WHEN a.status='pending' AND a.expires_at<=?1 THEN 'expired' ELSE a.status END AS status \
                 FROM approval_requests a JOIN task_runs r ON r.id=a.run_id JOIN tasks t ON t.id=r.task_id \
                 JOIN workspaces w ON w.id=t.workspace_id JOIN agent_sessions s ON s.id=a.agent_session_id \
                 LEFT JOIN approval_decisions d ON d.approval_id=a.id LEFT JOIN jobs j ON j.decision_id=d.id \
                 WHERE (?2 IS NULL OR t.workspace_id=?2) AND (?3 IS NULL OR a.status=?3) ORDER BY (a.status<>'pending'), a.created_at DESC LIMIT ?4 OFFSET ?5",
                &[ctx.stamp(), json!(p.workspace_id), json!(p.status), json!(limit + 1), json!(offset)],
            )
            .await?;
            let next = (items.len() as i64 > limit).then(|| (offset + limit).to_string());
            items.truncate(limit as usize);
            Ok(json!({ "items": items, "next_cursor": next }))
        }
        "security.enroll_owner_key" => {
            let p: Enroll = params(p)?;
            let valid = hex::decode(&p.public_key)
                .ok()
                .and_then(|k| VerifyingKey::from_sec1_bytes(&k).ok())
                .is_some();
            if !valid {
                return Err(AppError::bad("public_key must be a SEC1 P-256 key in hex"));
            }
            let current = crate::system::setting(ctx, "owner_key").await?;
            if let Some(current) = current.as_str() {
                if current != p.public_key
                    && !p
                        .signature
                        .as_deref()
                        .is_some_and(|s| verify(current, &p.public_key, s))
                {
                    return Err(AppError::forbidden(
                        "Replacing the owner key requires a signature from the current key",
                    ));
                }
            }
            exec(
                ctx.tx,
                "INSERT INTO settings(key,value_json,version,updated_at) VALUES('owner_key',?,1,?) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, version=version+1, updated_at=excluded.updated_at",
                &[json!(json!(p.public_key).to_string()), ctx.stamp()],
            )
            .await?;
            ctx.emit(
                "security.owner_key_enrolled",
                "settings",
                "owner_key",
                1,
                None,
                json!({}),
            )
            .await?;
            Ok(ctx.ack("owner_key", 1))
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}
