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
        let (rate, pcm) = engine.synthesize("nina-v3", text, 1.0).await.unwrap();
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
