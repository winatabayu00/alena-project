//! Tasks, concurrency, events, backup, export and reports (docs/11 QA01–QA09, QA29–QA31, QA41–QA44).

mod common;

use alena_application::App;
use alena_domain::Code;
use common::*;
use serde_json::{json, Value};

fn items(v: &Value) -> &Vec<Value> {
    v["items"].as_array().unwrap()
}

#[tokio::test]
async fn qa01_03_manual_checklist_survives_restart_and_reopen() {
    let h = Harness::new().await;
    let w = h.workspace("Personal").await;
    let id = h.task(&w, "Review notes", "manual").await;
    let v = h.get_task(&id).await["version"].clone();
    h.ok(
        "tasks.complete",
        json!({ "task_id": id, "expected_version": v }),
    )
    .await;
    drop(h.app);

    let app = open(h.dir.path(), &h.runtime, &h.model).await;
    let t = app
        .execute(&h.ui, "tasks.get", json!({ "task_id": id }))
        .await
        .unwrap();
    assert_eq!(t["status"], "completed");
    let reopened = app
        .execute(
            &h.ui,
            "tasks.reopen",
            json!({ "task_id": id, "expected_version": t["version"], "idempotency_key": key() }),
        )
        .await
        .unwrap();
    assert!(reopened["event_seq"].as_i64().unwrap() > 0);
    let t = app
        .execute(&h.ui, "tasks.get", json!({ "task_id": id }))
        .await
        .unwrap();
    assert_eq!(t["status"], "todo");
    let events = app
        .execute(&h.ui, "events.list", json!({ "after_seq": 0 }))
        .await
        .unwrap();
    let mine = items(&events)
        .iter()
        .filter(|e| e["entity_id"] == json!(id))
        .count();
    assert_eq!(mine, 3, "created, completed, reopened are all kept");
}

#[tokio::test]
async fn qa07_stale_version_is_rejected() {
    let h = Harness::new().await;
    let w = h.workspace("Race").await;
    let id = h.task(&w, "One", "manual").await;
    let v = h.get_task(&id).await["version"].clone();
    h.ok(
        "tasks.update",
        json!({ "task_id": id, "expected_version": v, "patch": { "title": "Two" } }),
    )
    .await;
    let stale = h
        .err(
            &h.cli,
            "tasks.update",
            json!({ "task_id": id, "expected_version": v, "patch": { "title": "Three" } }),
        )
        .await;
    assert_eq!(stale, Code::VersionConflict);
    assert_eq!(h.get_task(&id).await["title"], "Two");
}

#[tokio::test]
async fn qa08_idempotency_replays_and_conflicts() {
    let h = Harness::new().await;
    let w = h.workspace("Idem").await;
    let params = json!({ "workspace_id": w, "title": "Once", "idempotency_key": "same-key-0001" });
    let a = h.ok("tasks.create", params.clone()).await;
    let b = h.ok("tasks.create", params).await;
    assert_eq!(a, b);
    let other =
        json!({ "workspace_id": w, "title": "Different", "idempotency_key": "same-key-0001" });
    assert_eq!(
        h.err(&h.ui, "tasks.create", other).await,
        Code::IdempotencyConflict
    );
    assert_eq!(
        items(&h.ok("tasks.list", json!({ "workspace_id": w })).await).len(),
        1
    );
    // A mutation without a key is refused outright.
    let bare = h
        .app
        .execute(
            &h.ui,
            "tasks.create",
            json!({ "workspace_id": w, "title": "x" }),
        )
        .await;
    assert_eq!(bare.unwrap_err().code, Code::BadInput);
}

#[tokio::test]
async fn qa44_titles_are_literal_and_bounded() {
    let h = Harness::new().await;
    let w = h.workspace("Titles").await;
    for title in [
        "🚀 rilis",
        "$(rm -rf /) `id` ; true",
        "**bold** [link](http://x)",
        &"é".repeat(200),
    ] {
        let id = h.task(&w, title, "manual").await;
        assert_eq!(h.get_task(&id).await["title"], title);
    }
    for bad in ["", "   ", &"é".repeat(201)] {
        let code = h
            .err(
                &h.ui,
                "tasks.create",
                json!({ "workspace_id": w, "title": bad }),
            )
            .await;
        assert_eq!(code, Code::BadInput, "{bad:?}");
    }
    let unknown = json!({ "workspace_id": w, "title": "x", "owner": "root" });
    assert_eq!(h.err(&h.ui, "tasks.create", unknown).await, Code::BadInput);
}

