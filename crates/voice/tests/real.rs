//! Downloads the pinned voice and speaks with the real worker. Run on demand:
//! `ALENA_VOICE_WORKER=$PWD/target/release/alena-voice-worker cargo test -p alena-voice -- --ignored --nocapture`

use alena_application::voice::{Delivery, VoiceEngine};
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
        let (rate, pcm) = engine
            .synthesize("nina-v3", text, &Delivery::default())
            .await
            .unwrap();
        let seconds = pcm.len() as f64 / 2.0 / f64::from(rate);
        let loud = pcm
            .chunks(2)
            .any(|s| i16::from_le_bytes([s[0], s[1]]).abs() > 3000);
        println!("{seconds:.2}s of audio in {:?}", start.elapsed());
        assert!(rate == 22050 && seconds > 0.3 && loud);
    }
    benchmark(&engine).await;
    engine.remove("nina-v3").await.unwrap();
}

/// Warm synthesis of 24 everyday sentences: how long until a segment can play.
async fn benchmark(engine: &alena_voice::Engine) {
    const SENTENCES: [&str; 24] = [
        "Selamat pagi.",
        "Hari ini kamu punya tiga agenda.",
        "Tugas laporan bulanan belum selesai.",
        "Deploy gagal, dan retry belum dilakukan.",
        "Jangan hapus folder itu dulu.",
        "Rapat dimulai pukul sembilan lewat tiga puluh.",
        "Totalnya satu juta dua ratus ribu rupiah.",
        "Build sudah hijau di branch utama.",
        "Ada dua pull request yang menunggu review.",
        "Saya tidak menemukan file yang kamu maksud.",
        "Pengingat: kirim invoice sebelum hari Jumat.",
        "Server staging sedang lambat, coba lagi nanti.",
        "Sudah saya catat sebagai tugas baru.",
        "Apakah mau saya bacakan ringkasannya?",
        "Cakupan tes naik sekitar lima persen.",
        "Migrasi database belum dijalankan.",
        "Token aksesnya sudah kedaluwarsa.",
        "Kamu bisa membukanya dari menu Pengaturan.",
        "Tidak ada perubahan sejak kemarin sore.",
        "Proses unduhan selesai dan hash cocok.",
        "Izin mikrofon belum diberikan.",
        "Tugas ini menunggu keputusanmu.",
        "Laporan harian sudah siap dibaca.",
        "Baik, saya berhenti di sini dulu.",
    ];
    let (mut waits, mut audio, mut spent) = (vec![], 0.0, 0.0);
    for text in SENTENCES {
        let start = Instant::now();
        let (rate, pcm) = engine
            .synthesize("nina-v3", text, &Delivery::default())
            .await
            .unwrap();
        let took = start.elapsed().as_secs_f64();
        audio += pcm.len() as f64 / 2.0 / f64::from(rate);
        spent += took;
        waits.push(took);
    }
    waits.sort_by(f64::total_cmp);
    println!(
        "24 sentences: p50 {:.3}s p95 {:.3}s max {:.3}s, RTF {:.3}",
        waits[11],
        waits[22],
        waits[23],
        spent / audio
    );
}

/// Two speakers of Supertonic 3 through the real worker, from the archive in `ALENA_SUPERTONIC_DIR`.
#[tokio::test]
#[ignore = "needs the 129 MB archive"]
async fn supertonic_installs_and_changes_speaker() {
    let worker = std::env::var("ALENA_VOICE_WORKER").expect("worker path");
    let from = std::env::var("ALENA_SUPERTONIC_DIR").expect("folder with the archive");
    let data = tempfile::tempdir().unwrap();
    let engine = alena_voice::Engine::new(data.path(), worker.into());
    engine.prepare("supertonic-3", Some(&from)).await.unwrap();
    let mut heard = vec![];
    for speaker in [0, 9] {
        let how = Delivery {
            speaker,
            ..Delivery::default()
        };
        let start = Instant::now();
        let text = "Deploy gagal, dan retry belum dilakukan.";
        let (rate, pcm) = engine.synthesize("supertonic-3", text, &how).await.unwrap();
        println!("speaker {speaker}: {:?}", start.elapsed());
        assert!(rate == 44_100 && pcm.len() > 44_100);
        heard.push(pcm);
    }
    assert_ne!(heard[0], heard[1]);
    let (how, long) = (Delivery::default(), "Halo semuanya. ".repeat(10));
    let gone = tokio::time::timeout(
        std::time::Duration::from_millis(60),
        engine.synthesize("supertonic-3", &long, &how),
    );
    assert!(gone.await.is_err());
    let (_, pcm) = engine
        .synthesize("supertonic-3", "Oke.", &how)
        .await
        .unwrap();
    assert!(pcm.len() < 3 * 88_200, "audio of the cancelled request");
    println!("{}", engine.status());
}

/// `ALENA_WHISPER_DIR` holds the pinned file, `ALENA_WHISPER_WAV` a 16 kHz mono recording.
#[tokio::test]
#[ignore = "needs the 574 MB model"]
async fn the_pinned_recogniser_installs_and_hears() {
    let worker = std::env::var("ALENA_VOICE_WORKER").expect("worker path");
    let from = std::env::var("ALENA_WHISPER_DIR").expect("model folder");
    let wav = std::fs::read(std::env::var("ALENA_WHISPER_WAV").expect("recording")).unwrap();
    let data = tempfile::tempdir().unwrap();
    let engine = alena_voice::Engine::new(data.path(), worker.into());
    engine
        .prepare("whisper-turbo-q5", Some(&from))
        .await
        .unwrap();
    let start = Instant::now();
    engine.warm_hearing().await.unwrap();
    for _ in 0..3 {
        let text = engine.hear(&wav[44..]).await.unwrap();
        println!("{text:?} after {:?}", start.elapsed());
        assert!(!text.is_empty());
    }
    assert_eq!(engine.hear(&[0; 32_000]).await.unwrap(), "");
}
