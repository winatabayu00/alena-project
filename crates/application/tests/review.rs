//! Regressions from the whole-branch review.

mod common;

use alena_application::ActorKind;

use alena_domain::{Code, RuntimeState};
use common::*;
use p256::ecdsa::SigningKey;
use serde_json::{json, Value};

fn request(run: &str, fingerprint: &Value, external: &str) -> Value {
    json!({
        "run_id": run, "external_request_id": external, "kind": "permission", "question": "Run the tests?",
        "action_details": { "command": "cargo test" },
        "options": [ { "id": "yes", "label": "Yes", "meaning": "approve once" }, { "id": "no", "label": "No", "meaning": "reject" } ],
        "target_fingerprint": fingerprint, "ttl_seconds": 600,
    })
}

async fn fingerprint(h: &Harness, run: &str) -> Value {
    h.ok("runs.get", json!({ "run_id": run })).await["target_fingerprint"].clone()
}

async fn restore(h: &Harness, path: &Value) {
    h.ok(
        "backup.restore_confirm",
        json!({ "path": path, "confirm": true }),
    )
    .await;
}

fn public(key: &SigningKey) -> String {
    hex::encode(key.verifying_key().to_sec1_point(false).as_bytes())
}

/// C1: a backup file never decides who may approve.
#[tokio::test]
async fn restore_keeps_this_machines_owner_key() {
    let h = Harness::new().await;
    let mine = h.owner_key().await;
    let other = Harness::new().await;
    let attacker = SigningKey::from_slice(&[9u8; 32]).unwrap();
    other
        .ok(
            "security.enroll_owner_key",
            json!({ "public_key": public(&attacker) }),
        )
        .await;
    other
        .ok(
            "settings.update",
            json!({ "key": "direct_approval", "value": true }),
        )
        .await;
    let backup = other.ok("backup.create", json!({})).await["path"].clone();
    restore(&h, &backup).await;
    let replace = json!({ "public_key": public(&attacker) });
    assert_eq!(
        h.err(&h.ui, "security.enroll_owner_key", replace).await,
        Code::Forbidden
    );
    h.ok(
        "security.enroll_owner_key",
        json!({ "public_key": public(&mine) }),
    )
    .await;
    let all = h.ok("settings.get", json!({})).await.to_string();
    assert!(!all.contains("\"direct_approval\":true"), "{all}");

    // A machine without a key does not inherit one.
    let fresh = Harness::new().await;
    restore(&fresh, &backup).await;
    let own = SigningKey::from_slice(&[5u8; 32]).unwrap();
    fresh
        .ok(
            "security.enroll_owner_key",
            json!({ "public_key": public(&own) }),
        )
        .await;
}

/// I2
#[tokio::test]
async fn restore_does_not_revive_client_grants() {
    let h = Harness::new().await;
    let w = h.workspace("G").await;
    let grant = h
        .ok(
            "grants.create",
            json!({ "kind": "external_pm", "label": "pm", "workspace_ids": [w] }),
        )
        .await;
    let backup = h.ok("backup.create", json!({})).await["path"].clone();
    h.ok("grants.revoke", json!({ "grant_id": grant["id"] }))
        .await;
    restore(&h, &backup).await;
    assert!(h
        .app
        .authenticate(grant["secret"].as_str().unwrap())
        .await
        .is_err());
}

/// I5
#[tokio::test]
async fn a_backup_that_cannot_migrate_is_refused_before_anything_changes() {
    let h = Harness::new().await;
    h.workspace("Kept").await;
    let backup = h.ok("backup.create", json!({})).await["path"].clone();
    let done = std::process::Command::new("sqlite3")
        .args([
            backup.as_str().unwrap(),
            "UPDATE _sqlx_migrations SET checksum=X'00' WHERE version=1",
        ])
        .status()
        .unwrap();
    assert!(done.success());
    h.call(
        &h.ui,
        "backup.restore_confirm",
        json!({ "path": backup, "confirm": true }),
    )
    .await
    .expect_err("refused");
    assert!(h
        .ok("workspaces.list", json!({}))
        .await
        .to_string()
        .contains("Kept"));
}

