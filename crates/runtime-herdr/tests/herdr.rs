//! Captured Herdr 0.9.5 fixtures served by a fake socket (docs/06, QA10–QA14).

use alena_application::runtime::*;
use alena_domain::RuntimeState;
use alena_runtime_herdr::*;
use serde_json::Value;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/../../tests/fixtures/herdr/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
    .trim()
    .to_string()
}

/// Answer every request with the same line; an empty reply just closes.
fn serve(reply: String) -> (tempfile::TempDir, Arc<dyn RuntimeAdapter>) {
    let dir = tempfile::Builder::new()
        .prefix("hd")
        .tempdir_in("/tmp")
        .unwrap();
    let path = dir.path().join("herdr.sock");
    let listener = UnixListener::bind(&path).unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut stream = BufReader::new(stream);
            let mut request = String::new();
            let _ = stream.read_line(&mut request).await;
            if !reply.is_empty() {
                let _ = stream
                    .get_mut()
                    .write_all(format!("{reply}\n").as_bytes())
                    .await;
            }
        }
    });
    let adapter = HerdrFactory::default()
        .create(&Endpoint {
            kind: "herdr".into(),
            name: "t".into(),
            endpoint: path.display().to_string(),
        })
        .unwrap();
    (dir, adapter)
}

#[tokio::test]
async fn snapshot_and_probe_read_the_captured_shapes() {
    let value: Value = serde_json::from_str(&fixture("snapshot_blocked")).unwrap();
    let snapshot = parse_snapshot(&value["result"]).unwrap();
    assert_eq!(snapshot.agents.len(), 1);
    assert_eq!(snapshot.agents[0].state, RuntimeState::Blocked);
    assert!(parse_snapshot(&serde_json::json!({ "snapshot": { "panes": 1 } })).is_err());
    let (_dir, adapter) = serve(fixture("pong"));
    let info = adapter.probe().await.unwrap();
    assert_eq!((info.protocol, info.verified), (22, true));
    let (_dir, other) = serve(fixture("pong").replace("\"protocol\":22", "\"protocol\":99"));
    assert!(
        !other.probe().await.unwrap().verified,
        "a new protocol is read-only"
    );
}

#[tokio::test]
async fn refusals_are_not_sent_and_silence_is_unknown() {
    for name in ["prompt_blocked", "agent_not_found"] {
        let (_dir, adapter) = serve(fixture(name));
        let out = adapter.prompt("w1:p1", "hello").await;
        assert!(matches!(out, Delivery::NotSent(_)), "{name}: {out:?}");
    }
    let (_dir, silent) = serve(String::new());
    assert!(matches!(
        silent.prompt("w1:p1", "hello").await,
        Delivery::Unknown(_)
    ));
    let (_dir, garbage) = serve("{not json".into());
    assert!(matches!(
        garbage.prompt("w1:p1", "hello").await,
        Delivery::Unknown(_)
    ));
}

#[test]
fn only_an_owned_socket_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("herdr.sock");
    std::fs::write(&plain, "x").unwrap();
    let endpoint = Endpoint {
        kind: "herdr".into(),
        name: "t".into(),
        endpoint: plain.display().to_string(),
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    if let Ok(adapter) = HerdrFactory::default().create(&endpoint) {
        assert!(rt.block_on(adapter.probe()).is_err());
        assert!(matches!(
            rt.block_on(adapter.prompt("p", "x")),
            Delivery::NotSent(_)
        ));
    }
}
