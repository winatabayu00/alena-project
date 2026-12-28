//! Shared harness: a real `App` on a temporary database with a scripted runtime and model.
#![allow(dead_code)]

use alena_application::provider::*;
use alena_application::runtime::*;
use alena_application::{Actor, ActorKind, App};
use alena_domain::{AppError, Code, Result, RuntimeState};
use async_trait::async_trait;
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct Runtime {
    pub agents: Vec<AgentObservation>,
    pub opened: Vec<(String, String)>,
    /// The MCP config file each opened agent was started with.
    pub mcp_configs: Vec<String>,
    pub open_fails: bool,
    pub sent: Vec<(String, String)>,
    pub verified: bool,
    pub offline: bool,
    pub delivery: Option<Delivery>,
    pub probe_delay_ms: u64,
    pub adapters: usize,
}

pub type Shared = Arc<Mutex<Runtime>>;

struct Adapter(Shared);

#[async_trait]
impl RuntimeAdapter for Adapter {
    async fn probe(&self) -> Result<RuntimeInfo> {
        let delay = self.0.lock().unwrap().probe_delay_ms;
        tokio::time::sleep(Duration::from_millis(delay)).await;
        let r = self.0.lock().unwrap();
        if r.offline {
            return Err(alena_domain::AppError::new(
                Code::AdapterUnavailable,
                "offline",
            ));
        }
        Ok(RuntimeInfo {
            version: "test".into(),
            protocol: 1,
            verified: r.verified,
        })
    }
    async fn snapshot(&self) -> Result<Snapshot> {
        let r = self.0.lock().unwrap();
        if r.offline {
            return Err(alena_domain::AppError::new(
                Code::AdapterUnavailable,
                "offline",
            ));
        }
        Ok(Snapshot {
            workspaces: vec![("w1".into(), "Project".into())],
            agents: r.agents.clone(),
        })
    }
    async fn wait_for_change(&self, _: &[String]) -> Result<()> {
        tokio::time::sleep(Duration::from_millis(50)).await;
        Ok(())
    }
    async fn prompt(&self, pane: &str, text: &str) -> Delivery {
        let mut r = self.0.lock().unwrap();
        r.sent.push((pane.into(), text.into()));
        r.delivery.clone().unwrap_or(Delivery::Sent)
    }
    async fn open_project(&self, path: &str, label: &str, mcp_config: &str) -> Result<String> {
        self.0
            .lock()
            .unwrap()
            .opened
            .push((path.into(), label.into()));
        self.0.lock().unwrap().mcp_configs.push(mcp_config.into());
        if self.0.lock().unwrap().open_fails {
            return Err(AppError::new(Code::AdapterUnavailable, "herdr went away"));
        }
        Ok("w1".into())
    }
    async fn screen(&self, pane: &str) -> Result<String> {
        Ok(format!("screen of {pane}"))
    }
    async fn focus(&self, _: &str) -> Result<()> {
        Ok(())
    }
}

struct Factory(Shared);

impl AdapterFactory for Factory {
    fn discover(&self) -> Vec<Endpoint> {
        vec![]
    }
    fn create(&self, _: &Endpoint) -> Result<Arc<dyn RuntimeAdapter>> {
        self.0.lock().unwrap().adapters += 1;
        Ok(Arc::new(Adapter(self.0.clone())))
    }
}

pub fn agent(pane: &str, terminal: &str, state: RuntimeState) -> AgentObservation {
    AgentObservation {
        external_workspace_id: "w1".into(),
        pane_id: pane.into(),
        terminal_id: terminal.into(),
        agent: "claude".into(),
        session_ref: Some(format!("session-{terminal}")),
        name: Some("Worker".into()),
        state,
        cwd: Some("/tmp/project".into()),
    }
}