#[tokio::test]
async fn qa29_41_report_uses_the_local_day_across_midnight() {
    let h = Harness::new().await;
    let w = h.workspace("Dates").await;
    let id = h.task(&w, "Late", "manual").await;
    let v = h.get_task(&id).await["version"].clone();
    h.ok(
        "tasks.complete",
        json!({ "task_id": id, "expected_version": v }),
    )
    .await;
    let now = chrono::Utc::now();
    // The same instant falls on different dates 26 hours apart.
    let mut counted = 0;
    for tz in ["Pacific/Kiritimati", "Etc/GMT+12"] {
        let zone: chrono_tz::Tz = tz.parse().unwrap();
        let date = now.with_timezone(&zone).format("%Y-%m-%d").to_string();
        let report = h
            .ok(
                "reports.daily",
                json!({ "local_date": date, "timezone": tz, "workspace_id": w }),
            )
            .await;
        if report.to_string().contains("Late") {
            counted += 1;
        }
    }
    assert_eq!(counted, 2);
    let other_day = h
        .ok(
            "reports.daily",
            json!({ "local_date": "2001-01-01", "timezone": "Asia/Jakarta" }),
        )
        .await;
    assert!(!other_day.to_string().contains("Late"));
    let bad = h
        .err(
            &h.ui,
            "reports.daily",
            json!({ "local_date": "2026-13-40", "timezone": "Asia/Jakarta" }),
        )
        .await;
    assert_eq!(bad, Code::BadInput);
}

#[tokio::test]
async fn qa30_export_and_diagnostics_hold_no_credentials() {
    let h = Harness::new().await;
    let w = h.workspace("Export").await;
    h.task(&w, "Visible title", "manual").await;
    h.owner_key().await;
    let export = h.ok("data.export", json!({})).await.to_string();
    assert!(export.contains("Visible title"));
    for token in ["owner_ui.token", "owner_cli.token"] {
        let secret = std::fs::read_to_string(h.dir.path().join(token)).unwrap();
        assert!(!export.contains(secret.trim()));
    }
    assert!(!export.contains("token_hash"));
    assert!(!export.contains("owner_key"));
    let diagnostics = h.ok("system.diagnostics", json!({})).await.to_string();
    assert!(!diagnostics.contains("Visible title"));
}

#[tokio::test]
async fn qa30_backup_restore_brings_back_the_old_state() {
    let h = Harness::new().await;
    let w = h.workspace("Backup").await;
    h.task(&w, "Before", "manual").await;
    let writes = |on: bool| json!({ "key": "assistant_allow_writes", "value": on });
    h.ok("settings.update", writes(true)).await;
    let backup = h.ok("backup.create", json!({})).await;
    let path = backup["path"].as_str().unwrap().to_string();
    h.task(&w, "After", "manual").await;
    let preview = h
        .ok("backup.restore_preview", json!({ "path": path }))
        .await;
    assert!(preview.is_object());
    let unconfirmed = h
        .err(
            &h.ui,
            "backup.restore_confirm",
            json!({ "path": path, "confirm": false }),
        )
        .await;
    assert_eq!(unconfirmed, Code::RequiresUserAction);
    assert_eq!(
        h.err(
            &h.cli,
            "backup.restore_confirm",
            json!({ "path": path, "confirm": true })
        )
        .await,
        Code::Forbidden
    );
    h.ok("settings.update", writes(false)).await;
    let epoch = h.app.epoch().await;
    h.ok(
        "backup.restore_confirm",
        json!({ "path": path, "confirm": true }),
    )
    .await;
    let list = h.ok("tasks.list", json!({ "workspace_id": w })).await;
    assert_eq!(items(&list).len(), 1);
    assert_eq!(
        h.ok("settings.get", json!({})).await["values"]["assistant_allow_writes"],
        json!(false),
        "a consent taken back stays taken back"
    );
    assert_ne!(epoch, h.app.epoch().await, "clients must resync");
}

