//! `alena`: typed owner CLI. Speaks only to the daemon; never touches the database.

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