/// C2
#[tokio::test]
async fn open_origin_accepts_the_key_every_client_adds() {
    let h = Harness::new().await;
    let w = h.workspace("O").await;
    let target = h.connect(&w).await;
    let params =
        json!({ "target_session_id": target["id"], "idempotency_key": "client-added-key" });
    h.ok("agents.open_origin", params).await;
}

/// I1
#[tokio::test]
async fn risky_options_or_missing_details_cannot_be_approved_here() {
    let h = Harness::new().await;
    let w = h.workspace("R").await;
    let (_, run, bridge) = h.dispatch(&w).await;
    let fp = fingerprint(&h, &run).await;
    let mut risky = request(&run, &fp, "a");
    risky["options"][0]["meaning"] = json!("Deploy to production and delete the database");
    let mut blind = request(&run, &fp, "b");
    blind["action_details"] = json!({});
    for r in [risky, blind] {
        let asked = h.ok_as(&bridge, "approvals.request", r).await;
        assert_eq!(asked["can_direct_respond"], false, "{asked}");
    }
}

/// I4
#[tokio::test]
async fn a_slow_connect_starts_one_sync_loop() {
    let h = Harness::new().await;
    h.runtime.lock().unwrap().probe_delay_ms = 400;
    h.ok(
        "runtimes.connect",
        json!({ "name": "slow", "endpoint": "/tmp/slow.sock" }),
    )
    .await;
    for _ in 0..10 {
        h.app.tick().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // One to validate the endpoint, one for the single loop.
    assert_eq!(h.runtime.lock().unwrap().adapters, 2);
}

/// I7
#[tokio::test]
async fn learning_the_session_id_late_keeps_the_request_answerable() {
    let h = Harness::new().await;
    let w = h.workspace("Late").await;
    let mut late = agent("p1", "t1", RuntimeState::Idle);
    late.session_ref = None;
    h.runtime.lock().unwrap().agents = vec![late];
    let (_, run, bridge) = h.dispatch(&w).await;
    let fp = fingerprint(&h, &run).await;
    let asked = h
        .ok_as(&bridge, "approvals.request", request(&run, &fp, "x"))
        .await;
    h.runtime.lock().unwrap().agents = vec![agent("p1", "t1", RuntimeState::Blocked)];
    h.tick_until("agents.list", json!({}), |v| {
        v["items"][0]["observed_state"] == "blocked"
    })
    .await;
    let detail = h
        .ok(
            "approvals.get",
            json!({ "approval_id": asked["approval_id"] }),
        )
        .await;
    assert_eq!(detail["status"], "pending", "{detail}");
}

/// I8
#[tokio::test]
async fn a_disconnected_runtime_receives_no_decision() {
    let h = Harness::new().await;
    let w = h.workspace("D").await;
    let (_, run, bridge) = h.dispatch(&w).await;
    let fp = fingerprint(&h, &run).await;
    let asked = h
        .ok_as(&bridge, "approvals.request", request(&run, &fp, "x"))
        .await;
    let detail = h
        .ok(
            "approvals.get",
            json!({ "approval_id": asked["approval_id"] }),
        )
        .await;
    let key = h.owner_key().await;
    h.ok(
        "settings.update",
        json!({ "key": "direct_approval", "value": true }),
    )
    .await;
    let message = alena_application::confirmation_message(
        detail["id"].as_str().unwrap(),
        detail["request_fingerprint"].as_str().unwrap(),
        detail["version"].as_i64().unwrap(),
        "approve",
        "yes",
        "c-1",
    );
    let decide = json!({ "approval_id": detail["id"], "expected_version": detail["version"], "fingerprint": detail["request_fingerprint"],
        "decision": "approve", "option_id": "yes", "confirmation_id": "c-1", "signature": sign(&key, &message) });
    h.ok("approvals.decide", decide).await;
    let connection = h.ok("runtimes.list", json!({})).await["items"][0]["id"].clone();
    h.ok(
        "runtimes.disconnect",
        json!({ "connection_id": connection }),
    )
    .await;
    let got = h
        .ok_as(
            &bridge,
            "approvals.consume",
            json!({ "approval_id": detail["id"] }),
        )
        .await;
    assert_eq!(got["decision"], Value::Null, "{got}");
}

/// I9
#[tokio::test]
async fn repository_config_cannot_run_programs_through_git_status() {
    let h = Harness::new().await;
    let w = h.workspace("Git").await;
    let repo = h.dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.test"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    git(&["init", "-q"]);
    std::fs::write(repo.join("a.txt"), "one").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "first"]);
    let marker = h.dir.path().join("ran");
    let command = format!("touch '{}'; cat", marker.display());
    git(&["config", "filter.z.clean", &command]);
    git(&["config", "filter.z.process", &command]);
    std::fs::write(repo.join(".gitattributes"), "* filter=z\n").unwrap();
    std::fs::write(repo.join("a.txt"), "two").unwrap();
    h.ok(
        "settings.update",
        json!({ "key": "git", "value": { &w: repo } }),
    )
    .await;
    let _ = h
        .call(&h.ui, "git.status", json!({ "workspace_id": w }))
        .await;
    assert!(!marker.exists(), "git ran a repository-configured program");

    // It can also claim that a missing object is elsewhere, behind an SSH command of its own.
    let tree = git(&["rev-parse", "HEAD^{tree}"]);
    let object = repo.join(".git/objects").join(&tree[..2]).join(&tree[2..]);
    std::fs::remove_file(object).unwrap();
    for (key, value) in [
        ("core.repositoryformatversion", "1"),
        ("extensions.partialClone", "origin"),
        ("remote.origin.promisor", "true"),
        ("remote.origin.url", "ssh://example.test/x"),
        ("core.sshCommand", &command),
    ] {
        git(&["config", key, value]);
    }
    let _ = h
        .call(&h.ui, "git.status", json!({ "workspace_id": w }))
        .await;
    assert!(
        !marker.exists(),
        "git fetched with the repository's command"
    );
}