#[tokio::test]
async fn qa31_damaged_backup_changes_nothing() {
    let h = Harness::new().await;
    let w = h.workspace("Damaged").await;
    h.task(&w, "Keep", "manual").await;
    let junk = h.dir.path().join("junk.db");
    std::fs::write(&junk, b"not a database").unwrap();
    let out = h
        .call(
            &h.ui,
            "backup.restore_confirm",
            json!({ "path": junk, "confirm": true }),
        )
        .await;
    assert!(out.is_err());
    assert_eq!(
        items(&h.ok("tasks.list", json!({ "workspace_id": w })).await).len(),
        1
    );
}

#[tokio::test]
async fn erase_needs_the_word_and_removes_everything() {
    let h = Harness::new().await;
    let w = h.workspace("Erase").await;
    h.task(&w, "Gone", "manual").await;
    h.ok("backup.create", json!({})).await;
    assert_eq!(
        h.err(&h.ui, "data.delete", json!({ "confirm": "yes" }))
            .await,
        Code::RequiresUserAction
    );
    assert_eq!(
        h.err(&h.cli, "data.delete", json!({ "confirm": "DELETE" }))
            .await,
        Code::Forbidden
    );
    h.ok("data.delete", json!({ "confirm": "DELETE" })).await;
    let workspaces = h.ok("workspaces.list", json!({})).await;
    assert_eq!(items(&workspaces).len(), 1, "only a fresh Inbox");
    assert!(!h.dir.path().join("backups").exists());
}

#[tokio::test]
async fn encrypted_backup_needs_the_passphrase_and_detects_tampering() {
    let h = Harness::new().await;
    let w = h.workspace("Sealed").await;
    h.task(&w, "SECRET-TITLE", "manual").await;
    let path = h.dir.path().join("sealed.enc");
    let pass = "correct horse battery";
    assert_eq!(
        h.err(
            &h.ui,
            "backup.export_encrypted",
            json!({ "path": path, "passphrase": "short" })
        )
        .await,
        Code::BadInput
    );
    h.ok(
        "backup.export_encrypted",
        json!({ "path": path, "passphrase": pass }),
    )
    .await;
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(12).any(|w| w == b"SECRET-TITLE"));
    assert!(
        h.call(
            &h.ui,
            "backup.export_encrypted",
            json!({ "path": path, "passphrase": pass })
        )
        .await
        .is_err(),
        "never overwrites"
    );
    let wrong = json!({ "path": path, "passphrase": "wrong horse battery" });
    assert_eq!(
        h.err(&h.ui, "backup.import_encrypted", wrong).await,
        Code::BadInput
    );
    let mut tampered = bytes.clone();
    *tampered.last_mut().unwrap() ^= 1;
    let bad = h.dir.path().join("bad.enc");
    std::fs::write(&bad, tampered).unwrap();
    assert_eq!(
        h.err(
            &h.ui,
            "backup.import_encrypted",
            json!({ "path": bad, "passphrase": pass })
        )
        .await,
        Code::BadInput
    );
    let imported = h
        .ok(
            "backup.import_encrypted",
            json!({ "path": path, "passphrase": pass }),
        )
        .await;
    h.ok(
        "backup.restore_confirm",
        json!({ "path": imported["path"], "confirm": true }),
    )
    .await;
    assert_eq!(
        items(&h.ok("tasks.list", json!({ "workspace_id": w })).await).len(),
        1
    );
}

#[tokio::test]
async fn folder_sync_offers_a_candidate_without_replacing_data() {
    let h = Harness::new().await;
    let folder = tempfile::tempdir().unwrap();
    let pass = "correct horse battery";
    let w = h.workspace("Sync").await;
    h.ok(
        "sync.push",
        json!({ "folder": folder.path(), "passphrase": pass }),
    )
    .await;
    h.task(&w, "Local only", "manual").await;
    let pulled = h
        .ok(
            "sync.pull",
            json!({ "folder": folder.path(), "passphrase": pass }),
        )
        .await;
    assert_eq!(pulled["requires"], "backup.restore_confirm");
    assert_eq!(
        items(&h.ok("tasks.list", json!({ "workspace_id": w })).await).len(),
        1
    );
}

