//! Downloads the pinned voice and speaks with the real worker. Run on demand:
//! `ALENA_VOICE_WORKER=$PWD/target/release/alena-voice-worker cargo test -p alena-voice -- --ignored --nocapture`

use alena_application::voice::VoiceEngine;
use std::time::Instant;

#[tokio::test]
#[ignore = "downloads 70 MB"]
async fn the_pinned_voice_installs_and_speaks() {
    let worker = std::env::var("ALENA_VOICE_WORKER").expect("worker path");
    let data = tempfile::tempdir().unwrap();
    let engine = alena_voice::Engine::new(data.path(), worker.into());
    engine.prepare("nina-v3", None).await.unwrap();
    for text in ["Deploy gagal, dan retry belum dilakukan.", "Halo lagi."] {
        let start = Instant::now();
        let (rate, pcm) = engine.synthesize("nina-v3", text, 1.0).await.unwrap();
        let seconds = pcm.len() as f64 / 2.0 / f64::from(rate);
        let loud = pcm
            .chunks(2)
            .any(|s| i16::from_le_bytes([s[0], s[1]]).abs() > 3000);
        println!("{seconds:.2}s of audio in {:?}", start.elapsed());
        assert!(rate == 22050 && seconds > 0.3 && loud);
    }
    engine.remove("nina-v3").await.unwrap();
}