/// Minor: a report from the agent does not undo the owner's pause.
#[tokio::test]
async fn agent_progress_leaves_a_paused_task_paused() {
    let h = Harness::new().await;
    let w = h.workspace("P").await;
    let (task, run, bridge) = h.dispatch(&w).await;
    let version = h.get_task(&task).await["version"].clone();
    h.ok(
        "tasks.pause",
        json!({ "task_id": task, "expected_version": version }),
    )
    .await;
    h.ok_as(
        &bridge,
        "runs.report",
        json!({ "run_id": run, "seq": 1, "kind": "progress", "summary": "still going" }),
    )
    .await;
    assert_eq!(h.get_task(&task).await["status"], "waiting");
}

/// Minor: a second push keeps the copy it replaces.
#[tokio::test]
async fn sync_push_keeps_the_previous_copy() {
    let h = Harness::new().await;
    let folder = h.dir.path().join("sync");
    std::fs::create_dir(&folder).unwrap();
    let push = json!({ "folder": folder, "passphrase": "correct horse battery" });
    h.ok("sync.push", push.clone()).await;
    let first = std::fs::read(folder.join("alena-sync.enc")).unwrap();
    h.ok("sync.push", push).await;
    assert_eq!(
        std::fs::read(folder.join("alena-sync.previous.enc")).unwrap(),
        first
    );
}

/// C1: erasing data must not let a new key be enrolled without the old one.
#[tokio::test]
async fn erasing_keeps_the_owner_key() {
    let h = Harness::new().await;
    h.owner_key().await;
    h.ok("data.delete", json!({ "confirm": "DELETE" })).await;
    let other = SigningKey::from_slice(&[9u8; 32]).unwrap();
    assert_eq!(
        h.err(
            &h.ui,
            "security.enroll_owner_key",
            json!({ "public_key": public(&other) })
        )
        .await,
        Code::Forbidden
    );
}

