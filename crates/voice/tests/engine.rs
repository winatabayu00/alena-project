//! Install verification and worker supervision, with tiny fake assets and a scripted worker.

use alena_application::voice::{Delivery, VoiceEngine};
use alena_voice::{Asset, Engine, Model, Store};
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn asset(dir: &Path, name: &str) -> Asset {
    let bytes = std::fs::read(dir.join(name)).unwrap();
    Asset {
        name: name.into(),
        url: "https://invalid.invalid/".into(),
        sha256: Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        bytes: bytes.len() as u64,
    }
}

fn source(dir: &Path) -> Model {
    std::fs::write(dir.join("m.onnx"), b"weights").unwrap();
    std::fs::write(
        dir.join("m.json"),
        br#"{"espeak":{"voice":"id"},"audio":{"sample_rate":22050},"phoneme_id_map":{"a":[1],"ai":[2]}}"#,
    )
    .unwrap();
    std::fs::create_dir(dir.join("espeak-ng-data")).unwrap();
    std::fs::write(dir.join("espeak-ng-data/id_dict"), b"d").unwrap();
    let tar = std::process::Command::new("/usr/bin/tar")
        .args(["-cjf", "e.tar.bz2", "espeak-ng-data"])
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(tar.success());
    Model {
        id: "fake".into(),
        name: "Fake".into(),
        revision: "r1".into(),
        locale: "id-ID".into(),
        license: "none".into(),
        model: asset(dir, "m.onnx"),
        config: Some(asset(dir, "m.json")),
        espeak: Some(asset(dir, "e.tar.bz2")),
        archive: false,
        hears: false,
        capabilities: Default::default(),
    }
}

