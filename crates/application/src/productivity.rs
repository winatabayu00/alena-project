//! Notes, templates, search, focus timer, time blocks, analytics and read-only Git.

use crate::sql::{all, exec, one, opt, Get};
use crate::{new_id, params, App, Ctx};
use alena_domain::{self as domain, AppError, Code, Result};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    id: Option<String>,
    workspace_id: String,
    title: String,
    body: String,
    #[serde(default)]
    kind: Option<String>,
    expected_version: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Filter {
    workspace_id: Option<String>,
    query: Option<String>,
    from: Option<String>,
    to: Option<String>,
    timezone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    id: Option<String>,
    name: String,
    title: String,
    priority: Option<String>,
    #[serde(default)]
    subtasks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Apply {
    id: String,
    workspace_id: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Focus {
    task_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block {
    id: Option<String>,
    workspace_id: String,
    task_id: Option<String>,
    title: String,
    start_at: String,
    end_at: String,
    timezone: String,
    external_calendar_ref: Option<String>,
}

fn like(q: &str) -> String {
    format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

async fn insert_task(
    ctx: &mut Ctx<'_>,
    workspace: &str,
    title: &str,
    priority: &str,
    subtasks: &[String],
) -> Result<String> {
    let created = Box::pin(crate::tasks::handle(
        ctx,
        "tasks.create",
        json!({ "workspace_id": workspace, "title": title, "priority": priority }),
    ))
    .await?;
    let id = created["id"].as_str().unwrap_or_default().to_string();
    for step in subtasks {
        Box::pin(crate::tasks::handle(
            ctx,
            "subtasks.create",
            json!({ "task_id": id, "title": step }),
        ))
        .await?;
    }
    Ok(id)
}

fn elapsed_ms(session: &Value, now: DateTime<Utc>) -> i64 {
    let running = session["running_since"]
        .as_str()
        .filter(|_| session["state"] == json!("running"))
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map_or(0, |since| (now - since.to_utc()).num_milliseconds().max(0));
    session.i("accumulated_ms") + running
}

async fn active_focus(ctx: &mut Ctx<'_>) -> Result<Option<Value>> {
    let now = ctx.now;
    let session = opt(ctx.tx, "SELECT f.*, t.title AS task_title FROM focus_sessions f LEFT JOIN tasks t ON t.id=f.task_id WHERE f.state<>'ended'", &[]).await?;
    Ok(session.map(|mut s| {
        s["elapsed_ms"] = json!(elapsed_ms(&s, now));
        s
    }))
}

async fn focus(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    let p: Focus = params(p)?;
    let current = active_focus(ctx).await?;
    if method == "focus.get" {
        return Ok(json!({ "session": current }));
    }
    let now = ctx.stamp();
    let (id, version) = match (method, current) {
        ("focus.start", None) => {
            if let Some(task) = &p.task_id {
                crate::tasks::find(ctx, task).await?;
            }
            let id = new_id();
            exec(ctx.tx, "INSERT INTO focus_sessions(id,task_id,state,started_at,running_since,updated_at) VALUES(?,?,'running',?,?,?)",
                &[json!(id), json!(p.task_id), now.clone(), now.clone(), now]).await?;
            (id, 1)
        }
        ("focus.start", Some(_)) => {
            return Err(AppError::transition("A focus session is already active"))
        }
        (_, None) => return Err(AppError::not_found("focus session")),
        (_, Some(s)) => {
            let (state, since) = match (method, s.s("state")) {
                ("focus.pause", "running") => ("paused", Value::Null),
                ("focus.resume", "paused") => ("running", now.clone()),
                ("focus.stop", _) => ("ended", Value::Null),
                _ => {
                    return Err(AppError::transition(
                        "Not possible in the current focus state",
                    ))
                }
            };
            // Resuming keeps the total; pausing and stopping fold the running span into it.
            let total = if method == "focus.resume" {
                s.i("accumulated_ms")
            } else {
                s.i("elapsed_ms")
            };
            let ended = if state == "ended" {
                now.clone()
            } else {
                Value::Null
            };
            exec(ctx.tx, "UPDATE focus_sessions SET state=?, accumulated_ms=?, running_since=?, ended_at=?, version=version+1, updated_at=? WHERE id=?",
                &[json!(state), json!(total), since, ended, now, s["id"].clone()]).await?;
            (s.s("id").to_string(), s.i("version") + 1)
        }
    };
    ctx.emit(
        "focus.changed",
        "focus_session",
        &id,
        version,
        None,
        json!({}),
    )
    .await?;
    Ok(ctx.ack(&id, version))
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    if method.starts_with("focus.") {
        return focus(ctx, method, p).await;
    }
    match method {
        "notes.list" | "library.search" => {
            let f: Filter = params(p)?;
            let query = json!(f.query.as_deref().map(like));
            let notes = all(ctx.tx, "SELECT * FROM notes WHERE archived_at IS NULL AND (?1 IS NULL OR workspace_id=?1) AND (?2 IS NULL OR title LIKE ?2 ESCAPE '\\' OR body LIKE ?2 ESCAPE '\\') ORDER BY updated_at DESC LIMIT 200",
                &[json!(f.workspace_id), query.clone()]).await?;
            if method == "notes.list" {
                return Ok(json!({ "items": notes }));
            }
            let tasks = all(ctx.tx, "SELECT id, title, status, workspace_id FROM tasks WHERE (?1 IS NULL OR workspace_id=?1) AND (?2 IS NULL OR title LIKE ?2 ESCAPE '\\' OR description LIKE ?2 ESCAPE '\\') ORDER BY updated_at DESC LIMIT 100",
                &[json!(f.workspace_id), query]).await?;
            Ok(json!({ "tasks": tasks, "notes": notes }))
        }
        "notes.save" => {
            let n: Note = params(p)?;
            crate::workspaces::active(ctx, &n.workspace_id).await?;
            let title = domain::text("title", &n.title, 200)?;
            let body = domain::bounded("body", &n.body, 20_000)?;
            let kind = n.kind.unwrap_or_else(|| "note".into());
            if !matches!(kind.as_str(), "note" | "idea") {
                return Err(AppError::bad("kind"));
            }
            let now = ctx.stamp();
            let (id, version) = match n.id {
                Some(id) => {
                    let version = n
                        .expected_version
                        .ok_or_else(|| AppError::bad("expected_version"))?;
                    let changed = exec(ctx.tx, "UPDATE notes SET workspace_id=?, title=?, body=?, kind=?, version=version+1, updated_at=? WHERE id=? AND version=?",
                        &[json!(n.workspace_id), json!(title), json!(body), json!(kind), now, json!(id), json!(version)]).await?;
                    if changed == 0 {
                        let now_at = one(
                            ctx.tx,
                            "note",
                            "SELECT version FROM notes WHERE id=?",
                            &[json!(id)],
                        )
                        .await?
                        .i("version");
                        return Err(AppError::conflict(now_at));
                    }
                    (id, version + 1)
                }
                None => {
                    let id = new_id();
                    exec(ctx.tx, "INSERT INTO notes(id,workspace_id,title,body,kind,created_at,updated_at) VALUES(?,?,?,?,?,?,?)",
                        &[json!(id), json!(n.workspace_id), json!(title), json!(body), json!(kind), now.clone(), now]).await?;
                    (id, 1)
                }
            };
            ctx.emit(
                "note.changed",
                "note",
                &id,
                version,
                Some(&n.workspace_id),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&id, version))
        }
        "notes.archive" | "notes.convert" => {
            let p: Id = params(p)?;
            let note = one(
                ctx.tx,
                "note",
                "SELECT * FROM notes WHERE id=? AND archived_at IS NULL",
                &[json!(p.id)],
            )
            .await?;
            let version = note.i("version") + 1;
            let mut task = Value::Null;
            if method == "notes.convert" {
                if note.so("converted_task_id").is_some() {
                    return Err(AppError::transition("Already converted to a task"));
                }
                task = json!(
                    insert_task(ctx, note.s("workspace_id"), note.s("title"), "normal", &[])
                        .await?
                );
                exec(
                    ctx.tx,
                    "UPDATE notes SET converted_task_id=?, version=?, updated_at=? WHERE id=?",
                    &[task.clone(), json!(version), ctx.stamp(), json!(p.id)],
                )
                .await?;
            } else {
                exec(
                    ctx.tx,
                    "UPDATE notes SET archived_at=?, version=?, updated_at=? WHERE id=?",
                    &[ctx.stamp(), json!(version), ctx.stamp(), json!(p.id)],
                )
                .await?;
            }
            ctx.emit(
                "note.changed",
                "note",
                &p.id,
                version,
                note.so("workspace_id"),
                json!({}),
            )
            .await?;
            let mut out = ctx.ack(&p.id, version);
            out["task_id"] = task;
            Ok(out)
        }
        "templates.list" => Ok(
            json!({ "items": all(ctx.tx, "SELECT * FROM task_templates ORDER BY name", &[]).await? }),
        ),
        "templates.save" => {
            let t: Template = params(p)?;
            if t.subtasks.len() > 30 {
                return Err(AppError::bad("subtasks"));
            }
            let steps = t
                .subtasks
                .iter()
                .map(|s| domain::text("subtask", s, 200))
                .collect::<Result<Vec<_>>>()?;
            let priority = t.priority.unwrap_or_else(|| "normal".into());
            domain::Priority::parse(&priority)?;
            let id = t.id.unwrap_or_else(new_id);
            exec(ctx.tx, "INSERT INTO task_templates VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name, title=excluded.title, priority=excluded.priority, subtasks_json=excluded.subtasks_json",
                &[json!(id), json!(domain::text("name", &t.name, 100)?), json!(domain::text("title", &t.title, 200)?), json!(priority), json!(json!(steps).to_string()), ctx.stamp()]).await?;
            ctx.emit("template.changed", "template", &id, 1, None, json!({}))
                .await?;
            Ok(ctx.ack(&id, 1))
        }
        "templates.delete" => {
            let p: Id = params(p)?;
            exec(
                ctx.tx,
                "DELETE FROM task_templates WHERE id=?",
                &[json!(p.id)],
            )
            .await?;
            ctx.emit("template.changed", "template", &p.id, 0, None, json!({}))
                .await?;
            Ok(ctx.ack(&p.id, 0))
        }
        "templates.apply" => {
            let p: Apply = params(p)?;
            let t = one(
                ctx.tx,
                "template",
                "SELECT * FROM task_templates WHERE id=?",
                &[json!(p.id)],
            )
            .await?;
            let steps: Vec<String> = t["subtasks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect();
            let id =
                insert_task(ctx, &p.workspace_id, t.s("title"), t.s("priority"), &steps).await?;
            Ok(ctx.ack(&id, 1))
        }
        "schedule.list" => {
            let f: Filter = params(p)?;
            Ok(
                json!({ "items": all(ctx.tx, "SELECT * FROM time_blocks WHERE (?1 IS NULL OR workspace_id=?1) AND (?2 IS NULL OR end_at>?2) AND (?3 IS NULL OR start_at<?3) ORDER BY start_at LIMIT 500",
                &[json!(f.workspace_id), json!(f.from), json!(f.to)]).await? }),
            )
        }
        "schedule.save" => {
            let b: Block = params(p)?;
            crate::workspaces::active(ctx, &b.workspace_id).await?;
            if let Some(task) = &b.task_id {
                crate::tasks::find(ctx, task).await?;
            }
            let tz = domain::timezone(&b.timezone)?;
            let start = domain::fmt_instant(
                domain::instant("start_at", &b.start_at)?
                    .parse()
                    .map_err(|_| AppError::bad("start_at"))?,
            );
            let end = domain::fmt_instant(
                domain::instant("end_at", &b.end_at)?
                    .parse()
                    .map_err(|_| AppError::bad("end_at"))?,
            );
            if end <= start {
                return Err(AppError::bad("end_at must be after start_at"));
            }
            let title = domain::text("title", &b.title, 200)?;
            let id = b.id.unwrap_or_else(new_id);
            let now = ctx.stamp();
            exec(ctx.tx, "INSERT INTO time_blocks(id,workspace_id,task_id,title,start_at,end_at,timezone,external_calendar_ref,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET workspace_id=excluded.workspace_id, task_id=excluded.task_id, title=excluded.title, start_at=excluded.start_at, end_at=excluded.end_at, timezone=excluded.timezone, external_calendar_ref=excluded.external_calendar_ref, version=version+1, updated_at=excluded.updated_at",
                &[json!(id), json!(b.workspace_id), json!(b.task_id), json!(title), json!(start), json!(end), json!(tz.name()), json!(b.external_calendar_ref), now.clone(), now]).await?;
            ctx.emit(
                "schedule.changed",
                "time_block",
                &id,
                1,
                Some(&b.workspace_id),
                json!({}),
            )
            .await?;
            Ok(ctx.ack(&id, 1))
        }
        "schedule.delete" => {
            let p: Id = params(p)?;
            exec(ctx.tx, "DELETE FROM time_blocks WHERE id=?", &[json!(p.id)]).await?;
            ctx.emit("schedule.changed", "time_block", &p.id, 0, None, json!({}))
                .await?;
            Ok(ctx.ack(&p.id, 0))
        }
        "analytics.daily" => {
            // Fourteen local days of recorded completions and focus. A day without data is null focus, not zero.
            let f: Filter = params(p)?;
            let tz = domain::timezone(
                f.timezone
                    .as_deref()
                    .ok_or_else(|| AppError::bad("timezone"))?,
            )?;
            let today = ctx.now.with_timezone(&tz).date_naive();
            let mut days = vec![];
            for back in (0..14).rev() {
                let day = today - Duration::days(back);
                let (start, end) = domain::day_bounds(day, tz);
                let range = [
                    json!(domain::fmt_instant(start)),
                    json!(domain::fmt_instant(end)),
                    json!(f.workspace_id),
                ];
                let done = one(ctx.tx, "count", "SELECT COUNT(DISTINCT e.entity_id) AS n FROM domain_events e JOIN tasks t ON t.id=e.entity_id WHERE e.event_type='task.completed' AND t.status='completed' AND e.occurred_at>=?1 AND e.occurred_at<?2 AND (?3 IS NULL OR t.workspace_id=?3)", &range).await?;
                let focus = one(ctx.tx, "focus", "SELECT SUM(f.accumulated_ms) AS ms FROM focus_sessions f LEFT JOIN tasks t ON t.id=f.task_id WHERE f.state='ended' AND f.ended_at>=?1 AND f.ended_at<?2 AND (?3 IS NULL OR t.workspace_id=?3)", &range).await?;
                days.push(json!({ "date": day.to_string(), "completed": done.i("n"), "focus_ms": focus["ms"] }));
            }
            Ok(json!({ "days": days, "timezone": tz.name() }))
        }
        _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
    }
}

/// Read-only Git in a folder whose own configuration must not be able to run programs.
pub(crate) struct Git {
    dir: String,
    /// Content filters run during `status` and `diff`, so every configured one is blanked.
    blanked: Vec<(String, &'static str)>,
}

async fn finish(command: &mut tokio::process::Command) -> Result<std::process::Output> {
    let run = command.kill_on_drop(true).output();
    tokio::time::timeout(std::time::Duration::from_secs(20), run)
        .await
        .map_err(|_| AppError::new(Code::AdapterUnavailable, "git timed out"))?
        .map_err(|_| AppError::new(Code::AdapterUnavailable, "git is not available"))
}

impl Git {
    pub(crate) async fn open(dir: &str) -> Result<Git> {
        // Listing configuration executes nothing.
        let listed = finish(tokio::process::Command::new("git").args([
            "-C",
            dir,
            "config",
            "--includes",
            "--name-only",
            "-z",
            "--get-regexp",
            r"^filter\..*\.(clean|smudge|process|required)$",
        ]))
        .await?;
        let blanked = String::from_utf8_lossy(&listed.stdout)
            .split('\0')
            .filter(|name| !name.is_empty())
            .map(|name| {
                let off = if name.ends_with(".required") {
                    "false"
                } else {
                    ""
                };
                (name.to_string(), off)
            })
            .collect();
        Ok(Git {
            dir: dir.into(),
            blanked,
        })
    }

    /// Whatever the command's exit status. A submodule has its own configuration, which is not
    /// read above: `status` and `diff` need `--ignore-submodules`.
    pub(crate) async fn output(&self, args: &[&str]) -> Result<std::process::Output> {
        let mut command = tokio::process::Command::new("git");
        for (n, (name, off)) in self.blanked.iter().enumerate() {
            command
                .env(format!("GIT_CONFIG_KEY_{n}"), name)
                .env(format!("GIT_CONFIG_VALUE_{n}"), off);
        }
        command
            .env("GIT_CONFIG_COUNT", self.blanked.len().to_string())
            .args([
                "-C",
                &self.dir,
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "log.showSignature=false",
            ])
            .args(args)
            // A missing object would be fetched, with the repository's own SSH command.
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0");
        finish(&mut command).await
    }

    /// The text of a command that must succeed, exactly as Git wrote it: file names in it are
    /// used as names. Redact it before it is shown or sent.
    pub(crate) async fn text(&self, args: &[&str]) -> Result<String> {
        let out = self.output(args).await?;
        if !out.status.success() {
            return Err(AppError::new(
                Code::AdapterUnavailable,
                "not a readable Git repository",
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

async fn pull_requests(dir: &str) -> Result<Value> {
    let run = tokio::process::Command::new("gh")
        .args([
            "pr",
            "list",
            "--limit",
            "10",
            "--json",
            "number,title,state,url,isDraft",
        ])
        .current_dir(dir)
        .env("GH_PROMPT_DISABLED", "1")
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(10), run)
        .await
        .map_err(|_| AppError::new(Code::AdapterUnavailable, "gh timed out"))?
        .map_err(|_| {
            AppError::new(
                Code::AdapterUnavailable,
                "gh is not installed for the daemon",
            )
        })?;
    if !out.status.success() {
        return Err(AppError::new(
            Code::AdapterUnavailable,
            "gh could not list pull requests",
        ));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|_| AppError::new(Code::AdapterUnavailable, "unexpected gh output"))
}

impl App {
    /// `git.status {workspace_id}` for folders the owner listed in the `git` setting.
    pub(crate) async fn git_status(&self, p: Value) -> Result<Value> {
        let workspace = p["workspace_id"]
            .as_str()
            .ok_or_else(|| AppError::bad("workspace_id"))?;
        let setting = self
            .query("SELECT value_json FROM settings WHERE key='git'", &[])
            .await?;
        let dir = setting
            .first()
            .and_then(|r| r["value"][workspace].as_str())
            .filter(|d| std::path::Path::new(d).is_absolute())
            .ok_or_else(|| {
                AppError::new(
                    Code::RequiresUserAction,
                    "Choose a repository folder for this workspace in Settings",
                )
            })?;
        let git = Git::open(dir).await?;
        let status = git
            .text(&[
                "status",
                "--porcelain=v2",
                "--branch",
                "--no-renames",
                "--ignore-submodules=all",
            ])
            .await?;
        let status = domain::redact(&status);
        let log = git
            .text(&[
                "log",
                "-n",
                "10",
                "--no-decorate",
                "--format=%h%x09%an%x09%aI%x09%s",
            ])
            .await
            .unwrap_or_default();
        let log = domain::redact(&log);
        let branch = status
            .lines()
            .find_map(|l| l.strip_prefix("# branch.head "))
            .unwrap_or("unknown");
        let changed: Vec<&str> = status.lines().filter(|l| !l.starts_with('#')).collect();
        let commits: Vec<Value> = log
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(4, '\t');
                Some(json!({ "hash": f.next()?, "author": f.next()?, "at": f.next()?, "subject": f.next()? }))
            })
            .collect();
        // Listing pull requests contacts GitHub through `gh`, so it is opt-in.
        let pulls = if setting
            .first()
            .is_some_and(|r| r["value"]["github_prs"] == json!(true))
        {
            pull_requests(dir)
                .await
                .unwrap_or_else(|e| json!({ "error": e.message }))
        } else {
            Value::Null
        };
        Ok(
            json!({ "pull_requests": pulls, "branch": branch, "changed_files": changed.len(), "commits": commits, "observed_at": domain::fmt_instant(Utc::now()) }),
        )
    }
}
