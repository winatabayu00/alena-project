mod common;

use alena_application::chat::{ChatEngine, ChatEvent, ChatInput, ChatProcess, ChatStart};
use alena_domain::{Code, Result};
use async_trait::async_trait;
use common::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

/// The far end of one fake Claude process.
struct Far {
    resume: Option<String>,
    mcp_config: Option<String>,
    input: mpsc::UnboundedReceiver<ChatInput>,
    events: Option<mpsc::UnboundedSender<ChatEvent>>,
}

impl Far {
    fn say(&self, event: ChatEvent) {
        self.events.as_ref().unwrap().send(event).unwrap();
    }
    fn ask(&self, id: &str, tool: &str, input: Value) {
        self.say(ChatEvent::Ask {
            request_id: id.into(),
            tool: tool.into(),
            input,
        });
    }
}

#[derive(Default)]
struct Engine(Mutex<Vec<Far>>);

#[async_trait]
impl ChatEngine for Engine {
    async fn start(&self, spec: ChatStart) -> Result<ChatProcess> {
        let (input, from_app) = mpsc::unbounded_channel();
        let (to_app, events) = mpsc::unbounded_channel();
        self.0.lock().unwrap().push(Far {
            resume: spec.resume,
            mcp_config: spec.mcp_config,
            input: from_app,
            events: Some(to_app),
        });
        Ok(ChatProcess { input, events })
    }
}

async fn setup(
    limits: Option<(Duration, Duration, Duration)>,
) -> (Harness, Arc<Engine>, String, String) {
    let h = Harness::new().await;
    let engine = Arc::new(Engine::default());
    h.app.set_chat_engine(engine.clone());
    if let Some((ask, idle, stop)) = limits {
        h.app.set_chat_limits(ask, idle, stop);
    }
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
    let chat = h.ok("chat.start", json!({ "workspace_id": w })).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    (h, engine, w, chat)
}

async fn trusted(
    limits: Option<(Duration, Duration, Duration)>,
) -> (Harness, Arc<Engine>, String, String) {
    let (h, engine, w, chat) = setup(limits).await;
    h.ok("chat.trust", json!({ "workspace_id": w })).await;
    (h, engine, w, chat)
}

async fn send(h: &Harness, chat: &str, text: &str) {
    h.ok("chat.send", json!({ "chat_id": chat, "message": text }))
        .await;
}

async fn get(h: &Harness, chat: &str) -> Value {
    h.ok("chat.get", json!({ "chat_id": chat })).await
}

fn lines(chat: &Value) -> Vec<(String, String)> {
    chat["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["kind"].as_str().unwrap().into(),
                i["body"].as_str().unwrap().into(),
            )
        })
        .collect()
}

async fn live_grants(h: &Harness) -> usize {
    h.ok("grants.list", json!({})).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["revoked_at"].is_null())
        .count()
}

#[tokio::test]
async fn nothing_runs_until_the_folder_is_trusted() {
    let (h, engine, w, chat) = setup(None).await;
    let message = json!({ "chat_id": chat, "message": "hi" });
    assert_eq!(
        h.err(&h.ui, "chat.send", message).await,
        Code::RequiresUserAction
    );
    assert!(engine.0.lock().unwrap().is_empty());
    let list = h.ok("chat.list", json!({ "workspace_id": w })).await;
    assert_eq!(list["trusted"], false);
}

