//! QA42: one daemon per data folder, and a stale socket does not block the next start.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn start(home: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_alenad"))
        .env("ALENA_HOME", home)
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn connects(home: &Path) -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        if std::os::unix::net::UnixStream::connect(home.join("alenad.sock")).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn a_second_daemon_exits_and_a_crash_leaves_nothing_stuck() {
    let dir = tempfile::Builder::new()
        .prefix("al")
        .tempdir_in("/tmp")
        .unwrap();
    let mut first = start(dir.path());
    assert!(connects(dir.path()));
    let mut second = start(dir.path());
    assert!(
        second.wait().unwrap().success(),
        "the second instance steps aside"
    );
    assert!(first.try_wait().unwrap().is_none());
    // Kill without cleanup: the socket file stays behind.
    first.kill().unwrap();
    first.wait().unwrap();
    assert!(dir.path().join("alenad.sock").exists());
    let mut third = start(dir.path());
    assert!(connects(dir.path()));
    third.kill().unwrap();
    third.wait().unwrap();
}
