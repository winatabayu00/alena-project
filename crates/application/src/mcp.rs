//! MCP servers of Claude Code and Codex: listed from their configuration without starting any,
//! changed only through their own CLIs, after a preview and a backup.

use crate::{new_id, params, Actor, App};
use alena_domain::{self as domain, redact, AppError, Code, Result};
use alena_storage::io_err;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

/// Where the two CLIs and their configuration live. Tests point it at a temporary home.
pub struct McpHost {
    pub home: PathBuf,
    pub claude_config: PathBuf,
    pub codex_home: PathBuf,
    pub bin_dirs: Vec<PathBuf>,
}

impl McpHost {
    pub fn at(home: PathBuf, bin_dirs: Vec<PathBuf>) -> McpHost {
        McpHost {
            claude_config: home.join(".claude.json"),
            codex_home: home.join(".codex"),
            home,
            bin_dirs,
        }
    }

    /// An app opened from Finder has a bare PATH, so the usual install folders come first.
    fn owner() -> McpHost {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let mut dirs: Vec<PathBuf> = [".local/bin", ".volta/bin", ".bun/bin", ".npm-global/bin"]
            .iter()
            .map(|d| home.join(d))
            .collect();
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        dirs.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        let mut host = McpHost::at(home, dirs);
        if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
            host.claude_config = PathBuf::from(dir).join(".claude.json");
        }
        if let Some(dir) = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()) {
            host.codex_home = PathBuf::from(dir);
        }
        host
    }

    fn config(&self, client: Client) -> PathBuf {
        match client {
            Client::Claude => self.claude_config.clone(),
            Client::Codex => self.codex_home.join("config.toml"),
        }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Client {
    Claude,
    Codex,
}

impl Client {
    fn name(self) -> &'static str {
        match self {
            Client::Claude => "claude",
            Client::Codex => "codex",
        }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Action {
    Add,
    Remove,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    client: Client,
    action: Action,
    name: String,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    url: Option<String>,
}

struct Plan {
    args: Vec<String>,
    /// What the owner is shown: the same command with every value that may be secret hidden.
    shown: String,
}

const HIDDEN: &str = "••••";

fn secretive(word: &str) -> bool {
    let w = word.to_ascii_lowercase();
    [
        "key", "token", "secret", "password", "auth", "header", "cookie",
    ]
    .iter()
    .any(|k| w.contains(k))
}

fn mask_args(args: &[String]) -> Vec<String> {
    let mut hide_next = false;
    args.iter()
        .map(|a| {
            if std::mem::take(&mut hide_next) {
                return HIDDEN.into();
            }
            if let Some((k, _)) = a.split_once('=').filter(|(k, _)| secretive(k)) {
                return format!("{k}={HIDDEN}");
            }
            hide_next = a.starts_with('-') && secretive(a);
            mask_url(&redact(a))
        })
        .collect()
}

/// Drops credentials and the query string, where access tokens usually sit.
fn mask_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let (rest, query) = match rest.split_once('?') {
        Some((r, _)) => (r, "?…"),
        None => (rest, ""),
    };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = host.rsplit('@').next().unwrap_or(host);
    format!("{scheme}://{host}{path}{query}")
}

fn keys(v: &Value) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

fn words(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn server(client: Client, name: &str, v: &Value) -> Value {
    let url = v["url"].as_str().map(mask_url);
    json!({
        "client": client.name(), "name": name,
        "transport": if url.is_some() { "http" } else { "stdio" },
        "command": v["command"].as_str(), "args": mask_args(&words(&v["args"])), "url": url,
        "env_keys": keys(&v["env"]),
        "header_keys": keys(if v["headers"].is_object() { &v["headers"] } else { &v["http_headers"] }),
    })
}

fn check(c: &Change) -> Result<()> {
    let simple = |s: &str, extra: &str| {
        !s.is_empty()
            && s.len() <= 64
            && !s.starts_with('-')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    if !simple(&c.name, "_-") {
        return Err(AppError::bad("name: letters, digits, - and _"));
    }
    if c.action == Action::Remove {
        return Ok(());
    }
    match (&c.command, &c.url) {
        (Some(command), None) => {
            if command.trim().is_empty() || command.starts_with('-') {
                return Err(AppError::bad("command"));
            }
        }
        (None, Some(url)) => {
            let web = url.starts_with("https://") || url.starts_with("http://");
            if !web || !c.args.is_empty() || !c.env.is_empty() {
                return Err(AppError::bad("a url server takes an http(s) address only"));
            }
        }
        _ => return Err(AppError::bad("give either a command or a url")),
    }
    if !c.env.keys().all(|k| simple(k, "_")) {
        return Err(AppError::bad("environment names: letters, digits and _"));
    }
    let all = c
        .args
        .iter()
        .chain(c.env.values())
        .chain(&c.command)
        .chain(&c.url);
    if c.args.len() > 50 || all.clone().any(|s| s.len() > 4000 || s.contains('\0')) {
        return Err(AppError::bad("too long"));
    }
    Ok(())
}

// shortcut: both CLIs take values as arguments, so they are visible to this user's process list
// while the command runs. Claude also reads JSON from stdin, but refuses that inside a Claude
// session, where it could not be verified.
fn plan(c: &Change) -> Plan {
    let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let hidden_env = || {
        c.env
            .keys()
            .map(|k| (k.clone(), HIDDEN.to_string()))
            .collect::<BTreeMap<_, _>>()
    };
    let (args, shown) = match (c.client, c.action) {
        (Client::Claude, Action::Remove) => {
            let args = own(&["mcp", "remove", "-s", "user", &c.name]);
            (args.clone(), args)
        }
        (Client::Codex, Action::Remove) => {
            let args = own(&["mcp", "remove", &c.name]);
            (args.clone(), args)
        }
        (Client::Claude, Action::Add) => {
            let (spec, safe) = match &c.url {
                Some(url) => (
                    json!({ "type": "http", "url": url }),
                    json!({ "type": "http", "url": mask_url(url) }),
                ),
                None => (
                    json!({ "type": "stdio", "command": c.command, "args": c.args, "env": c.env }),
                    json!({ "type": "stdio", "command": c.command, "args": mask_args(&c.args), "env": hidden_env() }),
                ),
            };
            let mut args = own(&["mcp", "add-json", "-s", "user", &c.name]);
            let mut shown = args.clone();
            args.push(spec.to_string());
            shown.push(format!("'{safe}'"));
            (args, shown)
        }
        (Client::Codex, Action::Add) => {
            let mut args = own(&["mcp", "add", &c.name]);
            let mut shown = args.clone();
            if let Some(url) = &c.url {
                args.extend(own(&["--url", url]));
                shown.extend(own(&["--url", &mask_url(url)]));
            } else {
                for (k, v) in &c.env {
                    args.extend(own(&["--env", &format!("{k}={v}")]));
                    shown.extend(own(&["--env", &format!("{k}={HIDDEN}")]));
                }
                let command: Vec<String> = c.command.iter().chain(&c.args).cloned().collect();
                args.push("--".into());
                shown.push("--".into());
                shown.extend(mask_args(&command));
                args.extend(command);
            }
            (args, shown)
        }
    };
    Plan {
        args,
        shown: format!("{} {}", c.client.name(), shown.join(" ")),
    }
}

fn unavailable(why: impl std::fmt::Display) -> AppError {
    let why: String = redact(&why.to_string()).chars().take(300).collect();
    AppError::new(Code::AdapterUnavailable, why)
}

async fn run(host: &McpHost, client: Client, args: &[String]) -> Result<String> {
    let program = host
        .bin_dirs
        .iter()
        .map(|d| d.join(client.name()))
        .find(|p| p.is_file())
        .ok_or_else(|| unavailable(format!("{} is not installed", client.name())))?;
    let path = std::env::join_paths(&host.bin_dirs).unwrap_or_default();
    let child = tokio::process::Command::new(program)
        .args(args)
        .env("HOME", &host.home)
        .env("CODEX_HOME", &host.codex_home)
        .env("PATH", path)
        .env_remove("CLAUDECODE")
        .current_dir(&host.home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(unavailable)?;
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .map_err(|_| unavailable(format!("{} timed out", client.name())))?
        .map_err(unavailable)?;
    if !out.status.success() {
        return Err(unavailable(String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// User-wide servers only. shortcut: per-project Claude servers are not listed; add them when used.
async fn servers(host: &McpHost, client: Client) -> Result<Vec<Value>> {
    match client {
        Client::Claude => {
            let text = match std::fs::read_to_string(&host.claude_config) {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
                Err(e) => return Err(io_err(e)),
            };
            let config: Value = serde_json::from_str(&text)
                .map_err(|_| unavailable("Claude's configuration cannot be read"))?;
            Ok(config["mcpServers"]
                .as_object()
                .map(|o| o.iter().map(|(n, v)| server(client, n, v)).collect())
                .unwrap_or_default())
        }
        Client::Codex => {
            if !host.config(client).exists() {
                return Ok(vec![]);
            }
            // Reads the configuration; no server is started (checked with codex-cli).
            let out = run(
                host,
                client,
                &["mcp".into(), "list".into(), "--json".into()],
            )
            .await?;
            let list: Vec<Value> = serde_json::from_str(&out)
                .map_err(|_| unavailable("codex mcp list was not JSON"))?;
            Ok(list
                .iter()
                .map(|s| server(client, s["name"].as_str().unwrap_or("?"), &s["transport"]))
                .collect())
        }
    }
}

impl App {
    pub fn set_mcp_host(&self, host: McpHost) {
        let _ = self.mcp_host.set(host);
    }

    pub(crate) async fn mcp(&self, actor: &Actor, method: &str, p: Value) -> Result<Value> {
        let host = self.mcp_host.get_or_init(McpHost::owner);
        if method == "mcp.list" {
            let mut items = vec![];
            let mut problems = vec![];
            for client in [Client::Claude, Client::Codex] {
                match servers(host, client).await {
                    Ok(found) => items.extend(found),
                    Err(e) => problems.push(format!("{}: {}", client.name(), e.message)),
                }
            }
            return Ok(json!({ "items": items, "problems": problems }));
        }
        if !matches!(method, "mcp.preview" | "mcp.apply") {
            return Err(AppError::new(
                Code::UnsupportedCapability,
                format!("unknown method {method}"),
            ));
        }
        let change: Change = params(p)?;
        check(&change)?;
        let exists = servers(host, change.client)
            .await?
            .iter()
            .any(|s| s["name"] == json!(change.name));
        match (change.action, exists) {
            (Action::Add, true) => return Err(AppError::bad("that name already exists")),
            (Action::Remove, false) => {
                return Err(AppError::new(Code::NotFound, "no server of that name"))
            }
            _ => {}
        }
        let plan = plan(&change);
        let config = host.config(change.client);
        if method == "mcp.preview" {
            return Ok(json!({ "command": plan.shown, "file": config }));
        }
        let mut backup = Value::Null;
        if config.exists() {
            let dir = self.data_dir.join("mcp-backups");
            std::fs::create_dir_all(&dir).map_err(io_err)?;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
                .map_err(io_err)?;
            let copy = dir.join(format!("{}-{}", change.client.name(), new_id()));
            // Not `fs::copy`, which keeps the old date: copies are removed a week after they are made.
            let settings = std::fs::read(&config).map_err(io_err)?;
            std::fs::write(&copy, settings).map_err(io_err)?;
            std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o600))
                .map_err(io_err)?;
            backup = json!(copy);
        }
        // Recorded before running: an outcome that is lost must still leave a trace.
        let id = domain::text("name", &change.name, 64)?;
        let mut tx = self.begin(actor).await?;
        tx.ctx()
            .emit(
                "mcp.changed",
                "mcp_server",
                &id,
                0,
                None,
                json!({
                    "client": change.client.name(),
                    "action": if change.action == Action::Add { "add" } else { "remove" },
                }),
            )
            .await?;
        tx.commit().await?;
        run(host, change.client, &plan.args).await?;
        Ok(json!({ "applied": true, "backup": backup }))
    }
}