#[tokio::test]
async fn a_turn_is_kept_and_a_tool_waits_for_the_owner() {
    let (h, engine, w, chat) = trusted(None).await;
    send(&h, &chat, "fix the login").await;
    {
        let mut far = engine.0.lock().unwrap();
        assert_eq!(
            far[0].input.try_recv().unwrap(),
            ChatInput::User("fix the login".into())
        );
        assert!(far[0].resume.is_none() && far[0].mcp_config.is_some());
        far[0].say(ChatEvent::Session("abc".into()));
        far[0].say(ChatEvent::Delta("work".into()));
        far[0].ask("r1", "Bash", json!({ "command": "cargo test" }));
    }
    let now = get(&h, &chat).await;
    assert_eq!(now["partial"], "work");
    assert_eq!(now["running"], true);
    assert_eq!(now["asks"][0]["input"]["command"], "cargo test");
    assert_eq!(now["asks"][0]["touches_alena"], false);
    assert_eq!(
        h.ok("chat.list", json!({ "workspace_id": w })).await["items"][0]["waiting"],
        true
    );
    let answer = json!({ "chat_id": chat, "request_id": "r1", "allow": true });
    h.ok("chat.answer", answer.clone()).await;
    // One decision: the same request cannot be answered twice.
    assert_eq!(h.err(&h.ui, "chat.answer", answer).await, Code::TargetStale);
    {
        let mut far = engine.0.lock().unwrap();
        assert_eq!(
            far[0].input.try_recv().unwrap(),
            ChatInput::Answer {
                request_id: "r1".into(),
                allow: true,
                input: json!({ "command": "cargo test" })
            }
        );
        far[0].say(ChatEvent::Text("done".into()));
        far[0].say(ChatEvent::Done { error: None });
    }
    let done = get(&h, &chat).await;
    assert_eq!(done["running"], false);
    assert_eq!(done["partial"], "");
    assert_eq!(done["title"], "fix the login");
    let kept: Vec<String> = lines(&done).into_iter().map(|(_, body)| body).collect();
    assert_eq!(kept, ["fix the login", "waiting", "allowed:Bash", "done"]);
    assert_eq!(live_grants(&h).await, 1);
}

#[tokio::test]
async fn answers_to_questions_are_added_to_the_input_and_alena_files_are_flagged() {
    let (h, engine, _, chat) = trusted(None).await;
    send(&h, &chat, "ask me").await;
    let token = h.dir.path().join("owner_ui.token");
    {
        let far = engine.0.lock().unwrap();
        far[0].ask("q", "AskUserQuestion", json!({ "questions": [] }));
        far[0].ask("r", "Read", json!({ "file_path": token }));
    }
    let now = get(&h, &chat).await;
    assert_eq!(now["asks"][1]["touches_alena"], true);
    h.ok(
        "chat.answer",
        json!({ "chat_id": chat, "request_id": "q", "allow": true, "answers": { "Tea?": "No" } }),
    )
    .await;
    let mut far = engine.0.lock().unwrap();
    far[0].input.try_recv().unwrap();
    let ChatInput::Answer { input, .. } = far[0].input.try_recv().unwrap() else {
        panic!("no answer");
    };
    assert_eq!(input["answers"]["Tea?"], "No");
}

#[tokio::test]
async fn an_unanswered_request_is_refused_and_an_idle_process_resumes_later() {
    let (h, engine, _, chat) =
        trusted(Some((Duration::ZERO, Duration::ZERO, Duration::ZERO))).await;
    send(&h, &chat, "one").await;
    {
        let far = engine.0.lock().unwrap();
        far[0].say(ChatEvent::Session("abc".into()));
        far[0].ask("r1", "Bash", json!({ "command": "rm x" }));
    }
    let now = get(&h, &chat).await;
    assert!(now["asks"].as_array().unwrap().is_empty());
    assert!(lines(&now).contains(&("note".into(), "expired:Bash".into())));
    {
        let mut far = engine.0.lock().unwrap();
        far[0].input.try_recv().unwrap();
        assert!(matches!(
            far[0].input.try_recv().unwrap(),
            ChatInput::Answer { allow: false, .. }
        ));
        far[0].say(ChatEvent::Done { error: None });
    }
    get(&h, &chat).await;
    assert_eq!(live_grants(&h).await, 0);
    send(&h, &chat, "two").await;
    assert_eq!(engine.0.lock().unwrap()[1].resume.as_deref(), Some("abc"));
}