/// Model turns to play back, plus what the model was shown.
#[derive(Default)]
pub struct Model {
    pub steps: VecDeque<std::result::Result<Step, ProviderError>>,
    pub prompts: Vec<(String, String, Vec<String>)>,
    pub results: Vec<(bool, String)>,
    /// Text the next step streams, and what it then waits for.
    pub stream: Option<(String, Arc<tokio::sync::Notify>)>,
}

pub struct Provider(pub Arc<Mutex<Model>>);

struct Turn(Arc<Mutex<Model>>, Option<Sink>);

#[async_trait]
impl Session for Turn {
    fn listen(&mut self, on_text: Sink) {
        self.1 = Some(on_text);
    }

    async fn step(&mut self, results: Vec<ToolOutput>) -> std::result::Result<Step, ProviderError> {
        let stream = self.0.lock().unwrap().stream.take();
        if let (Some((text, go)), Some(sink)) = (stream, &self.1) {
            sink(&text);
            go.notified().await;
        }
        let mut m = self.0.lock().unwrap();
        m.results
            .extend(results.into_iter().map(|r| (r.is_error, r.content)));
        m.steps
            .pop_front()
            .unwrap_or_else(|| Ok(Step::Reply("done".into())))
    }
}

impl AssistantProvider for Provider {
    fn check(&self, model: Option<String>) -> alena_application::provider::Check<'_> {
        Box::pin(async move { Ok(model.unwrap_or_else(|| "fake-model".into())) })
    }

    fn start(&self, p: Prompt) -> std::result::Result<Box<dyn Session>, ProviderError> {
        let tools = p.tools.iter().map(|t| t.name.clone()).collect();
        let history: String = p.history.iter().map(|h| h.1.as_str()).collect();
        self.0
            .lock()
            .unwrap()
            .prompts
            .push((p.system, format!("{history}{}", p.user), tools));
        Ok(Box::new(Turn(self.0.clone(), None)))
    }
    fn set_key(&self, _: Option<&str>) -> Result<()> {
        Ok(())
    }
    fn credential_source(&self) -> &'static str {
        "test"
    }
}

pub struct Harness {
    pub app: Arc<App>,
    pub dir: tempfile::TempDir,
    pub runtime: Shared,
    pub model: Arc<Mutex<Model>>,
    pub ui: Actor,
    pub cli: Actor,
}

