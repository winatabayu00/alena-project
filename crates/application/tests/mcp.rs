//! MCP hub against a temporary home with stand-in CLIs; the owner's configuration is never read.

mod common;

use alena_application::mcp::McpHost;
use alena_domain::Code;
use common::*;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;

fn script(path: &std::path::Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

async fn harness() -> (Harness, tempfile::TempDir) {
    let h = Harness::new().await;
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(home.path().join(".codex")).unwrap();
    std::fs::write(
        home.path().join(".claude.json"),
        json!({ "mcpServers": { "files": {
            "command": "node", "args": ["server.js", "--api-key", "sekret-arg"],
            "env": { "TOKEN": "sekret-env" } } } })
        .to_string(),
    )
    .unwrap();
    std::fs::write(home.path().join(".codex/config.toml"), "").unwrap();
    script(&bin.join("claude"), r#"echo "$@" >> "$HOME/claude.args""#);
    script(
        &bin.join("codex"),
        r#"if [ "$2" = list ]; then echo '[{"name":"web","transport":{"url":"https://me:sekret-pw@example.com/mcp?token=sekret-q"}}]'; else echo "$@" >> "$HOME/codex.args"; fi"#,
    );
    h.app
        .set_mcp_host(McpHost::at(home.path().to_path_buf(), vec![bin]));
    (h, home)
}

#[tokio::test]
async fn listing_hides_values_and_starts_nothing() {
    let (h, _home) = harness().await;
    let out = h.ok("mcp.list", json!({})).await;
    assert_eq!(out["items"].as_array().unwrap().len(), 2, "{out}");
    assert!(!out.to_string().contains("sekret"), "{out}");
    assert_eq!(out["items"][0]["env_keys"], json!(["TOKEN"]));
}

#[tokio::test]
async fn preview_changes_nothing_and_only_the_owner_window_applies() {
    let (h, home) = harness().await;
    let add: Value = json!({ "client": "claude", "action": "add", "name": "new", "command": "npx",
        "args": ["pkg"], "env": { "API_KEY": "sekret-new" } });
    let preview = h.ok("mcp.preview", add.clone()).await;
    assert!(
        preview["command"]
            .as_str()
            .unwrap()
            .starts_with("claude mcp add-json -s user new"),
        "{preview}"
    );
    assert!(!preview.to_string().contains("sekret"), "{preview}");
    assert!(!home.path().join("claude.args").exists());

    assert_eq!(
        h.err(&h.cli, "mcp.apply", add.clone()).await,
        Code::Forbidden
    );
    // Copying keeps the date of a settings file that was last changed long ago.
    let month = std::time::Duration::from_secs(30 * 24 * 3600);
    std::fs::File::options()
        .write(true)
        .open(home.path().join(".claude.json"))
        .unwrap()
        .set_modified(std::time::SystemTime::now() - month)
        .unwrap();
    let done = h.ok("mcp.apply", add).await;
    let backup = std::path::PathBuf::from(done["backup"].as_str().unwrap());
    h.app.maintain().await.unwrap();
    assert!(std::fs::read_to_string(&backup).unwrap().contains("files"));
    assert_eq!(
        backup.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    let ran = std::fs::read_to_string(home.path().join("claude.args")).unwrap();
    assert!(
        ran.contains("mcp add-json -s user new") && ran.contains("sekret-new"),
        "{ran}"
    );

    h.ok(
        "mcp.apply",
        json!({ "client": "codex", "action": "remove", "name": "web" }),
    )
    .await;
    assert_eq!(
        std::fs::read_to_string(home.path().join("codex.args"))
            .unwrap()
            .trim(),
        "mcp remove web"
    );
}

#[tokio::test]
async fn bad_or_surprising_changes_are_refused() {
    let (h, _home) = harness().await;
    for change in [
        json!({ "client": "claude", "action": "add", "name": "-x", "command": "npx" }),
        json!({ "client": "claude", "action": "add", "name": "a", "command": "--help" }),
        json!({ "client": "claude", "action": "add", "name": "a", "command": "x", "url": "https://e.com" }),
        json!({ "client": "claude", "action": "add", "name": "a", "url": "file:///etc/passwd" }),
        json!({ "client": "claude", "action": "add", "name": "files", "command": "x" }),
    ] {
        assert_eq!(h.err(&h.ui, "mcp.preview", change).await, Code::BadInput);
    }
    let gone = json!({ "client": "codex", "action": "remove", "name": "nope" });
    assert_eq!(h.err(&h.ui, "mcp.apply", gone).await, Code::NotFound);
}
