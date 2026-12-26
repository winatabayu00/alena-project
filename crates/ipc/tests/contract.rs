//! Wire contract: handshake, auth, limits, subscriptions and the documented examples (QA09, QA39, QA42, QA45).

use alena_application::App;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;

struct Server {
    app: Arc<App>,
    dir: tempfile::TempDir,
}

struct Conn {
    r: BufReader<OwnedReadHalf>,
    w: OwnedWriteHalf,
}

impl Conn {
    async fn raw(&mut self, bytes: &[u8]) -> Option<Value> {
        self.w.write_all(bytes).await.ok()?;
        self.next().await
    }
    async fn next(&mut self) -> Option<Value> {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_secs(5), self.r.read_line(&mut line))
            .await
            .expect("no reply")
            .ok()?;
        (n > 0).then(|| serde_json::from_str(&line).unwrap())
    }
    async fn call(&mut self, method: &str, params: Value) -> Value {
        let line = format!(
            "{}\n",
            json!({ "jsonrpc": "2.0", "id": "1", "method": method, "params": params })
        );
        self.raw(line.as_bytes()).await.expect(method)
    }
}

impl Server {
    async fn start() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("al")
            .tempdir_in("/tmp")
            .unwrap();
        let app = Arc::new(App::open(dir.path().to_path_buf()).await.unwrap());
        tokio::spawn(alena_ipc::serve(app.clone()));
        for _ in 0..100 {
            if alena_ipc::socket_path(dir.path()).exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Server { app, dir }
    }
    async fn connect(&self) -> Conn {
        let (r, w) = UnixStream::connect(alena_ipc::socket_path(self.dir.path()))
            .await
            .unwrap()
            .into_split();
        Conn {
            r: BufReader::new(r),
            w,
        }
    }
    fn token(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("owner_ui.token")).unwrap()
    }
    async fn hello(&self) -> Conn {
        let mut c = self.connect().await;
        let out = c.call("session.hello", json!({ "protocol_version": "1.0", "client_kind": "owner_ui", "token": self.token().trim() })).await;
        assert!(out.get("result").is_some(), "{out}");
        c
    }
}

fn code(v: &Value) -> &str {
    v["error"]["data"]["error_code"].as_str().unwrap_or("")
}

#[tokio::test]
async fn socket_is_private_and_needs_a_valid_hello() {
    use std::os::unix::fs::PermissionsExt;
    let s = Server::start().await;
    for (path, mode) in [
        (s.dir.path().to_path_buf(), 0o700),
        (alena_ipc::socket_path(s.dir.path()), 0o600),
    ] {
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            mode
        );
    }
    let mut c = s.connect().await;
    assert_eq!(
        code(&c.call("tasks.list", json!({})).await),
        "AUTH_REQUIRED"
    );
    let bad = c
        .call(
            "session.hello",
            json!({ "protocol_version": "1.0", "client_kind": "owner_ui", "token": "wrong" }),
        )
        .await;
    assert_eq!(code(&bad), "AUTH_REQUIRED");
    // QA45: a client speaking another major version is refused before it can write.
    let newer = c.call("session.hello", json!({ "protocol_version": "2.0", "client_kind": "owner_ui", "token": s.token().trim() })).await;
    assert!(newer.get("error").is_some(), "{newer}");
    assert_eq!(
        code(&c.call("tasks.list", json!({})).await),
        "AUTH_REQUIRED"
    );
}

#[tokio::test]
async fn qa39_garbage_and_oversized_frames_do_not_stop_the_daemon() {
    let s = Server::start().await;
    let mut c = s.hello().await;
    for junk in ["not json\n", "{\"jsonrpc\":\"2.0\"\n", "[]\n", "\n"] {
        let out = c.raw(junk.as_bytes()).await.expect(junk);
        assert_eq!(code(&out), "BAD_INPUT", "{junk:?}");
    }
    let mut huge = vec![b'a'; alena_protocol::MAX_FRAME + 10];
    huge.push(b'\n');
    let mut big = s.hello().await;
    let _ = big.w.write_all(&huge).await;
    if let Some(out) = big.next().await {
        assert_eq!(code(&out), "BAD_INPUT");
    }
    // Pseudo-random bytes must never take the server down.
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..300 {
        let mut frame: Vec<u8> = (0..seed % 64 + 1)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                b"{}[]\":,abc0123\\ "[(seed % 16) as usize]
            })
            .collect();
        frame.push(b'\n');
        let mut fuzz = s.hello().await;
        assert!(fuzz.raw(&frame).await.is_some());
    }
    assert!(s.hello().await.call("system.health", json!({})).await["result"]["daemon"] == "ok");
}

#[tokio::test]
async fn qa09_subscribers_replay_from_their_cursor() {
    let s = Server::start().await;
    let mut c = s.hello().await;
    let made = c
        .call(
            "workspaces.create",
            json!({ "name": "W", "mode": "project", "idempotency_key": "sub-ws-0001" }),
        )
        .await;
    assert!(made.get("result").is_some(), "{made}");
    let mut sub = s.hello().await;
    let first = sub
        .call("events.subscribe", json!({ "after_seq": 0 }))
        .await;
    assert!(first.get("result").is_some(), "{first}");
    let event = sub.next().await.unwrap();
    assert_eq!(event["method"], "event");
    c.call(
        "workspaces.create",
        json!({ "name": "Live", "mode": "project", "idempotency_key": "sub-ws-0002" }),
    )
    .await;
    loop {
        let next = sub.next().await.unwrap();
        if next["method"] == "event" {
            assert!(
                next["params"]["seq"].as_i64() > event["params"]["seq"].as_i64(),
                "{next}"
            );
            break;
        }
    }
    let mut ahead = s.hello().await;
    let gap = ahead
        .call(
            "events.subscribe",
            json!({ "after_seq": 10_000, "epoch": "old" }),
        )
        .await;
    let notice = if gap.get("error").is_some() {
        gap
    } else {
        ahead.next().await.unwrap()
    };
    assert!(
        notice.to_string().to_lowercase().contains("resync") || notice.get("error").is_some(),
        "{notice}"
    );
    drop(s.app);
}

#[tokio::test]
async fn documented_examples_match_the_service_parameters() {
    let examples: Value =
        serde_json::from_str(include_str!("../../../examples/rpc-examples.json")).unwrap();
    let s = Server::start().await;
    let mut checked = 0;
    for flow in examples["flows"].as_array().unwrap() {
        for request in flow["requests"].as_array().unwrap() {
            let method = request["method"].as_str().unwrap();
            let mut c = s.hello().await;
            let out = c.call(method, request["params"].clone()).await;
            // Placeholder ids cannot resolve; unknown methods or fields would be a contract drift.
            let message = out["error"]["message"].as_str().unwrap_or("");
            assert!(
                !message.contains("unknown method")
                    && !message.contains("unknown field")
                    && !message.contains("missing field"),
                "{method}: {message}"
            );
            checked += 1;
        }
    }
    assert!(checked > 5);
}