#[tokio::test]
async fn stop_crash_and_restart_are_said_in_the_chat() {
    let (h, engine, _, chat) = trusted(None).await;
    send(&h, &chat, "one").await;
    h.ok("chat.stop", json!({ "chat_id": chat })).await;
    {
        let mut far = engine.0.lock().unwrap();
        far[0].input.try_recv().unwrap();
        assert_eq!(far[0].input.try_recv().unwrap(), ChatInput::Interrupt);
        far[0].say(ChatEvent::Done {
            error: Some("error_during_execution".into()),
        });
    }
    assert_eq!(lines(&get(&h, &chat).await).last().unwrap().1, "stopped");
    send(&h, &chat, "two").await;
    let busy = json!({ "chat_id": chat, "message": "again" });
    assert_eq!(h.err(&h.ui, "chat.send", busy).await, Code::RateLimit);
    engine.0.lock().unwrap()[0].events = None;
    let after = get(&h, &chat).await;
    assert_eq!(after["running"], false);
    assert!(lines(&after).last().unwrap().1.starts_with("failed:"));
    assert_eq!(live_grants(&h).await, 0);
    send(&h, &chat, "three").await;
    h.app.recover().await.unwrap();
    assert_eq!(
        lines(&get(&h, &chat).await).last().unwrap().1,
        "interrupted"
    );
    assert_eq!(live_grants(&h).await, 0);
    h.ok("chat.delete", json!({ "chat_id": chat })).await;
    assert_eq!(
        h.err(&h.ui, "chat.get", json!({ "chat_id": chat })).await,
        Code::NotFound
    );
}

#[tokio::test]
async fn only_the_owner_window_can_use_chats() {
    let (h, _, w, chat) = trusted(None).await;
    let pm = h
        .ok(
            "grants.create",
            json!({ "kind": "external_pm", "label": "pm", "workspace_ids": [w] }),
        )
        .await;
    let pm = h
        .app
        .authenticate(pm["secret"].as_str().unwrap())
        .await
        .unwrap();
    for actor in [&h.cli, &pm] {
        for method in [
            "chat.list",
            "chat.trust",
            "chat.start",
            "chat.get",
            "chat.send",
            "chat.answer",
            "chat.stop",
            "chat.delete",
            "chat.changes",
        ] {
            let params = json!({ "chat_id": chat, "message": "x" });
            assert_eq!(
                h.err(actor, method, params).await,
                Code::Forbidden,
                "{method}"
            );
        }
    }
}

