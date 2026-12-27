use crate::sql::{all, count, exec, one, Get};
use crate::{new_id, params, workspaces, ActorKind, Ctx};
use alena_domain::{
    self as domain, transition, AppError, Code, Priority, Result, TaskEvent, TaskKind, TaskStatus,
    WaitingReason,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    workspace_id: String,
    title: String,
    kind: Option<String>,
    description: Option<String>,
    priority: Option<String>,
    plan_date: Option<String>,
    due_date: Option<String>,
    due_at: Option<String>,
    estimate_minutes: Option<i64>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    task_id: String,
    expected_version: i64,
    patch: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Act {
    task_id: String,
    expected_version: i64,
    reason: Option<String>,
    override_reason: Option<String>,
    /// Present in the wire contract; manual completion needs none.
    #[allow(dead_code)]
    confirmation: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    task_id: String,
    expected_version: i64,
    workspace_id: Option<String>,
    position: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct List {
    pub workspace_id: Option<String>,
    pub status: Option<String>,
    pub plan_date: Option<String>,
    /// "today" | "inbox" | "overdue"
    pub view: Option<String>,
    /// Tasks due or planned on these days, both ends included (the calendar).
    pub due_from: Option<String>,
    pub due_to: Option<String>,
    pub tag: Option<String>,
    pub q: Option<String>,
    pub timezone: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    task_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubCreate {
    task_id: String,
    title: String,
    required: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubWrite {
    subtask_id: String,
    expected_version: i64,
    checked: Option<bool>,
    title: Option<String>,
    required: Option<bool>,
}

pub async fn find(ctx: &mut Ctx<'_>, id: &str) -> Result<Value> {
    let t = one(
        ctx.tx,
        "task",
        "SELECT * FROM tasks WHERE id=?",
        &[json!(id)],
    )
    .await?;
    ctx.scope(t.s("workspace_id"))?;
    Ok(t)
}

async fn versioned(ctx: &mut Ctx<'_>, id: &str, expected: i64) -> Result<Value> {
    let t = find(ctx, id).await?;
    if t.i("version") != expected {
        return Err(AppError::conflict(t.i("version")));
    }
    Ok(t)
}

/// Apply a domain transition to a loaded task row and record the event.
pub async fn apply(
    ctx: &mut Ctx<'_>,
    task: &Value,
    event: TaskEvent,
    payload: Value,
) -> Result<i64> {
    let from = TaskStatus::parse(task.s("status"))?;
    let (to, reason) = transition(TaskKind::parse(task.s("kind"))?, from, event)?;
    let version = task.i("version") + 1;
    let now = ctx.stamp();
    let completed_at = (to == TaskStatus::Completed).then(|| now.clone());
    let cancelled_at = (to == TaskStatus::Cancelled).then(|| now.clone());
    let id = task.s("id").to_string();
    exec(
        ctx.tx,
        "UPDATE tasks SET status=?, waiting_reason=?, completed_at=?, cancelled_at=?, version=?, updated_at=? WHERE id=?",
        &[
            json!(to.as_str()),
            json!(reason.map(WaitingReason::as_str)),
            json!(completed_at),
            json!(cancelled_at),
            json!(version),
            now,
            json!(id),
        ],
    )
    .await?;
    let name = match event {
        TaskEvent::ManualComplete | TaskEvent::ReviewAccept => "task.completed",
        TaskEvent::Reopen => "task.reopened",
        TaskEvent::Cancel => "task.cancelled",
        _ => "task.changed",
    };
    let mut payload = payload;
    payload["from"] = json!(from.as_str());
    payload["to"] = json!(to.as_str());
    ctx.emit(name, "task", &id, version, task.so("workspace_id"), payload)
        .await?;
    Ok(version)
}

async fn set_tags(
    ctx: &mut Ctx<'_>,
    task_id: &str,
    workspace_id: &str,
    tags: &[String],
) -> Result<()> {
    if tags.len() > 20 {
        return Err(AppError::bad("at most 20 tags"));
    }
    exec(
        ctx.tx,
        "DELETE FROM task_tags WHERE task_id=?",
        &[json!(task_id)],
    )
    .await?;
    for label in tags {
        let label = domain::text("tag", label, 40)?;
        let normal = label.to_lowercase();
        exec(
            ctx.tx,
            "INSERT OR IGNORE INTO tags VALUES(?,?,?,?,?)",
            &[
                json!(new_id()),
                json!(workspace_id),
                json!(label),
                json!(normal),
                ctx.stamp(),
            ],
        )
        .await?;
        exec(
            ctx.tx,
            "INSERT OR IGNORE INTO task_tags SELECT ?, id FROM tags WHERE workspace_id=? AND normalized_label=?",
            &[json!(task_id), json!(workspace_id), json!(normal)],
        )
        .await?;
    }
    Ok(())
}

fn opt_date(field: &str, v: &Value) -> Result<Value> {
    match v {
        Value::Null => Ok(Value::Null),
        Value::String(s) => Ok(json!(domain::date(field, s)?)),
        _ => Err(AppError::bad(format!("{field} must be a date or null"))),
    }
}

async fn owner_timezone(ctx: &mut Ctx<'_>) -> Result<String> {
    Ok(crate::system::setting(ctx, "timezone")
        .await?
        .as_str()
        .unwrap_or("Asia/Jakarta")
        .to_string())
}

/// Filtered task listing plus Today progress when `view=today`.
pub async fn list(ctx: &mut Ctx<'_>, p: List) -> Result<Value> {
    let tz_name = match p.timezone {
        Some(t) => t,
        None => owner_timezone(ctx).await?,
    };
    let tz = domain::timezone(&tz_name)?;
    let today = domain::local_date(ctx.now, tz);
    let (start, end) = domain::day_bounds(today, tz);
    let today = today.to_string();
    let now = domain::fmt_instant(ctx.now);
    let start = domain::fmt_instant(start);
    let end = domain::fmt_instant(end);

    let mut wher = vec!["w.archived_at IS NULL".to_string()];
    let mut args: Vec<Value> = vec![];
    if ctx.actor.workspaces.is_some() && p.workspace_id.is_none() {
        return Err(AppError::forbidden(
            "workspace_id is required for this actor",
        ));
    }
    if let Some(w) = &p.workspace_id {
        ctx.scope(w)?;
        wher.push("t.workspace_id=?".into());
        args.push(json!(w));
    }
    if let Some(s) = &p.status {
        wher.push("t.status=?".into());
        args.push(json!(TaskStatus::parse(s)?.as_str()));
    }
    if let Some(d) = &p.plan_date {
        wher.push("t.plan_date=?".into());
        args.push(json!(domain::date("plan_date", d)?));
    }
    if let (Some(from), Some(to)) = (&p.due_from, &p.due_to) {
        let day = |value: &str| {
            value
                .parse::<chrono::NaiveDate>()
                .map_err(|_| AppError::bad("due_from and due_to are YYYY-MM-DD"))
        };
        let (from, to) = (day(from)?, day(to)?);
        let (first, _) = domain::day_bounds(from, tz);
        let (_, last) = domain::day_bounds(to, tz);
        wher.push("(t.due_date BETWEEN ? AND ? OR t.plan_date BETWEEN ? AND ? OR (t.due_at>=? AND t.due_at<?))".into());
        let (from, to) = (from.to_string(), to.to_string());
        args.extend([&from, &to, &from, &to].map(|v| json!(v)));
        args.extend([
            json!(domain::fmt_instant(first)),
            json!(domain::fmt_instant(last)),
        ]);
    }
    if let Some(tag) = &p.tag {
        wher.push("EXISTS(SELECT 1 FROM task_tags tt JOIN tags g ON g.id=tt.tag_id WHERE tt.task_id=t.id AND g.normalized_label=?)".into());
        args.push(json!(tag.to_lowercase()));
    }
    if let Some(q) = p.q.as_deref().filter(|q| !q.is_empty()) {
        wher.push(
            "(instr(lower(t.title), lower(?)) > 0 OR instr(lower(t.description), lower(?)) > 0)"
                .into(),
        );
        args.push(json!(q));
        args.push(json!(q));
    }
    const OVERDUE: &str =
        "(t.status NOT IN ('completed','cancelled') AND (t.due_date < ? OR t.due_at < ?))";
    match p.view.as_deref() {
        None => {}
        Some("inbox") => {
            wher.push("w.mode='inbox' AND t.status NOT IN ('completed','cancelled')".into())
        }
        Some("overdue") => {
            wher.push(OVERDUE.into());
            args.push(json!(today));
            args.push(json!(now));
        }
        Some("today") => {
            // Planned or due today, overdue, or finished today.
            wher.push(format!(
                "t.status<>'cancelled' AND (t.plan_date=? OR t.due_date=? OR (t.due_at>=? AND t.due_at<?) OR {OVERDUE} \
                 OR (t.status<>'completed' AND t.plan_date<?) OR (t.completed_at>=? AND t.completed_at<?))"
            ));
            for v in [
                &today, &today, &start, &end, &today, &now, &today, &start, &end,
            ] {
                args.push(json!(v));
            }
        }
        Some(other) => return Err(AppError::bad(format!("unknown view {other}"))),
    }
    let wher = wher.join(" AND ");
    let from = "FROM tasks t JOIN workspaces w ON w.id=t.workspace_id";
    let total = count(
        ctx.tx,
        &format!("SELECT COUNT(*) {from} WHERE {wher}"),
        &args,
    )
    .await?;
    let done = count(
        ctx.tx,
        &format!("SELECT COUNT(*) {from} WHERE {wher} AND t.status='completed'"),
        &args,
    )
    .await?;
    let limit = p.limit.unwrap_or(50).clamp(1, 200);
    let offset: i64 = p.cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
    let mut page_args = vec![json!(today), json!(now)];
    page_args.extend(args);
    page_args.push(json!(limit));
    page_args.push(json!(offset));
    let items = all(
        ctx.tx,
        &format!(
            "SELECT t.*, w.name AS workspace_name, COALESCE({OVERDUE},0) AS overdue, \
             (SELECT COUNT(*) FROM subtasks s WHERE s.task_id=t.id) AS subtask_count, \
             (SELECT COUNT(*) FROM subtasks s WHERE s.task_id=t.id AND s.checked=1) AS subtask_done \
             {from} WHERE {wher} \
             ORDER BY (t.status='completed'), CASE t.priority WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'normal' THEN 2 ELSE 3 END, \
             t.position, t.created_at, t.id LIMIT ? OFFSET ?"
        ),
        &page_args,
    )
    .await?;
    let next = (offset + limit < total).then(|| (offset + limit).to_string());
    Ok(json!({
        "items": items, "next_cursor": next, "total": total, "completed": done,
        "local_date": today, "timezone": tz_name,
    }))
}

pub async fn create(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Create = params(p)?;
    workspaces::active(ctx, &p.workspace_id).await?;
    let kind = TaskKind::parse(p.kind.as_deref().unwrap_or("manual"))?;
    let priority = Priority::parse(p.priority.as_deref().unwrap_or("normal"))?;
    if p.due_date.is_some() && p.due_at.is_some() {
        return Err(AppError::bad("use due_date or due_at, not both"));
    }
    if p.estimate_minutes
        .is_some_and(|m| !(0..=100_000).contains(&m))
    {
        return Err(AppError::bad("estimate_minutes out of range"));
    }
    let id = new_id();
    let now = ctx.stamp();
    let position = count(
        ctx.tx,
        "SELECT COALESCE(MAX(position),0)+1 FROM tasks WHERE workspace_id=?",
        &[json!(p.workspace_id)],
    )
    .await?;
    exec(
        ctx.tx,
        "INSERT INTO tasks(id,workspace_id,title,description,kind,priority,plan_date,due_date,due_at,position,estimate_minutes,created_by,created_at,updated_at) \
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        &[
            json!(id),
            json!(p.workspace_id),
            json!(domain::text("title", &p.title, 200)?),
            json!(domain::bounded("description", p.description.as_deref().unwrap_or(""), 16_000)?),
            json!(kind.as_str()),
            json!(priority.as_str()),
            json!(p.plan_date.as_deref().map(|d| domain::date("plan_date", d)).transpose()?),
            json!(p.due_date.as_deref().map(|d| domain::date("due_date", d)).transpose()?),
            json!(p.due_at.as_deref().map(|d| domain::instant("due_at", d)).transpose()?),
            json!(position),
            json!(p.estimate_minutes),
            json!(ctx.actor.id),
            now.clone(),
            now,
        ],
    )
    .await?;
    set_tags(ctx, &id, &p.workspace_id, &p.tags).await?;
    ctx.emit(
        "task.created",
        "task",
        &id,
        1,
        Some(&p.workspace_id),
        json!({}),
    )
    .await?;
    result(ctx, &id, 1).await
}

/// Ack plus the fields every task tool is documented to return.
async fn result(ctx: &mut Ctx<'_>, id: &str, version: i64) -> Result<Value> {
    let t = find(ctx, id).await?;
    let mut out = ctx.ack(id, version);
    for k in ["workspace_id", "title", "status"] {
        out[k] = t[k].clone();
    }
    Ok(out)
}

async fn update(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Update = params(p)?;
    let task = versioned(ctx, &p.task_id, p.expected_version).await?;
    let ai = !ctx.actor.kind.is_owner();
    if matches!(task.s("status"), "completed" | "cancelled") {
        return Err(AppError::transition(
            "Reopen or restore the task before editing",
        ));
    }
    let mut sets = vec![];
    let mut args = vec![];
    let mut tags = None;
    for (key, v) in &p.patch {
        if ai && !["title", "description", "priority", "plan_date"].contains(&key.as_str()) {
            return Err(AppError::forbidden(format!(
                "{key} may not be patched by this actor"
            )));
        }
        let text = || {
            v.as_str()
                .ok_or_else(|| AppError::bad(format!("{key} must be a string")))
        };
        let value = match key.as_str() {
            "title" => json!(domain::text("title", text()?, 200)?),
            "description" => json!(domain::bounded("description", text()?, 16_000)?),
            "priority" => json!(Priority::parse(text()?)?.as_str()),
            "plan_date" | "due_date" => opt_date(key, v)?,
            "due_at" => match v {
                Value::Null => Value::Null,
                _ => json!(domain::instant("due_at", text()?)?),
            },
            "estimate_minutes" => match v.as_i64() {
                Some(m) if (0..=100_000).contains(&m) => json!(m),
                None if v.is_null() => Value::Null,
                _ => return Err(AppError::bad("estimate_minutes out of range")),
            },
            "tags" => {
                tags = Some(
                    serde_json::from_value::<Vec<String>>(v.clone())
                        .map_err(|_| AppError::bad("tags must be strings"))?,
                );
                continue;
            }
            _ => return Err(AppError::bad(format!("unknown field {key}"))),
        };
        sets.push(format!("{key}=?"));
        args.push(value);
    }
    let version = p.expected_version + 1;
    sets.push("version=?".into());
    sets.push("updated_at=?".into());
    args.push(json!(version));
    args.push(ctx.stamp());
    args.push(json!(p.task_id));
    exec(
        ctx.tx,
        &format!("UPDATE tasks SET {} WHERE id=?", sets.join(",")),
        &args,
    )
    .await?;
    if let Some(tags) = tags {
        set_tags(ctx, &p.task_id, task.s("workspace_id"), &tags).await?;
    }
    let fields: Vec<&String> = p.patch.keys().collect();
    ctx.emit(
        "task.changed",
        "task",
        &p.task_id,
        version,
        task.so("workspace_id"),
        json!({ "fields": fields }),
    )
    .await?;
    Ok(ctx.ack(&p.task_id, version))
}

async fn act(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    let p: Act = params(p)?;
    if !ctx.actor.kind.is_owner() && p.override_reason.is_some() {
        return Err(AppError::forbidden(
            "only the owner may complete with unchecked steps",
        ));
    }
    let task = versioned(ctx, &p.task_id, p.expected_version).await?;
    let reason = p
        .reason
        .as_deref()
        .map(|r| domain::bounded("reason", r, 1000))
        .transpose()?;
    let need_reason = || AppError::bad("reason is required");
    let mut payload = json!({ "reason": reason });
    let event = match method {
        "tasks.start" => TaskEvent::Start,
        "tasks.pause" => TaskEvent::Block(WaitingReason::Paused),
        "tasks.resume" => TaskEvent::Resume,
        "tasks.reopen" => TaskEvent::Reopen,
        "tasks.restore" => {
            reason.as_ref().ok_or_else(need_reason)?;
            TaskEvent::Restore
        }
        "tasks.cancel" => {
            // Local queued work is dropped; external processes are never killed.
            crate::runs::cancel_for_task(ctx, &p.task_id).await?;
            TaskEvent::Cancel
        }
        "tasks.complete" => {
            if TaskKind::parse(task.s("kind"))? != TaskKind::Manual {
                return Err(AppError::new(
                    Code::RequiresUserAction,
                    "Delegated tasks complete only through review",
                ));
            }
            let open = count(
                ctx.tx,
                "SELECT COUNT(*) FROM subtasks WHERE task_id=? AND required=1 AND checked=0",
                &[json!(p.task_id)],
            )
            .await?;
            if open > 0 {
                let why = p
                    .override_reason
                    .as_deref()
                    .filter(|r| !r.trim().is_empty())
                    .ok_or_else(|| {
                        AppError::new(
                            Code::RequiresUserAction,
                            format!("{open} required subtasks are unchecked"),
                        )
                    })?;
                payload["override_reason"] = json!(domain::bounded("override_reason", why, 1000)?);
            }
            TaskEvent::ManualComplete
        }
        _ => return Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    };
    let version = apply(ctx, &task, event, payload).await?;
    Ok(ctx.ack(&p.task_id, version))
}

async fn move_task(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    let p: Move = params(p)?;
    let task = versioned(ctx, &p.task_id, p.expected_version).await?;
    let target = p
        .workspace_id
        .unwrap_or_else(|| task.s("workspace_id").to_string());
    workspaces::active(ctx, &target).await?;
    let version = p.expected_version + 1;
    let moved = target != task.s("workspace_id");
    exec(
        ctx.tx,
        "UPDATE tasks SET workspace_id=?, position=?, version=?, updated_at=? WHERE id=?",
        &[
            json!(target),
            json!(p.position.unwrap_or_else(|| task.i("position"))),
            json!(version),
            ctx.stamp(),
            json!(p.task_id),
        ],
    )
    .await?;
    if moved {
        // Tags are workspace-scoped, so carry their labels across.
        let labels = all(
            ctx.tx,
            "SELECT g.label FROM task_tags tt JOIN tags g ON g.id=tt.tag_id WHERE tt.task_id=?",
            &[json!(p.task_id)],
        )
        .await?;
        let labels: Vec<String> = labels.iter().map(|l| l.s("label").to_string()).collect();
        set_tags(ctx, &p.task_id, &target, &labels).await?;
    }
    ctx.emit(
        "task.changed",
        "task",
        &p.task_id,
        version,
        Some(&target),
        json!({ "moved": moved }),
    )
    .await?;
    Ok(ctx.ack(&p.task_id, version))
}

pub async fn get(ctx: &mut Ctx<'_>, id: &str) -> Result<Value> {
    let mut t = find(ctx, id).await?;
    let subtasks = all(
        ctx.tx,
        "SELECT * FROM subtasks WHERE task_id=? ORDER BY position, created_at",
        &[json!(id)],
    )
    .await?;
    let tags = all(ctx.tx, "SELECT g.label FROM task_tags tt JOIN tags g ON g.id=tt.tag_id WHERE tt.task_id=? ORDER BY g.label", &[json!(id)]).await?;
    let runs = all(ctx.tx, "SELECT r.*, a.display_name AS agent_name, a.provider FROM task_runs r JOIN agent_sessions a ON a.id=r.agent_session_id WHERE r.task_id=? ORDER BY r.created_at DESC", &[json!(id)]).await?;
    let comments = all(ctx.tx, "SELECT id,author,body,created_at FROM task_comments WHERE task_id=? ORDER BY created_at, rowid", &[json!(id)]).await?;
    let history = all(ctx.tx, "SELECT seq,event_type,actor_id,payload_json,occurred_at FROM domain_events WHERE entity_id=? ORDER BY seq DESC LIMIT 100", &[json!(id)]).await?;
    t["subtasks"] = json!(subtasks);
    t["comments"] = json!(comments);
    t["tags"] = json!(tags.iter().map(|x| x.s("label")).collect::<Vec<_>>());
    t["runs"] = json!(runs);
    t["history"] = json!(history);
    Ok(t)
}

async fn subtask(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    if method == "subtasks.create" {
        let p: SubCreate = params(p)?;
        let task = find(ctx, &p.task_id).await?;
        if matches!(task.s("status"), "completed" | "cancelled") {
            return Err(AppError::transition(
                "Reopen or restore the task before editing",
            ));
        }
        let id = new_id();
        let now = ctx.stamp();
        let position = count(
            ctx.tx,
            "SELECT COUNT(*) FROM subtasks WHERE task_id=?",
            &[json!(p.task_id)],
        )
        .await?;
        if position >= 100 {
            return Err(AppError::bad("at most 100 subtasks"));
        }
        exec(
            ctx.tx,
            "INSERT INTO subtasks(id,task_id,title,required,position,created_at,updated_at) VALUES(?,?,?,?,?,?,?)",
            &[
                json!(id),
                json!(p.task_id),
                json!(domain::text("title", &p.title, 200)?),
                json!(p.required.unwrap_or(true)),
                json!(position + 1),
                now.clone(),
                now,
            ],
        )
        .await?;
        ctx.emit(
            "task.subtask_changed",
            "task",
            &p.task_id,
            task.i("version"),
            task.so("workspace_id"),
            json!({ "subtask_id": id }),
        )
        .await?;
        return Ok(ctx.ack(&id, 1));
    }
    let p: SubWrite = params(p)?;
    let sub = one(
        ctx.tx,
        "subtask",
        "SELECT * FROM subtasks WHERE id=?",
        &[json!(p.subtask_id)],
    )
    .await?;
    let task = find(ctx, sub.s("task_id")).await?;
    if sub.i("version") != p.expected_version {
        return Err(AppError::conflict(sub.i("version")));
    }
    if matches!(task.s("status"), "completed" | "cancelled") {
        return Err(AppError::transition(
            "Reopen or restore the task before editing",
        ));
    }
    let version = p.expected_version + 1;
    match method {
        "subtasks.delete" => {
            exec(
                ctx.tx,
                "DELETE FROM subtasks WHERE id=?",
                &[json!(p.subtask_id)],
            )
            .await?;
        }
        "subtasks.set_checked" => {
            let checked = p
                .checked
                .ok_or_else(|| AppError::bad("checked is required"))?;
            let at = checked.then(|| ctx.stamp());
            exec(
                ctx.tx,
                "UPDATE subtasks SET checked=?, checked_at=?, version=?, updated_at=? WHERE id=?",
                &[
                    json!(checked),
                    json!(at),
                    json!(version),
                    ctx.stamp(),
                    json!(p.subtask_id),
                ],
            )
            .await?;
        }
        "subtasks.update" => {
            exec(
                ctx.tx,
                "UPDATE subtasks SET title=COALESCE(?,title), required=COALESCE(?,required), version=?, updated_at=? WHERE id=?",
                &[
                    json!(p.title.as_deref().map(|t| domain::text("title", t, 200)).transpose()?),
                    json!(p.required),
                    json!(version),
                    ctx.stamp(),
                    json!(p.subtask_id),
                ],
            )
            .await?;
        }
        _ => return Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
    ctx.emit(
        "task.subtask_changed",
        "task",
        sub.s("task_id"),
        task.i("version"),
        task.so("workspace_id"),
        json!({ "subtask_id": p.subtask_id }),
    )
    .await?;
    Ok(ctx.ack(&p.subtask_id, version))
}

async fn comment(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Comment {
        task_id: String,
        body: String,
    }
    let p: Comment = params(p)?;
    // Finished tasks can still be discussed. `find` also enforces the grant's workspaces.
    let task = find(ctx, &p.task_id).await?;
    let id = new_id();
    let body = domain::text("body", &p.body, 4000)?;
    exec(
        ctx.tx,
        "INSERT INTO task_comments(id,task_id,author,body,created_at) VALUES(?,?,?,?,?)",
        &[
            json!(id),
            json!(p.task_id),
            json!(ctx.actor.kind.as_str()),
            json!(body),
            ctx.stamp(),
        ],
    )
    .await?;
    ctx.emit(
        "task.commented",
        "task",
        &p.task_id,
        task.i("version"),
        task.so("workspace_id"),
        json!({ "comment_id": id }),
    )
    .await?;
    Ok(ctx.ack(&id, 1))
}

/// Events after a cursor, for replay.
async fn events(ctx: &mut Ctx<'_>, p: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Replay {
        after_seq: i64,
        limit: Option<i64>,
    }
    if ctx.actor.kind != ActorKind::OwnerUi && ctx.actor.kind != ActorKind::OwnerCli {
        return Err(AppError::forbidden("event replay is owner only"));
    }
    let p: Replay = params(p)?;
    let oldest = count(
        ctx.tx,
        "SELECT COALESCE(MIN(seq),0) FROM domain_events",
        &[],
    )
    .await?;
    let latest = count(
        ctx.tx,
        "SELECT COALESCE(MAX(seq),0) FROM domain_events",
        &[],
    )
    .await?;
    if p.after_seq > latest || (oldest > 0 && p.after_seq + 1 < oldest) {
        return Err(AppError::new(
            Code::ResyncRequired,
            "Cursor is no longer replayable",
        ));
    }
    let items = all(
        ctx.tx,
        "SELECT seq, event_type AS type, aggregate_kind, entity_id, entity_version, workspace_id, occurred_at \
         FROM domain_events WHERE seq>? ORDER BY seq LIMIT ?",
        &[json!(p.after_seq), json!(p.limit.unwrap_or(200).clamp(1, 500))],
    )
    .await?;
    Ok(json!({ "items": items }))
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "tasks.create" => create(ctx, p).await,
        "tasks.list" => {
            let p = params(p)?;
            list(ctx, p).await
        }
        "tasks.get" => {
            let p: Id = params(p)?;
            get(ctx, &p.task_id).await
        }
        "tasks.update" => update(ctx, p).await,
        "tasks.move" => move_task(ctx, p).await,
        "tasks.comment" => comment(ctx, p).await,
        "subtasks.create" | "subtasks.set_checked" | "subtasks.update" | "subtasks.delete" => {
            subtask(ctx, method, p).await
        }
        "events.list" => events(ctx, p).await,
        "snapshot.get" => {
            let cursor = count(
                ctx.tx,
                "SELECT COALESCE(MAX(seq),0) FROM domain_events",
                &[],
            )
            .await?;
            let ws = workspaces::handle(ctx, "workspaces.list", json!({ "limit": 200 })).await?;
            let today = list(
                ctx,
                List {
                    view: Some("today".into()),
                    limit: Some(200),
                    ..Default::default()
                },
            )
            .await?;
            Ok(json!({ "workspaces": ws["items"], "today": today, "seq": cursor }))
        }
        _ => act(ctx, method, p).await,
    }
}