#[tokio::test]
async fn attachments_are_copied_and_links_are_not_followed() {
    let h = Harness::new().await;
    let w = h.workspace("Files").await;
    let (_, run, bridge) = h.dispatch(&w).await;
    let report = h
        .call(
            &bridge,
            "runs.report",
            json!({ "run_id": run, "seq": 1, "kind": "progress", "summary": "s" }),
        )
        .await
        .unwrap();
    let id = report["report_id"].clone();
    let source = h.dir.path().join("note.txt");
    std::fs::write(&source, "evidence").unwrap();
    let link = h.dir.path().join("link.txt");
    std::os::unix::fs::symlink(&source, &link).unwrap();
    for bad in [
        link.to_str().unwrap(),
        "relative.txt",
        h.dir.path().to_str().unwrap(),
    ] {
        let code = h
            .err(
                &h.ui,
                "attachments.add",
                json!({ "report_id": id, "path": bad }),
            )
            .await;
        assert_eq!(code, Code::BadInput, "{bad}");
    }
    for actor in [&h.cli, &bridge] {
        let code = h
            .err(
                actor,
                "attachments.add",
                json!({ "report_id": id, "path": source }),
            )
            .await;
        assert_eq!(code, Code::Forbidden);
    }
    h.ok(
        "attachments.add",
        json!({ "report_id": id, "path": source }),
    )
    .await;
    let list = h.ok("attachments.list", json!({ "report_id": id })).await;
    let stored = std::path::PathBuf::from(items(&list)[0]["path"].as_str().unwrap());
    assert!(stored.starts_with(h.dir.path().join("attachments")));
    assert_eq!(std::fs::read_to_string(&stored).unwrap(), "evidence");
    h.ok("attachments.delete", json!({ "id": items(&list)[0]["id"] }))
        .await;
    assert!(!stored.exists());
}

#[tokio::test]
async fn automation_dry_runs_fires_once_and_cannot_loop() {
    let h = Harness::new().await;
    let w = h.workspace("Rules").await;
    let rule = json!({ "name": "note", "workspace_id": w, "trigger_event": "task.created",
        "action": { "type": "create_task", "title": "Follow up" }, "enabled": false });
    assert_eq!(
        h.err(&h.cli, "automation.save", rule.clone()).await,
        Code::Forbidden
    );
    let shell = json!({ "name": "x", "workspace_id": w, "trigger_event": "task.created", "action": { "type": "shell", "command": "id" } });
    assert_eq!(h.err(&h.ui, "automation.save", shell).await, Code::BadInput);
    let saved = h.ok("automation.save", rule.clone()).await;
    h.task(&w, "Trigger", "manual").await;
    let preview = h
        .ok("automation.preview", json!({ "id": saved["id"] }))
        .await;
    assert_eq!(preview["would_fire"], 1);
    h.app.tick().await.unwrap();
    assert_eq!(
        items(&h.ok("tasks.list", json!({ "workspace_id": w })).await).len(),
        1,
        "disabled rules do nothing"
    );

    let mut on = rule;
    on["enabled"] = json!(true);
    on["id"] = saved["id"].clone();
    h.ok("automation.save", on).await;
    h.task(&w, "Second", "manual").await;
    for _ in 0..3 {
        h.app.tick().await.unwrap();
    }
    assert_eq!(
        items(&h.ok("tasks.list", json!({ "workspace_id": w })).await).len(),
        3
    );
}