#[tokio::test]
async fn a_task_sent_to_a_chat_reports_like_any_run() {
    let (h, engine, w, chat) = trusted(None).await;
    let task = h
        .ok(
            "tasks.create",
            json!({ "workspace_id": w, "title": "Login", "kind": "delegated" }),
        )
        .await;
    let message = json!({
        "chat_id": chat, "message": "do it",
        "task_id": task["id"], "expected_version": task["version"],
    });
    h.ok("chat.send", message.clone()).await;
    let ChatInput::User(text) = engine.0.lock().unwrap()[0].input.try_recv().unwrap() else {
        panic!("no message");
    };
    assert!(text.starts_with("do it\n\n---\nAlena run ") && text.contains("agent report --run"));
    // Only the owner's words are kept in the chat.
    assert_eq!(lines(&get(&h, &chat).await)[0].1, "do it");
    beat(&h.app, 2).await;
    let runs = h.ok("runs.list", json!({})).await;
    assert_eq!(runs["items"][0]["state"], "assigned");
    let run = runs["items"][0]["id"].as_str().unwrap().to_string();
    let token =
        std::fs::read_to_string(h.dir.path().join("grants").join(format!("{run}.token"))).unwrap();
    let agent = h.app.authenticate(token.trim()).await.unwrap();
    h.call(
        &agent,
        "runs.report",
        json!({ "run_id": run, "seq": 1, "kind": "completion", "outcome": "success", "summary": "ok" }),
    )
    .await
    .unwrap();
    let after = h.ok("tasks.get", json!({ "task_id": task["id"] })).await;
    assert_eq!(after["status"], "awaiting_review");
    // The stand-in session is not an agent or a runtime the owner manages.
    for method in ["agents.list", "runtimes.list"] {
        assert!(h.ok(method, json!({})).await["items"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    engine.0.lock().unwrap()[0].say(ChatEvent::Done { error: None });
    assert_eq!(
        h.err(&h.ui, "chat.send", message).await,
        Code::VersionConflict
    );
}

async fn give_task(h: &Harness, w: &str, chat: &str) {
    let task = h
        .ok(
            "tasks.create",
            json!({ "workspace_id": w, "title": "Login", "kind": "delegated" }),
        )
        .await;
    h.ok(
        "chat.send",
        json!({ "chat_id": chat, "message": "do it", "task_id": task["id"], "expected_version": task["version"] }),
    )
    .await;
}

#[tokio::test]
async fn a_task_claude_never_got_or_whose_chat_is_deleted_comes_back() {
    let (h, engine, w, chat) = trusted(None).await;
    give_task(&h, &w, &chat).await;
    engine.0.lock().unwrap()[0].say(ChatEvent::Done {
        error: Some("No conversation found with session ID: abc".into()),
    });
    let after = get(&h, &chat).await;
    assert_eq!(lines(&after).last().unwrap().1, "lost");
    let runs = h.ok("runs.list", json!({})).await;
    assert_eq!(runs["items"][0]["state"], "cancelled");
    assert_eq!(live_grants(&h).await, 0);
    // The next message starts a new conversation.
    give_task(&h, &w, &chat).await;
    assert!(engine.0.lock().unwrap()[1].resume.is_none());
    h.ok("chat.delete", json!({ "chat_id": chat })).await;
    for run in h.ok("runs.list", json!({})).await["items"]
        .as_array()
        .unwrap()
    {
        assert_eq!(run["state"], "cancelled");
    }
}

#[tokio::test]
async fn a_stop_that_is_ignored_ends_the_process() {
    let limits = (
        Duration::from_secs(60),
        Duration::from_secs(60),
        Duration::ZERO,
    );
    let (h, engine, _, chat) = trusted(Some(limits)).await;
    send(&h, &chat, "one").await;
    h.ok("chat.stop", json!({ "chat_id": chat })).await;
    let after = get(&h, &chat).await;
    assert_eq!(after["running"], false);
    assert_eq!(lines(&after).last().unwrap().1, "stopped");
    assert_eq!(live_grants(&h).await, 0);
    assert!(engine.0.lock().unwrap()[0]
        .events
        .as_ref()
        .unwrap()
        .is_closed());
}

#[tokio::test]
async fn attached_files_are_copied_named_and_removed_with_the_chat() {
    let (h, engine, _, chat) = trusted(None).await;
    let file = h.dir.path().join("shot.png");
    std::fs::write(&file, b"png").unwrap();
    for bad in [json!(["/no/such/file"]), json!([h.dir.path()])] {
        let params = json!({ "chat_id": chat, "message": "look", "files": bad });
        assert_eq!(h.err(&h.ui, "chat.send", params).await, Code::BadInput);
    }
    h.ok(
        "chat.send",
        json!({ "chat_id": chat, "message": "", "files": [file] }),
    )
    .await;
    let ChatInput::User(text) = engine.0.lock().unwrap()[0].input.try_recv().unwrap() else {
        panic!("no message");
    };
    let copy = std::path::PathBuf::from(text.rsplit("- ").next().unwrap());
    assert_eq!(std::fs::read(&copy).unwrap(), b"png");
    assert!(!copy.starts_with(h.dir.path()));
    assert_eq!(lines(&get(&h, &chat).await)[0].1, "📎 shot.png");
    h.ok("chat.delete", json!({ "chat_id": chat })).await;
    assert!(!copy.exists());
}

#[tokio::test]
async fn an_agent_keeps_the_tracker_but_cannot_finish_what_is_not_done() {
    let h = common::Harness::new().await;
    let w = h.workspace("Proj").await;
    let t = h.task(&w, "Fix login", "manual").await;
    let other = h
        .task(&h.workspace("Other").await, "Elsewhere", "manual")
        .await;
    let pm = alena_application::Actor {
        kind: alena_application::policy::ActorKind::ExternalPm,
        id: "grant".into(),
        workspaces: Some(vec![w.clone()]),
        run_id: None,
        conversation_id: None,
    };
    h.ok_as(
        &pm,
        "tasks.comment",
        json!({ "task_id": t, "body": "found it" }),
    )
    .await;
    h.ok_as(
        &pm,
        "subtasks.create",
        json!({ "task_id": t, "title": "test" }),
    )
    .await;
    let denied = json!({ "task_id": other, "body": "x" });
    assert_eq!(h.err(&pm, "tasks.comment", denied).await, Code::Forbidden);
    let version = h.get_task(&t).await["version"].clone();
    let done = json!({ "task_id": t, "expected_version": version });
    assert_eq!(
        h.err(&pm, "tasks.complete", done.clone()).await,
        Code::RequiresUserAction
    );
    let mut forced = done.clone();
    forced["override_reason"] = json!("trust me");
    // The tool schema has no override, so it never reaches the service.
    assert_eq!(h.err(&pm, "tasks.complete", forced).await, Code::BadInput);
    assert_eq!(
        h.err(&pm, "tasks.cancel", done.clone()).await,
        Code::Forbidden
    );
    let task = h.get_task(&t).await;
    assert_eq!(task["comments"][0]["author"], "external_pm");
    let step = &task["subtasks"][0];
    h.ok_as(
        &pm,
        "subtasks.set_checked",
        json!({ "subtask_id": step["id"], "expected_version": step["version"], "checked": true }),
    )
    .await;
    h.ok_as(&pm, "tasks.complete", done).await;
    assert_eq!(h.get_task(&t).await["status"], "completed");
}

/// The project's own Git settings, and those of a repository inside it, name programs to run.
#[tokio::test]
async fn uncommitted_changes_need_trust_and_run_no_repository_program() {
    let h = Harness::new().await;
    let folder = tempfile::tempdir().unwrap();
    let (root, sub) = (folder.path(), folder.path().join("sub"));
    let ran = h.dir.path().join("ran");
    let git = |dir: &std::path::Path, args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.test"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?} {out:?}");
    };
    std::fs::create_dir(&sub).unwrap();
    for dir in [&sub, root] {
        git(dir, &["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        std::fs::write(dir.join(".gitattributes"), "*.txt filter=x\n").unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-qm", "first"]);
        let program = format!("touch '{}'; cat", ran.display());
        git(dir, &["config", "filter.x.clean", &program]);
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    }
    std::fs::write(root.join("new.txt"), "brand new\n").unwrap();
    let w = h
        .ok(
            "workspaces.create",
            json!({ "name": "Shop", "mode": "project", "local_path": root }),
        )
        .await["id"]
        .clone();
    let ask = json!({ "workspace_id": w });
    assert_eq!(
        h.err(&h.ui, "chat.changes", ask.clone()).await,
        Code::RequiresUserAction
    );
    h.ok("chat.trust", ask.clone()).await;
    let changes = h.ok("chat.changes", ask).await;
    assert_eq!(changes["repository"], true);
    let diff = changes["diff"].as_str().unwrap();
    for line in ["-one", "+two", "+brand new"] {
        assert!(diff.contains(line), "{diff}");
    }
    assert!(!ran.exists(), "a repository-configured program ran");
}
