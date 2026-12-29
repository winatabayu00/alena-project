//! The listener answers only peers it was told to, and only with a refusal before pairing.

use alena_application::App;
use alena_ipc::{phone::accept, read_frame};
use std::sync::Arc;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

async fn ask(allow: fn(std::net::IpAddr) -> bool, request: &str) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let app = Arc::new(App::open(dir.path().to_path_buf()).await.unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(accept(app, listener, allow));
    let mut stream = TcpStream::connect(address).await.unwrap();
    let _ = stream.write_all(format!("{request}\n").as_bytes()).await;
    read_frame(&mut BufReader::new(stream), 4096)
        .await
        .ok()
        .flatten()
}

#[tokio::test]
async fn other_peers_get_nothing_and_a_stranger_gets_a_refusal() {
    let list = r#"{"method":"tasks.list"}"#;
    assert_eq!(ask(|_| false, list).await, None);
    let reply = ask(|_| true, list).await.unwrap();
    assert!(
        reply.contains("error") && reply.contains("not paired"),
        "{reply}"
    );
}

#[tokio::test]
async fn half_a_minute_of_speech_fits_and_much_more_does_not() {
    // 30 s of 16 kHz 16-bit sound as base64.
    let speech = |bytes: usize| format!(r#"{{"pcm":"{}"}}"#, "A".repeat(bytes));
    let reply = ask(|_| true, &speech(1_280_000)).await.unwrap();
    assert!(reply.contains("error"), "{reply}");
    assert_eq!(ask(|_| true, &speech(3_000_000)).await, None);
}