#[tokio::test]
async fn productivity_round_trip() {
    let h = Harness::new().await;
    let w = h.workspace("Notes").await;
    h.ok(
        "notes.save",
        json!({ "workspace_id": w, "title": "100% done_", "body": "x" }),
    )
    .await;
    let hit = h.ok("library.search", json!({ "query": "100%" })).await;
    assert!(hit.to_string().contains("100% done_"));
    let miss = h.ok("library.search", json!({ "query": "%_%_%zzz" })).await;
    assert!(
        !miss.to_string().contains("100% done_"),
        "wildcards are literal"
    );
    let template = h
        .ok(
            "templates.save",
            json!({ "name": "t", "title": "From template", "subtasks": ["a", "b"] }),
        )
        .await;
    let applied = h
        .ok(
            "templates.apply",
            json!({ "id": template["id"], "workspace_id": w }),
        )
        .await;
    let task = h.get_task(applied["id"].as_str().unwrap()).await;
    assert_eq!(task["subtasks"].as_array().unwrap().len(), 2);
    h.ok("focus.start", json!({})).await;
    h.ok("focus.stop", json!({})).await;
    let end_before_start = json!({ "workspace_id": w, "title": "b", "start_at": "2026-01-02T00:00:00Z", "end_at": "2026-01-01T00:00:00Z", "timezone": "Asia/Jakarta" });
    assert_eq!(
        h.err(&h.ui, "schedule.save", end_before_start).await,
        Code::BadInput
    );
}