/// A worker that answers one request with `reply`, using shell builtins only.
fn script(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("worker.sh");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

struct Setup {
    _dir: tempfile::TempDir,
    data: PathBuf,
    from: String,
    model: Model,
    dir: PathBuf,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("src");
    std::fs::create_dir(&from).unwrap();
    let model = source(&from);
    Setup {
        data: dir.path().join("data"),
        from: from.to_str().unwrap().into(),
        model,
        dir: dir.path().into(),
        _dir: dir,
    }
}

fn engine(s: &Setup, body: &str) -> Engine {
    let store = Store::new(&s.data, vec![s.model.clone()]);
    Engine::with(store, script(&s.dir, body), Duration::from_secs(2))
}

/// `id` of the request in `$line`; keys are sorted, so it comes first.
const ID: &str = r#"id=${line#*:}; id=${id%%,*}"#;

const GOOD: &str = r#"while read -r line; do id=${line#*:}; id=${id%%,*}; echo "{\"id\":$id,\"sample_rate\":22050,\"bytes\":4}"; printf 'abcd'; done"#;

#[tokio::test]
async fn installs_verified_files_and_speaks() {
    let s = setup();
    let e = engine(&s, GOOD);
    let missing = e
        .synthesize("fake", "halo", &Delivery::default())
        .await
        .unwrap_err();
    assert!(
        missing.message.contains("VOICE_MODEL_MISSING"),
        "{missing:?}"
    );
    e.prepare("fake", Some(&s.from)).await.unwrap();
    assert_eq!(e.models().await[0]["installed"], true);
    let dir = s.data.join("voice/models/fake/r1");
    assert_eq!(
        std::fs::read_to_string(dir.join("tokens.txt")).unwrap(),
        "a 1\n"
    );
    for _ in 0..2 {
        let (rate, pcm) = e
            .synthesize("fake", "halo", &Delivery::default())
            .await
            .unwrap();
        assert_eq!((rate, pcm.as_slice()), (22050, &b"abcd"[..]));
    }
    e.remove("fake").await.unwrap();
    assert_eq!(e.models().await[0]["installed"], false);
}

#[tokio::test]
async fn a_wrong_file_is_never_installed_and_a_changed_one_is_quarantined() {
    let mut s = setup();
    let good = s.model.model.sha256.clone();
    s.model.model.sha256 = "0".repeat(64);
    let e = engine(&s, GOOD);
    let bad = e.prepare("fake", Some(&s.from)).await.unwrap_err();
    assert!(bad.message.contains("VOICE_MODEL_CORRUPT"), "{bad:?}");
    assert_eq!(e.models().await[0]["installed"], false);
    assert!(!s.data.join("voice/downloads/fake").exists());

    s.model.model.sha256 = good;
    let e = engine(&s, GOOD);
    e.prepare("fake", Some(&s.from)).await.unwrap();
    std::fs::write(s.data.join("voice/models/fake/r1/model.onnx"), b"tampered").unwrap();
    let bad = e
        .synthesize("fake", "halo", &Delivery::default())
        .await
        .unwrap_err();
    assert!(bad.message.contains("VOICE_MODEL_CORRUPT"), "{bad:?}");
    assert!(s.data.join("voice/quarantine/fake/model.onnx").exists());
}

#[tokio::test]
async fn a_crashing_hanging_or_oversized_worker_is_contained() {
    let s = setup();
    engine(&s, GOOD)
        .prepare("fake", Some(&s.from))
        .await
        .unwrap();
    for (body, reason) in [
        ("exit 1", "VOICE_ENGINE_CRASHED"),
        ("read -r a; read -r b", "VOICE_TIMEOUT"),
        (
            r#"read -r a; echo '{"id":1,"sample_rate":22050,"bytes":999999999}'"#,
            "VOICE_ENGINE_CRASHED",
        ),
        // An answer to another request, half a sample, and no sound at all.
        (
            r#"read -r a; echo '{"id":7,"sample_rate":22050,"bytes":4}'; printf 'abcd'"#,
            "VOICE_ENGINE_CRASHED",
        ),
        (
            r#"read -r a; echo '{"id":1,"sample_rate":22050,"bytes":3}'; printf 'abc'"#,
            "VOICE_ENGINE_CRASHED",
        ),
        (
            r#"read -r a; echo '{"id":1,"sample_rate":22050,"bytes":0}'; read -r b"#,
            "VOICE_SYNTHESIS_FAILED",
        ),
    ] {
        let e = engine(&s, body);
        let out = e
            .synthesize("fake", "halo", &Delivery::default())
            .await
            .unwrap_err();
        assert!(out.message.contains(reason), "{body}: {out:?}");
    }
}

#[tokio::test]
async fn a_cancelled_request_never_hands_its_audio_to_the_next() {
    let s = setup();
    // The first worker answers late; a worker started afterwards answers at once with other bytes.
    let body = format!(
        "if [ ! -e {flag} ]; then : > {flag}; read -r a; /bin/sleep 2; echo '{{\"id\":1,\"sample_rate\":22050,\"bytes\":4}}'; printf 'old!'; fi\n\
         while read -r line; do {ID}; echo \"{{\\\"id\\\":$id,\\\"sample_rate\\\":22050,\\\"bytes\\\":4}}\"; printf 'new!'; done",
        flag = s.dir.join("seen").display()
    );
    let e = engine(&s, &body);
    e.prepare("fake", Some(&s.from)).await.unwrap();
    // Cancelled only once the worker has the request, however long it took to start.
    let asked = async {
        while !s.dir.join("seen").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let how = Delivery::default();
    tokio::select! {
        out = e.synthesize("fake", "satu", &how) => panic!("answered before the cancel: {out:?}"),
        () = asked => {}
    }
    let (_, pcm) = e
        .synthesize("fake", "dua", &Delivery::default())
        .await
        .unwrap();
    assert_eq!(pcm, b"new!");
    // Too slow to wait for, so that worker was killed and a second one started.
    let status = e.status();
    assert_eq!(
        (&status["cancelled"], &status["killed"], &status["starts"]),
        (&1.into(), &1.into(), &2.into())
    );
}

#[tokio::test]
async fn a_quickly_finished_cancelled_request_keeps_the_loaded_worker() {
    let s = setup();
    let body = format!(
        "while read -r line; do {ID}; : > {flag}; /bin/sleep 0.3; echo \"{{\\\"id\\\":$id,\\\"sample_rate\\\":22050,\\\"bytes\\\":4}}\"; printf \"n%03d\" $id; done",
        flag = s.dir.join("seen").display()
    );
    let e = engine(&s, &body);
    e.prepare("fake", Some(&s.from)).await.unwrap();
    e.warm("fake").await.unwrap();
    let asked = async {
        while !s.dir.join("seen").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let how = Delivery::default();
    tokio::select! {
        out = e.synthesize("fake", "satu", &how) => panic!("answered before the cancel: {out:?}"),
        () = asked => {}
    }
    let (_, pcm) = e
        .synthesize("fake", "dua", &Delivery::default())
        .await
        .unwrap();
    assert_eq!(pcm, b"n002");
    let status = e.status();
    assert_eq!(
        (&status["cancelled"], &status["killed"], &status["starts"]),
        (&1.into(), &0.into(), &1.into())
    );
    e.idle_after(0);
    e.tick().await;
    assert_eq!(e.status()["loaded"], false);
}

#[tokio::test]
async fn a_damaged_voice_is_repaired_by_installing_it_again() {
    let s = setup();
    let e = engine(&s, GOOD);
    e.prepare("fake", Some(&s.from)).await.unwrap();
    let dict = s.data.join("voice/models/fake/r1/espeak-ng-data/id_dict");
    std::fs::write(&dict, b"tampered").unwrap();
    // The files are missing: the damage is found, and nothing broken is left in place.
    assert!(e.prepare("fake", Some("/nonexistent")).await.is_err());
    assert_eq!(e.models().await[0]["installed"], false);
    e.prepare("fake", Some(&s.from)).await.unwrap();
    assert_eq!(std::fs::read(&dict).unwrap(), b"d");
    e.synthesize("fake", "halo", &Delivery::default())
        .await
        .unwrap();
    assert!(!s.data.join("voice/downloads/fake.old").exists());
}

#[tokio::test]
async fn a_linked_model_file_is_refused() {
    let s = setup();
    let e = engine(&s, GOOD);
    e.prepare("fake", Some(&s.from)).await.unwrap();
    let model = s.data.join("voice/models/fake/r1/model.onnx");
    let elsewhere = s.dir.join("elsewhere.onnx");
    std::fs::rename(&model, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &model).unwrap();
    let bad = e
        .synthesize("fake", "halo", &Delivery::default())
        .await
        .unwrap_err();
    assert!(bad.message.contains("VOICE_MODEL_CORRUPT"), "{bad:?}");
}

#[tokio::test]
async fn a_turn_model_is_one_verified_file_and_is_never_used_as_a_voice() {
    let mut s = setup();
    s.model.id = "turn".into();
    s.model.config = None;
    s.model.espeak = None;
    let e = engine(&s, GOOD);
    e.prepare("turn", Some(&s.from)).await.unwrap();
    let item = &e.models().await[0];
    assert_eq!(item["kind"], "turn");
    let path = item["path"].as_str().unwrap().to_string();
    assert_eq!(std::fs::read(&path).unwrap(), b"weights");
    assert!(e
        .synthesize("turn", "halo", &Delivery::default())
        .await
        .is_err());
    // A changed file is moved aside and no path is handed out.
    std::fs::write(&path, b"tampered").unwrap();
    assert!(e.models().await[0].get("path").is_none());
}

#[tokio::test]
async fn cancelling_a_download_that_is_not_running_changes_nothing() {
    let s = setup();
    let e = engine(&s, GOOD);
    e.cancel("fake").await;
    e.prepare("fake", Some(&s.from)).await.unwrap();
    e.cancel("fake").await;
    assert_eq!(e.models().await[0]["installed"], true);
}

#[tokio::test]
async fn an_archived_voice_is_one_checked_folder_and_gets_the_chosen_speaker() {
    let mut s = setup();
    let from = PathBuf::from(&s.from);
    std::fs::create_dir(from.join("pack")).unwrap();
    std::fs::write(from.join("pack/voice.bin"), b"styles").unwrap();
    let tar = std::process::Command::new("/usr/bin/tar")
        .args(["-cjf", "pack.tar.bz2", "pack"])
        .current_dir(&from)
        .status()
        .unwrap();
    assert!(tar.success());
    s.model.model = asset(&from, "pack.tar.bz2");
    (s.model.config, s.model.espeak, s.model.archive) = (None, None, true);
    s.model.capabilities.speakers = &["F1", "M1"];
    // Speaks only when started with one folder, and says which speaker it was asked for.
    let e = engine(
        &s,
        r#"[ $# = 1 ] && [ -f "$1/voice.bin" ] || exit 1
while read -r line; do id=${line#*:}; id=${id%%,*}; who=${line#*speaker\":}; who=${who%%,*}
echo "{\"id\":$id,\"sample_rate\":44100,\"bytes\":2}"; printf '%02d' "$who"; done"#,
    );
    e.prepare("fake", Some(&s.from)).await.unwrap();
    assert_eq!(e.models().await[0]["kind"], "voice");
    for (speaker, heard) in [(1, b"01"), (0, b"00"), (9, b"00")] {
        let how = Delivery {
            speaker,
            ..Delivery::default()
        };
        let (rate, pcm) = e.synthesize("fake", "halo", &how).await.unwrap();
        assert_eq!((rate, pcm.as_slice()), (44_100, &heard[..]));
    }
    assert_eq!(e.status()["starts"], 1, "changing speaker loads nothing");
    let file = s.data.join("voice/models/fake/r1/model/voice.bin");
    std::fs::write(file, b"tampered").unwrap();
    let e = engine(&s, GOOD);
    let bad = e
        .synthesize("fake", "halo", &Delivery::default())
        .await
        .unwrap_err();
    assert!(bad.message.contains("VOICE_MODEL_CORRUPT"), "{bad:?}");
}

#[tokio::test]
async fn speech_becomes_text_in_a_worker_of_its_own() {
    let mut s = setup();
    s.model.config = None;
    s.model.espeak = None;
    s.model.hears = true;
    // The order of the keys depends on how serde_json was built.
    let body = r#"[ "$1" = --hear ] || exit 1
while read -r line; do
  id=${line#*\"id\":}; id=${id%%[,\}]*}; IFS= read -r pcm
  echo "{\"id\":$id,\"text\":\"$pcm\"}"
  [ "$pcm" = die ] && exit 1
done; :"#;
    let e = engine(&s, body);
    let missing = e.hear(b"halo\n\n").await.unwrap_err();
    assert!(
        missing.message.contains("VOICE_MODEL_MISSING"),
        "{missing:?}"
    );
    e.prepare("fake", Some(&s.from)).await.unwrap();
    assert_eq!(e.models().await[0]["kind"], "hearing");
    e.warm_hearing().await.unwrap();
    // The fake reads one line as the recording.
    assert_eq!(e.hear(b"halo2\n").await.unwrap(), "halo2");
    assert_eq!(e.hear(b"iya\n").await.unwrap(), "iya");
    assert_eq!(e.status()["starts"], 1);
    for wrong in [&b""[..], b"odd", &vec![0; 960_002]] {
        assert!(e.hear(wrong).await.is_err());
    }
    assert_eq!(e.hear(b"die\n").await.unwrap(), "die");
    tokio::time::sleep(Duration::from_millis(100)).await;
    // The ended worker is replaced.
    assert_eq!(e.hear(b"iya\n").await.unwrap(), "iya");
    assert_eq!(e.status()["starts"], 2);
}
