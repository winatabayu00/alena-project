//! The listener answers only peers it was told to, and only with a refusal before pairing.

use alena_application::App;
use alena_ipc::{phone::accept, read_frame};
use std::sync::Arc;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

async fn ask(allow: fn(std::net::IpAddr) -> bool) -> Option<String> {
    let dir = tempfile::tempdir().unwrap();
    let app = Arc::new(App::open(dir.path().to_path_buf()).await.unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(accept(app, listener, allow));
    let mut stream = TcpStream::connect(address).await.unwrap();
    let _ = stream.write_all(b"{\"method\":\"tasks.list\"}\n").await;
    read_frame(&mut BufReader::new(stream), 4096)
        .await
        .ok()
        .flatten()
}

#[tokio::test]
async fn other_peers_get_nothing_and_a_stranger_gets_a_refusal() {
    assert_eq!(ask(|_| false).await, None);
    let reply = ask(|_| true).await.unwrap();
    assert!(
        reply.contains("error") && reply.contains("not paired"),
        "{reply}"
    );
}