#[tokio::test]
async fn owner_tokens_are_private_and_a_restart_keeps_them() {
    use std::os::unix::fs::PermissionsExt;
    let h = Harness::new().await;
    for name in ["owner_ui.token", "owner_cli.token", "alena.db"] {
        let mode = std::fs::metadata(h.dir.path().join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{name}");
    }
    let token = std::fs::read_to_string(h.dir.path().join("owner_ui.token")).unwrap();
    let again = App::open(h.dir.path().to_path_buf()).await.unwrap();
    assert!(again.authenticate(token.trim()).await.is_ok());
    assert_eq!(
        again.authenticate("nope").await.unwrap_err().code,
        Code::AuthRequired
    );
}

#[tokio::test]
async fn qa41_today_follows_the_viewer_timezone_without_duplicates() {
    let h = Harness::new().await;
    let w = h.workspace("Zones").await;
    let zone: chrono_tz::Tz = "Pacific/Kiritimati".parse().unwrap();
    let today_there = chrono::Utc::now()
        .with_timezone(&zone)
        .format("%Y-%m-%d")
        .to_string();
    h.ok(
        "tasks.create",
        json!({ "workspace_id": w, "title": "Planned", "plan_date": today_there }),
    )
    .await;
    for tz in ["Pacific/Kiritimati", "Etc/GMT+12", "Asia/Jakarta"] {
        let list = h
            .ok("tasks.list", json!({ "view": "today", "timezone": tz }))
            .await;
        let all = h.ok("tasks.list", json!({ "workspace_id": w })).await;
        assert!(items(&list).len() <= 1);
        assert_eq!(
            items(&all).len(),
            1,
            "changing zone never loses or copies a task"
        );
        if tz == "Pacific/Kiritimati" {
            assert_eq!(items(&list).len(), 1);
        }
        if tz == "Etc/GMT+12" {
            // 26 hours behind: the plan date is still in the future there.
            assert_eq!(items(&list).len(), 0);
        }
    }
}

fn sqlite(db: &std::path::Path, sql: &str) {
    let done = std::process::Command::new("sqlite3")
        .arg(db)
        .arg(sql)
        .status()
        .unwrap();
    assert!(done.success(), "{sql}");
}

#[tokio::test]
async fn an_erase_that_fails_leaves_the_app_working() {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::Permissions::from_mode;
    let h = Harness::new().await;
    let stuck = h.dir.path().join("mcp-backups/stuck");
    std::fs::create_dir_all(&stuck).unwrap();
    std::fs::write(stuck.join("file"), "x").unwrap();
    std::fs::set_permissions(&stuck, mode(0o500)).unwrap();
    let refused = h
        .call(&h.ui, "data.delete", json!({ "confirm": "DELETE" }))
        .await;
    std::fs::set_permissions(&stuck, mode(0o700)).unwrap();
    assert!(refused.is_err(), "a folder that stays must be reported");
    assert_eq!(
        items(&h.ok("workspaces.list", json!({})).await).len(),
        1,
        "the Inbox is there and the database answers"
    );
}

#[tokio::test]
async fn a_database_hiccup_does_not_switch_a_rule_off() {
    let h = Harness::new().await;
    let w = h.workspace("Rules").await;
    h.ok(
        "automation.save",
        json!({ "name": "note", "workspace_id": w, "trigger_event": "task.created",
            "action": { "type": "create_note", "title": "Follow up", "body": "" }, "enabled": true }),
    )
    .await;
    let db = h.dir.path().join("alena.db");
    sqlite(
        &db,
        "CREATE TRIGGER hiccup BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT,'disk trouble'); END",
    );
    h.task(&w, "Trigger", "manual").await;
    let _ = h.app.tick().await;
    let rules = h.ok("automation.list", json!({})).await;
    assert_eq!(rules["items"][0]["enabled"], 1, "{rules}");
    sqlite(&db, "DROP TRIGGER hiccup");
    h.app.tick().await.unwrap();
    let notes = h.ok("notes.list", json!({ "workspace_id": w })).await;
    assert_eq!(items(&notes).len(), 1, "it fires once the database is back");
}

#[tokio::test]
async fn notes_and_time_blocks_can_move_to_another_workspace() {
    let h = Harness::new().await;
    let (from, to) = (h.workspace("From").await, h.workspace("To").await);
    let mut note = json!({ "workspace_id": from, "title": "n", "body": "b" });
    let mut block = json!({ "workspace_id": from, "title": "b", "start_at": "2026-01-01T01:00:00Z",
        "end_at": "2026-01-01T02:00:00Z", "timezone": "Asia/Jakarta" });
    note["id"] = h.ok("notes.save", note.clone()).await["id"].clone();
    note["expected_version"] = json!(1);
    block["id"] = h.ok("schedule.save", block.clone()).await["id"].clone();
    for (save, list, mut thing) in [
        ("notes.save", "notes.list", note),
        ("schedule.save", "schedule.list", block),
    ] {
        thing["workspace_id"] = json!(to);
        h.ok(save, thing).await;
        let moved = h.ok(list, json!({ "workspace_id": to })).await;
        assert_eq!(items(&moved).len(), 1, "{list}");
        let left = h.ok(list, json!({ "workspace_id": from })).await;
        assert_eq!(items(&left).len(), 0, "{list}");
    }
}

#[tokio::test]
async fn a_folder_under_home_is_stored_in_full() {
    let h = Harness::new().await;
    let w = h
        .ok(
            "workspaces.create",
            json!({ "name": "Home", "mode": "project", "local_path": "~/some/project" }),
        )
        .await["id"]
        .clone();
    let stored = h.ok("workspaces.get", json!({ "workspace_id": w })).await["local_path"].clone();
    let home = std::env::var("HOME").unwrap();
    assert_eq!(stored, json!(format!("{home}/some/project")));
}

#[tokio::test]
async fn restoring_an_older_backup_leaves_no_extra_copy() {
    let h = Harness::new().await;
    h.workspace("Old").await;
    let backup = h.ok("backup.create", json!({})).await["path"].clone();
    sqlite(
        std::path::Path::new(backup.as_str().unwrap()),
        "DROP TABLE phone_devices; ALTER TABLE messages DROP COLUMN phone_device; \
         DELETE FROM _sqlx_migrations WHERE version=12",
    );
    h.ok(
        "backup.restore_confirm",
        json!({ "path": backup, "confirm": true }),
    )
    .await;
    let left: Vec<String> = std::fs::read_dir(h.dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("restore-check"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// They are copies of files that may hold keys.
#[tokio::test]
async fn copies_of_mcp_settings_are_removed_after_a_week() {
    let h = Harness::new().await;
    let dir = h.dir.path().join("mcp-backups");
    std::fs::create_dir(&dir).unwrap();
    let day = std::time::Duration::from_secs(24 * 3600);
    for (name, days) in [("claude-6", 6), ("claude-8", 8)] {
        let file = std::fs::File::create(dir.join(name)).unwrap();
        file.set_modified(std::time::SystemTime::now() - day * days)
            .unwrap();
    }
    h.app.maintain().await.unwrap();
    assert!(dir.join("claude-6").exists());
    assert!(!dir.join("claude-8").exists());
}
