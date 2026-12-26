//! `alena`: typed owner CLI. Speaks only to the daemon; never touches the database.

mod mcp;

use alena_ipc::{Client, ClientError};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};

#[derive(Parser)]
#[command(name = "alena", version)]
struct Cli {
    /// Machine-readable output on stdout.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Daemon health.
    Status,
    #[command(subcommand)]
    Workspace(Workspace),
    #[command(subcommand)]
    Task(Task),
    #[command(subcommand)]
    Backup(Backup),
    #[command(subcommand)]
    Agent(Agent),
    #[command(subcommand)]
    Run(Run),
    #[command(subcommand)]
    Approval(Approval),
    #[command(subcommand)]
    Report(ReportCmd),
    #[command(subcommand)]
    Pm(Pm),
    #[command(subcommand)]
    Mcp(Mcp),
    /// Call any owner_cli method with raw JSON parameters.
    Rpc {
        method: String,
        #[arg(default_value = "{}")]
        params: String,
    },
}

#[derive(Subcommand)]
enum Workspace {
    Create {
        name: String,
        #[arg(long, default_value = "personal")]
        mode: String,
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value = "Asia/Jakarta")]
        timezone: String,
    },
    List,
}

#[derive(Subcommand)]
enum Task {
    Add {
        title: String,
        /// Defaults to Inbox.
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long, default_value = "normal")]
        priority: String,
        #[arg(long, default_value = "manual")]
        kind: String,
        #[arg(long)]
        plan_date: Option<String>,
        #[arg(long)]
        due_date: Option<String>,
    },
    List {
        #[arg(long)]
        today: bool,
        #[arg(long)]
        workspace: Option<String>,
    },
    Show {
        id: String,
    },
    Done {
        id: String,
        #[arg(long)]
        version: i64,
        #[arg(long)]
        override_reason: Option<String>,
    },
    Reopen {
        id: String,
        #[arg(long)]
        version: i64,
    },
}

#[derive(Subcommand)]
enum Backup {
    Create,
    List,
    Preview { path: String },
}

/// `report`, `request` and `decision` use the run credential file, never the owner token.
#[derive(Subcommand)]
enum Agent {
    List {
        #[arg(long)]
        workspace: Option<String>,
    },
    Report {
        #[arg(long)]
        run: String,
        #[arg(long)]
        seq: i64,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        outcome: Option<String>,
        #[arg(long)]
        summary: Option<String>,
        /// JSON with summary/outcome/evidence/limitations.
        #[arg(long)]
        evidence_file: Option<String>,
    },
    Request {
        #[arg(long)]
        run: String,
        #[arg(long)]
        request_file: String,
    },
    Decision {
        #[arg(long)]
        run: String,
        #[arg(long)]
        request: String,
    },
}

#[derive(Subcommand)]
enum Run {
    Show { id: String },
    List,
}

#[derive(Subcommand)]
enum Approval {
    List {
        #[arg(long)]
        pending: bool,
    },
    Show {
        id: String,
    },
}

#[derive(Subcommand)]
enum ReportCmd {
    Daily {
        #[arg(long)]
        date: String,
        #[arg(long, default_value = "Asia/Jakarta")]
        timezone: String,
        #[arg(long)]
        workspace: Option<String>,
        /// json or markdown
        #[arg(long, default_value = "markdown")]
        format: String,
    },
}

#[derive(Subcommand)]
enum Pm {
    Reply {
        #[arg(long)]
        conversation: String,
        #[arg(long)]
        correlation: String,
        #[arg(long)]
        content_file: String,
    },
}

#[derive(Subcommand)]
enum Mcp {
    /// MCP over stdio with a scoped credential.
    Serve {
        /// Credential file issued by Alena (run token or client grant).
        #[arg(long)]
        token_file: String,
    },
}

fn read_bounded(path: &str, max: u64) -> Result<String, ClientError> {
    use std::io::Read;
    let mut out = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max + 1).read_to_string(&mut out))
        .map_err(|e| ClientError::Unavailable(format!("cannot read {path}: {e}")))?;
    if out.len() as u64 > max {
        return Err(ClientError::Unavailable(format!("{path} is too large")));
    }
    Ok(out)
}

fn parse_file(path: &str) -> Result<Value, ClientError> {
    serde_json::from_str(&read_bounded(path, 64_000)?)
        .map_err(|e| ClientError::Unavailable(format!("{path} is not JSON: {e}")))
}

/// Grant names come from arguments; only UUID-shaped ids may form a path.
async fn grant(prefix: &str, id: &str) -> Result<Client, ClientError> {
    let id = uuid::Uuid::parse_str(id)
        .map_err(|_| ClientError::Unavailable("id must be a UUID".into()))?;
    let dir = alena_ipc::data_dir();
    let path = dir.join("grants").join(format!("{prefix}{id}.token"));
    let token = read_bounded(&path.display().to_string(), 128)?;
    Client::connect(&dir, token.trim(), "bridge").await
}