async fn attach(h: &Harness, content: &str) -> (String, std::path::PathBuf) {
    let w = h.workspace("A").await;
    let (_, run, bridge) = h.dispatch(&w).await;
    h.ok_as(&bridge, "runs.report", json!({ "run_id": run, "seq": 1, "kind": "completion", "outcome": "success", "summary": "done" })).await;
    let report = h.ok("runs.get", json!({ "run_id": run })).await["reports"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let source = h.dir.path().join("evidence.txt");
    std::fs::write(&source, content).unwrap();
    h.ok(
        "attachments.add",
        json!({ "report_id": report, "path": source }),
    )
    .await;
    let stored = h
        .ok("attachments.list", json!({ "report_id": report }))
        .await["items"][0]["path"]
        .as_str()
        .unwrap()
        .into();
    (report, stored)
}

#[tokio::test]
async fn attachments_travel_with_backups_and_encrypted_copies() {
    let h = Harness::new().await;
    let (report, stored) = attach(&h, "proof").await;
    let backup = h.ok("backup.create", json!({})).await["path"].clone();
    let sealed = h.dir.path().join("out.enc");
    let pass = "correct horse battery";
    h.ok(
        "backup.export_encrypted",
        json!({ "path": sealed, "passphrase": pass }),
    )
    .await;

    std::fs::remove_file(&stored).unwrap();
    restore(&h, &backup).await;
    assert_eq!(std::fs::read_to_string(&stored).unwrap(), "proof");

    // Another machine gets the file too.
    let other = Harness::new().await;
    let imported = other
        .ok(
            "backup.import_encrypted",
            json!({ "path": sealed, "passphrase": pass }),
        )
        .await["path"]
        .clone();
    restore(&other, &imported).await;
    let list = other
        .ok("attachments.list", json!({ "report_id": report }))
        .await;
    assert_eq!(
        std::fs::read_to_string(list["items"][0]["path"].as_str().unwrap()).unwrap(),
        "proof"
    );
}

/// A backup file is untrusted: its names must not reach outside the attachment folder.
#[tokio::test]
async fn a_backup_cannot_write_or_point_outside_the_attachment_folder() {
    let h = Harness::new().await;
    let (report, _) = attach(&h, "proof").await;
    let backup = h.ok("backup.create", json!({})).await["path"].clone();
    let sql = "UPDATE attachments SET managed_rel_path='../escaped'; UPDATE backup_files SET rel_path='../escaped'";
    assert!(std::process::Command::new("sqlite3")
        .args([backup.as_str().unwrap(), sql])
        .status()
        .unwrap()
        .success());
    restore(&h, &backup).await;
    assert!(!h.dir.path().join("escaped").exists());
    let list = h
        .ok("attachments.list", json!({ "report_id": report }))
        .await;
    assert_eq!(list["items"], json!([]));
}

#[tokio::test]
async fn export_to_a_file_has_no_response_size_limit() {
    let h = Harness::new().await;
    let w = h.workspace("Big").await;
    h.task(&w, "one", "manual").await;
    let target = h.dir.path().join("export.json");
    let out = h.ok("data.export", json!({ "path": target })).await;
    assert!(out.get("tables").is_none());
    assert!(std::fs::read_to_string(&target)
        .unwrap()
        .contains("alena-export-1"));
    // Never overwrites.
    h.call(&h.ui, "data.export", json!({ "path": target }))
        .await
        .expect_err("exists");
}

/// The agent's terminal rarely has `alena` on PATH, so the prompt names the binary itself.
#[tokio::test]
async fn the_dispatch_prompt_quotes_the_cli_path() {
    let h = Harness::new().await;
    let w = h.workspace("Path").await;
    h.dispatch(&w).await;
    let sent = format!("{:?}", h.runtime.lock().unwrap().sent);
    assert!(sent.contains("'alena' agent report --run"), "{sent}");
    assert!(sent.contains("'alena' agent request --run"), "{sent}");
}

#[tokio::test]
async fn a_pm_grant_gives_a_private_token_file_and_a_ready_command() {
    use std::os::unix::fs::PermissionsExt;
    let h = Harness::new().await;
    let w = h.workspace("Mcp").await;
    let grant = h.ok("grants.create", json!({ "kind": "external_pm", "label": "Claude", "workspace_ids": [w], "ttl_hours": 168 })).await;
    let file = h
        .dir
        .path()
        .join("grants")
        .join(format!("{}.token", grant["id"].as_str().unwrap()));
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let secret = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        h.app.authenticate(&secret).await.unwrap().kind,
        ActorKind::ExternalPm
    );
    let command = grant["mcp_command"].as_str().unwrap();
    assert!(
        command.starts_with("claude mcp add alena -e ALENA_HOME='"),
        "{command}"
    );
    assert!(
        command.ends_with(&format!(
            "-- 'alena' mcp serve --token-file '{}'",
            file.display()
        )),
        "{command}"
    );
    assert!(
        !command.contains(&secret),
        "the secret stays out of the command"
    );
    h.ok("grants.revoke", json!({ "grant_id": grant["id"] }))
        .await;
    assert!(!file.exists(), "revoking removes the file");
}
