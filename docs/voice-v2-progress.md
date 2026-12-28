# Voice Engine v2: rencana dan progress

Sumber: [voice-engine-v2/](voice-engine-v2/) (`10-roadmap-acceptance.md` untuk urutan dan kriteria, `01-source-audit-baseline.md` untuk gap G01–G17). Rencana ini disetujui pemilik pada 28 Desember 2026. Status: `[ ]` belum, `[x]` selesai, `BLOCKED: alasan`, `NOT RUN: alasan`.

## Keputusan pemilik (jangan ditanyakan lagi)

- Boleh mengunduh Smart Turn dan VoxCPM2 + MLX Audio: lokal di folder project lewat `uv`, tanpa Homebrew atau sudo. Paket ONNX Runtime untuk Swift adalah dependensi baru yang termasuk.
- Fitur eksperimen mati secara default.
- Tetap keputusan pemilik: mengganti suara default, membundel helper Python ke app, distribusi publik.
- Tidak push, tidak merge, tidak memasang app, kecuali diminta saat memanggil skill.
- Adapter ChatGPT tetap (keputusan pemilik di AGENTS.md, 27 Desember 2026); cukup dicatat di ADR.
- Implementasi penuh dulu (tiap tugas cukup lolos compile), testing sesudahnya, satu laporan di akhir.
- Dari zip hanya `docs/` yang disalin; fixture dibuat dari docs.

Branch: `feat/voice-v2` dari `feat/voice-m4` (v1 belum di-push atau di-merge). Commit pertama memuat `docs/voice-engine-v2/` dan file ini.

## M1: stabilisasi

- [x] 1. `crates/voice/src/worker.rs`: permintaan yang dibatalkan di tengah jalan meninggalkan balasan lama di pipa, sehingga permintaan berikutnya bisa menerima audio yang salah. Keluarkan worker dari slot, kembalikan hanya kalau sukses (G02).
- [ ] 2. Satu pemilik keluaran suara: gabungkan pemutaran `VoiceSession` (`apps/macos/Sources/Alena/Voice.swift`) dan `ReadAloud` (`LocalVoice.swift`) dengan satu nomor generation; callback STT lama diabaikan (G01, G03, G16).
- [ ] 3. Tidak ada pindah diam-diam ke suara Apple di tengah kalimat. Fallback jadi opsi eksplisit, default mati. Skema setting naik versi (`contracts/voice-config.*`) dengan migrasi di `crates/application/src/voice.rs` (G04).
- [ ] 4. Batas antrean dalam detik dan byte; buffer mic dibatasi (G08).
- [ ] 5. Ucapan langkah ("sedang membaca file") lewat kebijakan bicara yang sama, tidak menumpuk dengan jawaban.
- [ ] 6. Progress dan batal unduhan model: `crates/voice/src/store.rs`, `voice.models.cancel` (masuk `CLI_DENIED` dan `contracts/tool-exclusions.json`), UI di Settings > Voice (G11).
- [ ] 7. Diagnostik waktu tanpa isi percakapan (G09).
- [ ] 8. ADR: adapter ChatGPT tidak diubah, dasar keputusannya (G14).

## M2: percakapan

- [ ] 9. Smart Turn v3.2: pin revisi dan hash, cek lisensi kode dan model, jalankan native di Swift lewat ONNX Runtime. Kalau tidak bisa dipakai, sisakan antarmuka dan fallback jeda hening, tandai BLOCKED (G06).
- [ ] 10. `TurnAnalyzer` + VAD + mode "review dulu"; kirim tepat sekali (G05, G06).
- [ ] 11. Penyusun segmen bertahap 60–180 karakter di `crates/application/src/spoken.rs` (G07).
- [ ] 12. Barge-in bergantung rute audio dan ucapan berkelanjutan 150–300 ms (G12).
- [ ] 13. Gaya bicara natural di `prompts/assistant-system.md`; versi prompt dinaikkan (G10).

## M3: suara ekspresif

- [ ] 14. Antarmuka provider TTS berbasis kemampuan di `crates/voice`; Nina tetap default.
- [ ] 15. Uji VoxCPM2 + MLX Audio di `.voice-lab/` (di-gitignore). Kalau layak: helper dengan protokol yang sama seperti `alena-voice-worker`, flag mati. Kalau tidak: catat NO-GO (G15, G17).

## M4: rilis

- [ ] 16. Daftar lisensi (`scripts/third-party.py`), ADR VOICE-V2-01..08 di `docs/12-decisions-and-references.md`, `docs/voice-status.md`, `docs/user-guide.md` (G13).

## Testing (setelah tugas 1–16)

- [ ] Tes dari matriks `voice-engine-v2/10-roadmap-acceptance.md` (unit, worker, Swift, paket, keamanan, regresi).
- [ ] `scripts/test.sh` lulus. UI test layar tidak dijalankan kecuali diminta.
- [ ] Parity Smart Turn terhadap analyzer resmi.
- [ ] Benchmark Nina dan kandidat, hasil dicatat di `docs/test-results.md`.
- [ ] NOT RUN untuk pemilik: mikrofon, speaker, headphone, Bluetooth, sleep/lock, penilaian suara.