async fn bridge(cmd: Cmd, json_out: bool) -> Result<(), ClientError> {
    let out = match cmd {
        Cmd::Agent(Agent::Report {
            run,
            seq,
            kind,
            outcome,
            summary,
            evidence_file,
        }) => {
            let file = evidence_file
                .as_deref()
                .map(parse_file)
                .transpose()?
                .unwrap_or(json!({}));
            let pick = |arg: Option<String>, k: &str| {
                arg.map(Value::from).unwrap_or_else(|| file[k].clone())
            };
            let mut params = json!({
                "run_id": run, "seq": seq, "kind": kind, "summary": pick(summary, "summary"),
                "evidence": if file["evidence"].is_object() { file["evidence"].clone() } else { json!({}) },
                "limitations": if file["limitations"].is_array() { file["limitations"].clone() } else { json!([]) },
                // Same run and seq always map to the same key, so a retry is safe.
                "idempotency_key": format!("report-{run}-{seq}"),
            });
            let outcome = pick(outcome, "outcome");
            if !outcome.is_null() {
                params["outcome"] = outcome;
            }
            grant("", &run).await?.call("runs.report", params).await?
        }
        Cmd::Agent(Agent::Request { run, request_file }) => {
            let mut client = grant("", &run).await?;
            let current = client.call("runs.get", json!({ "run_id": run })).await?;
            let mut params = parse_file(&request_file)?;
            if !params.is_object() {
                return Err(ClientError::Unavailable(
                    "request file must be an object".into(),
                ));
            }
            params["run_id"] = json!(run);
            params["target_fingerprint"] = current["target_fingerprint"].clone();
            if params.get("ttl_seconds").is_none() {
                params["ttl_seconds"] = json!(900);
            }
            let external = params["external_request_id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            params["idempotency_key"] = json!(format!("request-{run}-{external}"));
            client.call("approvals.request", params).await?
        }
        Cmd::Agent(Agent::Decision { run, request }) => {
            grant("", &run)
                .await?
                .call(
                    "approvals.consume",
                    json!({ "approval_id": request, "idempotency_key": key() }),
                )
                .await?
        }
        Cmd::Pm(Pm::Reply {
            conversation,
            correlation,
            content_file,
        }) => {
            let content = read_bounded(&content_file, 64_000)?;
            grant("pm-", &conversation)
                .await?
                .call(
                    "assistant.reply",
                    json!({ "conversation_id": conversation, "correlation_id": correlation, "content": content,
                            "idempotency_key": format!("reply-{correlation}") }),
                )
                .await?
        }
        Cmd::Mcp(Mcp::Serve { token_file }) => return mcp::serve(&token_file).await,
        _ => unreachable!("bridge commands only"),
    };
    let _ = json_out;
    println!("{out}");
    Ok(())
}

fn key() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn exit_code(e: &ClientError) -> i32 {
    match e {
        ClientError::Unavailable(_) => 5,
        ClientError::Unknown(_) => 6,
        ClientError::Rpc(e) => match e.data.error_code.as_str() {
            "BAD_INPUT" => 2,
            "AUTH_REQUIRED" | "FORBIDDEN" => 3,
            "VERSION_CONFLICT"
            | "IDEMPOTENCY_CONFLICT"
            | "INVALID_TRANSITION"
            | "NOT_FOUND"
            | "TARGET_STALE"
            | "APPROVAL_EXPIRED"
            | "REQUIRES_USER_ACTION" => 4,
            "DELIVERY_UNKNOWN" => 6,
            "DB_UNAVAILABLE" | "ADAPTER_UNAVAILABLE" | "UNSUPPORTED_CAPABILITY" => 5,
            _ => 1,
        },
    }
}

async fn owner() -> Result<Client, ClientError> {
    let dir = alena_ipc::data_dir();
    let token = std::fs::read_to_string(dir.join("owner_cli.token"))
        .map_err(|_| ClientError::Unavailable("start alenad first".into()))?;
    Client::connect(&dir, token.trim(), "owner_cli").await
}

async fn inbox(client: &mut Client) -> Result<String, ClientError> {
    let list = client
        .call("workspaces.list", json!({ "limit": 1 }))
        .await?;
    Ok(list["items"][0]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string())
}

/// Terminal output must never let stored text drive the terminal.
fn clean(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn print_human(method: &str, out: &Value) {
    match method {
        "tasks.list" => {
            println!(
                "{}/{} done ({})",
                out["completed"],
                out["total"],
                clean(&out["local_date"])
            );
            for t in out["items"].as_array().into_iter().flatten() {
                let mark = if t["status"] == "completed" { "x" } else { " " };
                println!(
                    "[{mark}] {}  v{}  {}  {}",
                    clean(&t["id"]),
                    t["version"],
                    clean(&t["status"]),
                    clean(&t["title"])
                );
            }
        }
        "workspaces.list" => {
            for w in out["items"].as_array().into_iter().flatten() {
                println!(
                    "{}  {}  {}",
                    clean(&w["id"]),
                    clean(&w["mode"]),
                    clean(&w["name"])
                );
            }
        }
        _ => println!("{}", serde_json::to_string_pretty(out).unwrap_or_default()),
    }
}

async fn run(cli: Cli) -> Result<(), ClientError> {
    let is_bridge = matches!(
        &cli.cmd,
        Cmd::Pm(_)
            | Cmd::Mcp(_)
            | Cmd::Agent(Agent::Report { .. } | Agent::Request { .. } | Agent::Decision { .. })
    );
    if is_bridge {
        return bridge(cli.cmd, cli.json).await;
    }
    let mut client = owner().await?;
    let (method, params): (String, Value) = match cli.cmd {
        Cmd::Status => ("system.health".into(), json!({})),
        Cmd::Workspace(Workspace::List) => ("workspaces.list".into(), json!({})),
        Cmd::Workspace(Workspace::Create {
            name,
            mode,
            path,
            timezone,
        }) => (
            "workspaces.create".into(),
            json!({ "name": name, "mode": mode, "local_path": path, "timezone": timezone, "idempotency_key": key() }),
        ),
        Cmd::Task(Task::Add {
            title,
            workspace,
            priority,
            kind,
            plan_date,
            due_date,
        }) => {
            let workspace = match workspace {
                Some(w) => w,
                None => inbox(&mut client).await?,
            };
            (
                "tasks.create".into(),
                json!({ "workspace_id": workspace, "title": title, "priority": priority, "kind": kind,
                        "plan_date": plan_date, "due_date": due_date, "idempotency_key": key() }),
            )
        }
        Cmd::Task(Task::List { today, workspace }) => (
            "tasks.list".into(),
            json!({ "workspace_id": workspace, "view": today.then_some("today") }),
        ),
        Cmd::Task(Task::Show { id }) => ("tasks.get".into(), json!({ "task_id": id })),
        Cmd::Task(Task::Done {
            id,
            version,
            override_reason,
        }) => (
            "tasks.complete".into(),
            json!({ "task_id": id, "expected_version": version, "override_reason": override_reason, "idempotency_key": key() }),
        ),
        Cmd::Task(Task::Reopen { id, version }) => (
            "tasks.reopen".into(),
            json!({ "task_id": id, "expected_version": version, "idempotency_key": key() }),
        ),
        Cmd::Backup(Backup::Create) => ("backup.create".into(), json!({})),
        Cmd::Backup(Backup::List) => ("backup.list".into(), json!({})),
        Cmd::Backup(Backup::Preview { path }) => {
            ("backup.restore_preview".into(), json!({ "path": path }))
        }
        Cmd::Agent(Agent::List { workspace }) => {
            ("agents.list".into(), json!({ "workspace_id": workspace }))
        }
        Cmd::Run(Run::Show { id }) => ("runs.get".into(), json!({ "run_id": id })),
        Cmd::Run(Run::List) => ("runs.list".into(), json!({})),
        Cmd::Approval(Approval::List { pending }) => (
            "approvals.list".into(),
            json!({ "status": pending.then_some("pending") }),
        ),
        Cmd::Approval(Approval::Show { id }) => {
            ("approvals.get".into(), json!({ "approval_id": id }))
        }
        Cmd::Report(ReportCmd::Daily {
            date,
            timezone,
            workspace,
            format,
        }) => {
            let out = client
                .call(
                    "reports.daily",
                    json!({ "local_date": date, "timezone": timezone, "workspace_id": workspace }),
                )
                .await?;
            if format == "markdown" && !cli.json {
                println!("{}", out["markdown"].as_str().unwrap_or_default());
            } else {
                println!("{out}");
            }
            return Ok(());
        }
        Cmd::Agent(_) | Cmd::Pm(_) | Cmd::Mcp(_) => unreachable!("handled by bridge"),
        Cmd::Rpc { method, params } => {
            let mut params: Value = serde_json::from_str(&params).map_err(|e| {
                eprintln!("params must be JSON: {e}");
                std::process::exit(2)
            })?;
            if let Some(o) = params.as_object_mut() {
                o.entry("idempotency_key").or_insert_with(|| json!(key()));
                let verb = method.rsplit('.').next().unwrap_or_default();
                if [
                    "list", "get", "daily", "health", "discover", "preview", "status", "search",
                    "links",
                ]
                .contains(&verb)
                {
                    o.remove("idempotency_key");
                }
            }
            (method, params)
        }
    };
    let out = client.call(&method, params).await?;
    if cli.json {
        println!("{out}");
    } else {
        print_human(&method, &out);
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(e) = run(Cli::parse()).await {
        eprintln!("{e}");
        std::process::exit(exit_code(&e));
    }
}
