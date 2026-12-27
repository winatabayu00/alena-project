mod common;

use alena_application::brainstorm::{BrainstormTurn, Brainstormer, ProposedTask};
use alena_domain::{AppError, Code, Result};
use async_trait::async_trait;
use common::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

type Call = (PathBuf, Option<String>, String);

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<Call>>,
    hold: Mutex<Option<Arc<Notify>>>,
    fail: Mutex<bool>,
    title: Mutex<String>,
}

#[async_trait]
impl Brainstormer for Fake {
    async fn turn(
        &self,
        folder: &Path,
        session: Option<&str>,
        message: &str,
    ) -> Result<BrainstormTurn> {
        self.calls.lock().unwrap().push((
            folder.into(),
            session.map(str::to_string),
            message.into(),
        ));
        let hold = self.hold.lock().unwrap().take();
        if let Some(hold) = hold {
            hold.notified().await;
        }
        if *self.fail.lock().unwrap() {
            return Err(AppError::new(Code::AdapterUnavailable, "claude failed"));
        }
        let title = self.title.lock().unwrap().clone();
        let title = if title.is_empty() {
            "Add table".into()
        } else {
            title
        };
        let task = |title: &str, kind: &str| ProposedTask {
            title: title.into(),
            description: "d".into(),
            kind: kind.into(),
        };
        Ok(BrainstormTurn {
            session_id: "abc-123".into(),
            reply: "Siapa pemakainya?".into(),
            tasks: vec![
                task(&title, "delegated"),
                task("  ", "manual"),
                task("Odd", "other"),
            ],
        })
    }
}

async fn setup() -> (Harness, Arc<Fake>, String) {
    let h = Harness::new().await;
    let fake = Arc::new(Fake::default());
    h.app.set_brainstormer(fake.clone());
    let dir = h.dir.path().to_string_lossy().into_owned();
    let w = h
        .ok(
            "workspaces.create",
            json!({ "name": "Shop", "mode": "project", "local_path": dir }),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    h.ok(
        "settings.update",
        json!({ "key": "brainstorm_consent", "value": true }),
    )
    .await;
    (h, fake, w)
}

fn ask(w: &str) -> Value {
    json!({ "workspace_id": w, "message": "an idea" })
}

#[tokio::test]
async fn the_owner_gets_a_reply_and_proposals_without_any_task_being_created() {
    let (h, fake, w) = setup().await;
    let out = h.ok("brainstorm.send", ask(&w)).await;
    assert_eq!(out["session_id"], "abc-123");
    assert_eq!(out["reply"], "Siapa pemakainya?");
    // Proposals without a title or with an unknown kind are dropped.
    assert_eq!(
        out["tasks"],
        json!([{ "title": "Add table", "description": "d", "kind": "delegated" }])
    );
    assert_eq!(
        *fake.calls.lock().unwrap(),
        vec![(h.dir.path().to_path_buf(), None, "an idea".to_string())]
    );
    let list = h.ok("tasks.list", json!({ "workspace_id": w })).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn only_the_owner_window_can_brainstorm() {
    let (h, fake, w) = setup().await;
    let grant = h
        .ok(
            "grants.create",
            json!({ "kind": "external_pm", "label": "pm", "workspace_ids": [w] }),
        )
        .await;
    let pm = h
        .app
        .authenticate(grant["secret"].as_str().unwrap())
        .await
        .unwrap();
    for actor in [&h.cli, &pm] {
        assert_eq!(
            h.err(actor, "brainstorm.send", ask(&w)).await,
            Code::Forbidden
        );
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn bad_requests_never_start_claude() {
    let (h, fake, w) = setup().await;
    let bare = h.workspace("No folder").await;
    let long = "x".repeat(8001);
    for params in [
        ask(&bare),
        json!({ "workspace_id": w, "message": "   " }),
        json!({ "workspace_id": w, "message": long }),
        json!({ "workspace_id": w, "message": "hi", "session_id": "--x" }),
    ] {
        assert_eq!(
            h.err(&h.ui, "brainstorm.send", params).await,
            Code::BadInput
        );
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn one_turn_at_a_time_per_project() {
    let (h, fake, w) = setup().await;
    let release = Arc::new(Notify::new());
    *fake.hold.lock().unwrap() = Some(release.clone());
    *fake.fail.lock().unwrap() = true;
    let first = h.call(&h.ui, "brainstorm.send", ask(&w));
    let second = async {
        // Bounded: a first turn that never reaches Claude must fail the test, not hang it.
        for _ in 0..10_000 {
            if !fake.calls.lock().unwrap().is_empty() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(
            !fake.calls.lock().unwrap().is_empty(),
            "the first turn reached Claude"
        );
        let code = h.err(&h.ui, "brainstorm.send", ask(&w)).await;
        release.notify_one();
        code
    };
    let (first, second) = tokio::join!(first, second);
    assert_eq!(second, Code::RateLimit);
    assert!(first.is_err());
    *fake.fail.lock().unwrap() = false;
    h.ok("brainstorm.send", ask(&w)).await;
}

#[tokio::test]
async fn limits_count_characters_and_long_titles_are_cut_to_what_can_be_saved() {
    let (h, fake, w) = setup().await;
    *fake.title.lock().unwrap() = "é".repeat(300);
    let out = h
        .ok(
            "brainstorm.send",
            json!({ "workspace_id": w, "message": "é".repeat(8000) }),
        )
        .await;
    assert_eq!(
        out["tasks"][0]["title"].as_str().unwrap().chars().count(),
        200
    );
}

#[tokio::test]
async fn nothing_leaves_the_mac_until_the_owner_allows_it() {
    let (h, fake, w) = setup().await;
    h.ok(
        "settings.update",
        json!({ "key": "brainstorm_consent", "value": false }),
    )
    .await;
    assert_eq!(
        h.err(&h.ui, "brainstorm.send", ask(&w)).await,
        Code::RequiresUserAction
    );
    assert!(fake.calls.lock().unwrap().is_empty());
}