static KEY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn key() -> String {
    format!(
        "test-key-{:08}",
        KEY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

pub async fn open(dir: &std::path::Path, runtime: &Shared, model: &Arc<Mutex<Model>>) -> Arc<App> {
    let app = Arc::new(App::open(dir.to_path_buf()).await.unwrap());
    app.set_factory(Arc::new(Factory(runtime.clone())));
    app.set_provider(Arc::new(Provider(model.clone())));
    app
}

/// Heartbeats, with time for the sends that each one starts in the background.
pub async fn beat(app: &Arc<App>, times: usize) {
    for _ in 0..times {
        app.tick().await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

impl Harness {
    pub async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let runtime: Shared = Default::default();
        runtime.lock().unwrap().verified = true;
        let model: Arc<Mutex<Model>> = Default::default();
        let app = open(dir.path(), &runtime, &model).await;
        Harness {
            app,
            dir,
            runtime,
            model,
            ui: Actor::owner(ActorKind::OwnerUi),
            cli: Actor::owner(ActorKind::OwnerCli),
        }
    }

    /// Call as `actor`, adding an idempotency key when the caller gave none.
    pub async fn call(&self, actor: &Actor, method: &str, mut params: Value) -> Result<Value> {
        let read = [
            "list", "links", "get", "daily", "health", "discover", "preview", "status", "search",
        ];
        if !read.contains(&method.rsplit('.').next().unwrap())
            && params.get("idempotency_key").is_none()
        {
            params["idempotency_key"] = json!(key());
        }
        self.app.execute(actor, method, params).await
    }

    pub async fn ok(&self, method: &str, params: Value) -> Value {
        match self.call(&self.ui, method, params).await {
            Ok(v) => v,
            Err(e) => panic!("{method}: {e:?}"),
        }
    }

    pub async fn ok_as(&self, actor: &Actor, method: &str, params: Value) -> Value {
        self.call(actor, method, params)
            .await
            .unwrap_or_else(|e| panic!("{method}: {e:?}"))
    }

    pub async fn err(&self, actor: &Actor, method: &str, params: Value) -> Code {
        self.call(actor, method, params)
            .await
            .expect_err(method)
            .code
    }

    pub async fn workspace(&self, name: &str) -> String {
        let w = self
            .ok(
                "workspaces.create",
                json!({ "name": name, "mode": "project", "timezone": "Asia/Jakarta" }),
            )
            .await;
        w["id"].as_str().unwrap().into()
    }

    pub async fn task(&self, workspace: &str, title: &str, kind: &str) -> String {
        let t = self
            .ok(
                "tasks.create",
                json!({ "workspace_id": workspace, "title": title, "kind": kind }),
            )
            .await;
        t["id"].as_str().unwrap().into()
    }

    pub async fn get_task(&self, id: &str) -> Value {
        self.ok("tasks.get", json!({ "task_id": id })).await
    }

    pub async fn tick_until<F: Fn(&Value) -> bool>(
        &self,
        method: &str,
        params: Value,
        done: F,
    ) -> Value {
        for _ in 0..200 {
            self.app.tick().await.unwrap();
            let v = self.ok(method, params.clone()).await;
            if done(&v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!(
            "condition on {method} never held: {}",
            self.ok(method, params).await
        );
    }

    /// Connect the fake runtime, link a workspace and return the first agent.
    pub async fn connect(&self, workspace: &str) -> Value {
        if self.runtime.lock().unwrap().agents.is_empty() {
            self.runtime.lock().unwrap().agents = vec![agent("p1", "t1", RuntimeState::Idle)];
        }
        let c = self
            .ok(
                "runtimes.connect",
                json!({ "name": "fake", "endpoint": "/tmp/fake.sock" }),
            )
            .await;
        self.ok("workspaces.link_runtime", json!({ "workspace_id": workspace, "connection_id": c["id"], "external_workspace_id": "w1" })).await;
        let list = self
            .tick_until("agents.list", json!({}), |v| {
                v["items"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|a| a["fresh"] == json!(true)))
            })
            .await;
        list["items"][0].clone()
    }

    /// A delegated task dispatched to the fake agent. Returns (task_id, run_id, agent bridge actor).
    pub async fn dispatch(&self, workspace: &str) -> (String, String, Actor) {
        let target = self.connect(workspace).await;
        let task = self.task(workspace, "Delegated work", "delegated").await;
        let version = self.get_task(&task).await["version"].clone();
        let d = self.ok("runs.dispatch", json!({
            "task_id": task, "target_session_id": target["id"], "prompt": "Do the work",
            "expected_version": version, "target_fingerprint": target["target_fingerprint"], "owner_confirmation": "owner-click",
        })).await;
        let run: String = d["run_id"].as_str().unwrap().into();
        self.tick_until("runs.get", json!({ "run_id": run }), |_| {
            !self.runtime.lock().unwrap().sent.is_empty()
        })
        .await;
        let token =
            std::fs::read_to_string(self.dir.path().join("grants").join(format!("{run}.token")))
                .unwrap();
        let bridge = self.app.authenticate(token.trim()).await.unwrap();
        (task, run, bridge)
    }

    /// Enroll a software key standing in for the Secure Enclave key.
    pub async fn owner_key(&self) -> SigningKey {
        let signing = SigningKey::from_slice(&[7u8; 32]).unwrap();
        let public = hex::encode(signing.verifying_key().to_sec1_point(false).as_bytes());
        self.ok("security.enroll_owner_key", json!({ "public_key": public }))
            .await;
        signing
    }
}

pub fn sign(key: &SigningKey, message: &str) -> String {
    let s: Signature = key.sign(message.as_bytes());
    hex::encode(s.to_der().as_bytes())
}
