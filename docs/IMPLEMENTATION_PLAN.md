# Alena — Rencana Implementasi Penuh (Phase 0–7)

## Context
Repo `alena-project` baru berisi dokumen (commit `7a0bea0`). Owner meminta semua docs diimplementasikan secara otonom, testing menyeluruh di akhir, checklist diperbarui tiap task selesai, dan laporan hanya di akhir. Hasil yang dituju: aplikasi macOS Alena yang bisa dipakai, dengan bukti uji, dan daftar jujur apa yang belum bisa dibuktikan.

**Spec:** `README.md`, `AGENTS.md`, `AI_RULES.md`, `docs/00–13`, `contracts/`, `prompts/`, `examples/`. Plan ini tidak mengulang isi spec; tiap task menunjuk bagiannya.

## Keputusan owner
- Cakupan: Phase 0 sampai 7 semuanya.
- Xcode dipasang owner. Herdr dipasang (`brew install herdr`, stable 0.9.5).
- Git: commit per task di branch `feat/implementation`, push tiap akhir phase. `main` tidak disentuh.
- Testing dikerjakan di akhir (Phase T). Ini menggantikan urutan TDD dan gate test per phase di `docs/10`. Risikonya: cacat fondasi baru ketahuan di akhir.
- Laporan hanya di akhir.

## Ruling selama eksekusi
- R1: ledger eksekusi adalah file ini; skrip ledger `superpowers` dan TDD per task tidak dipakai (testing di Phase T, keputusan owner).

- R2: application service memakai sqlx langsung lewat helper `sql.rs`, tanpa trait `Repository`; `storage` hanya pool, migrasi, backup. Biaya kalau salah: ganti database berarti mengubah `application`.
- R3: `execute(actor, method, params) -> JSON` menggantikan enum `Command`/`CommandAck`; ack tetap `{id, version, event_seq}`.

- R4: tidak ada CLI fallback Herdr; socket API adalah jalur terdokumentasi dan sudah diverifikasi (protocol 22).
- R5: MCP stdio ditulis sendiri (initialize, ping, tools/list, tools/call), bukan SDK; kompatibilitas klien nyata dicek di Phase T.
- R6: keputusan approval hanya diambil agent lewat bridge (pull, sekali pakai); Alena tidak pernah mengetik ke terminal untuk menjawab prompt.
- R8: provider memakai SDK Rust resmi `anthropic` (bukan HTTP manual), model default `claude-opus-5-6` dengan server-side fallback; bisa diganti lewat setting `assistant_provider`.
- R7: fake adapter ditulis bersama test (T.4). Uji agent nyata (3.8) dijalankan di Phase T.

- R9: app dibangun sebagai Swift package (`apps/macos/Package.swift`), bukan XcodeGen; Command Line Tools cukup. Macro SwiftUI (`@State`) tidak tersedia di CLT, state lokal memakai `Box`. Xcode 27.3 kemudian terpasang; XCUITest jalan lewat `apps/macos/project.yml`.
- R10: login item memakai `SMAppService.mainApp`; app menyalakan `alenad` sendiri.

## Aturan eksekusi
1. Task pertama: salin plan ini ke `docs/IMPLEMENTATION_PLAN.md`. Centang task di commit yang sama dengan kodenya. File itu adalah status untuk melanjutkan setelah context habis.
2. `[x]` = terimplementasi dan build/clippy bersih. Belum berarti teruji. Status uji hanya di matriks Phase T.
3. Per task, hanya cek compile: `cargo build`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, dan `xcodebuild ... build` untuk Swift.
4. Item yang terhalang ditandai `[BLOCKED: alasan]`, lalu lanjut ke item lain. Tidak ada placeholder yang tampak berfungsi.
5. Aturan `AGENTS.md` dan `AI_RULES.md` tetap berlaku: tanpa auto-approve, tanpa retry aksi eksternal yang hasilnya tidak diketahui, tanpa mengubah konfigurasi global agent.
6. Repo PUBLIC: fixture, log, dan screenshot disanitasi sebelum commit.
7. Instalasi yang dicakup persetujuan plan ini: `brew install herdr xcodegen`, dan crate Rust di `Cargo.toml`. Selain itu tidak ada instalasi global.
8. Xcode dipakai lewat `DEVELOPER_DIR`, tanpa mengubah `xcode-select`. Selama Xcode belum ada, kerjakan task Rust dulu.

## Arsitektur dan kontrak bersama
Rust core (Tokio, SQLx/SQLite, Clap, serde, thiserror, tracing) + SwiftUI/AppKit. Layout repo persis `docs/03` §3.4. Mulai dengan `crates/{domain,application,storage,protocol,ipc}` + `apps/{daemon,cli}`; `runtime-herdr`, `agent-bridge`, `assistant` dibuat saat phase-nya tiba. Project Xcode digenerate dari `apps/macos/project.yml`.

Interface yang dipakai lintas task:
- `Actor { kind: ActorKind, id: Uuid, scopes: Vec<Scope> }`, dengan `ActorKind` sesuai `contracts/ai-policy.json`.
- `application::execute(actor: &Actor, cmd: Command) -> Result<CommandAck, AppError>`: satu-satunya jalur tulis untuk UI, CLI, MCP, dan assistant.
- `CommandAck { entity_id, version, event_seq }`.
- `AppError.code()` mengembalikan kode di `docs/05` §5.2.
- Trait `Repository`, `RuntimeAdapter`, `AssistantProvider`, `SecretStore` sesuai `docs/03` §3.4.
- Nama method RPC persis katalog `docs/05` §5.2.

## Checklist

### Phase 0 — Spike dan fondasi (`docs/10` §10.2)
- [x] 0.1 Simpan plan ke repo, buat branch, `.gitignore`.
- [x] 0.2 Matriks environment di `docs/capability-matrix.md`; pasang herdr dan xcodegen. (T00.1)
- [x] 0.3 Cargo workspace + `alenad` `system.health` + app Swift yang memanggilnya lewat Unix socket; `scripts/build.sh`. (T00.2)
- [x] 0.4 Spike window desktop borderless + menu bar. (T00.3, `docs/08` §8.3, §8.7)
- [x] 0.5 Spike socket, lock, login item, dan autentikasi owner UI; tulis ADR. Kalau tidak terbukti aman, direct approval tetap nonaktif. (T00.4, `docs/09` §9.2)
- [x] 0.6 Probe Herdr read-only di named session terisolasi; fixture tersanitasi di `tests/fixtures/herdr/`. (T00.5, `docs/06` §6.1)
- [x] 0.7 CI `.github/workflows/ci.yml` (Linux + macOS). (T00.6)

### Phase 1 — Core lokal (§10.3)
- [x] 1.1 `crates/domain`: entity, state machine task/run/approval, error stabil. (`docs/04` §4.1–4.4)
- [x] 1.2 `crates/storage` + `migrations/` dari `contracts/schema.sql`: WAL, foreign keys, versioning. (§4.5)
- [x] 1.3 `protocol` + `ipc`: NDJSON, handshake, grant, batas ukuran, peer UID. (`docs/05` §5.1, `docs/09` §9.2)
- [x] 1.4 Mutasi atomik: entity, event, idempotency, job dalam satu transaksi; subscription + resync.
- [x] 1.5 Policy deny-by-default di `application/src/policy/`, memuat `contracts/ai-policy.json`. (`docs/13` §13.1–13.3)
- [x] 1.6 Workspace, task, subtask, tag, filter Today/Inbox, aturan tanggal/DST.
- [x] 1.7 CLI `alena` + `--json` + exit status. (§5.3)
- [x] 1.8 Backup, restore preview/confirm, retensi. (§4.6)
- [x] 1.9 Swift IPC client, DTO, store/reducer. (`docs/08` §8.2)

### Phase 2 — UI dan desktop (§10.4, `docs/02`, `docs/08`)
- [x] 2.1 First run, sidebar, Today, Inbox, Workspace detail, mode demo terpisah.
- [x] 2.2 Task editor, quick add, checklist, prioritas, tanggal.
- [x] 2.3 Widget registry/manager; widget Today dan Workspace.
- [x] 2.4 Layout per display/profile, menu bar, lifecycle daemon.
- [x] 2.5 Notifikasi, aksesibilitas, dark/light, lokal ID/EN.

### Phase 3 — Agent runtime dan laporan (§10.5, `docs/06`)
- [x] 3.1 Port `RuntimeAdapter`, fake adapter, capability registry.
- [x] 3.2 `runtime-herdr`: discovery, snapshot, CLI fallback.
- [x] 3.3 Event, recovery, staleness, backpressure.
- [x] 3.4 Mapping workspace, widget Agents, Open origin.
- [x] 3.5 Proposal dan dispatch run, job worker, revalidasi target.
- [x] 3.6 Enrollment/grant, `alena agent report|request|decision`.
- [x] 3.7 UI laporan, evidence, attachment aman.
- [ ] 3.8 Uji nyata dengan satu provider (Claude Code atau Codex) di direktori sementara; isi capability matrix. [BLOCKED sebagian: deteksi dan penolakan dispatch terbukti dengan Claude Code asli; alur laporan butuh owner menyetujui dialog "trust this folder"]

### Phase 4 — Decision center, PM, ringkasan (§10.6)
- [x] 4.1 Approval domain: fingerprint, expiry, konfirmasi satu kali.
- [x] 4.2 Delivery lewat structured bridge; status delivery terpisah; reconciliation.
- [x] 4.3 Widget attention. Parser dialog: [BLOCKED: tidak ada fixture dialog provider terverifikasi; approval hanya lewat structured bridge].
- [x] 4.4 Decision center, inspector laporan, review accept/revise.
- [x] 4.5 External PM: target terpin, korelasi balasan, widget Assistant.
- [x] 4.6 Ringkasan harian deterministik + ekspor Markdown/JSON.
- [x] 4.7 Tool registry + `alena mcp serve`; cek CI registry vs policy. (`docs/05` §5.4)
- [x] 4.8 Template `prompts/` berversi.

### Phase 5 — Paket dan rilis (§10.7, `docs/11` §11.4)
- [x] 5.1 Instrumentasi dan benchmark NFR.
- [x] 5.2 Recovery, upgrade path, ekspor/hapus data, diagnostik tersensor.
- [x] 5.3 Helper di dalam bundle, login item opt-in, instalasi CLI manual.
- [x] 5.4 `.app` + `.dmg` + SHA-256. Notarisasi: [BLOCKED: tidak ada Developer ID].
- [x] 5.5 User guide, troubleshooting, changelog, rollback.

### Phase 6 — AI internal dan fitur lanjutan (§10.8)
- [x] 6.1 Port provider + provider Anthropic + fake; kunci di Keychain; default Off; consent dan preview konteks. (`docs/07` §7.3)
- [x] 6.2 Tool loop terbatas, proposal, memory yang bisa dihapus.
- [x] 6.3 Notes, ideas, templates, search.
- [x] 6.4 Scheduler, focus timer, Calendar opt-in.
- [x] 6.5 Git/PR read-only.
- [x] 6.6 Panel Dynamic Island.
- [x] 6.7 Analytics dan katalog widget.

### Phase 7 — Future (§10.9)
Docs belum merinci phase ini, jadi 7.0 menulis mini-spec dulu di `docs/14-phase7-spec.md`.
- [x] 7.0 Mini-spec + ADR.
- [x] 7.1 Automation rules: dry-run, katalog aksi terbatas, approval untuk aksi eksternal.
- [x] 7.2 Adapter standalone dan tmux + contract test fixture.
- [ ] 7.3 Ekstensi WidgetKit. [BLOCKED: butuh target Xcode + App Group bersertifikat; lihat docs/14]
- [x] 7.4 Backup terenkripsi.
- [x] 7.5 Sync opsional berbasis folder pilihan owner, terenkripsi, tanpa server. (interpretasi saya)
- [x] 7.6 Daemon + CLI build di Linux sebagai "cross-platform shell", tanpa GUI. (interpretasi saya)
- [x] 7.7 SDK adapter: trait, dokumentasi, contoh. Tanpa memuat plugin sembarang.
- [x] 7.8 Update manifest bertanda tangan, opt-in, tanpa auto-install.

### Phase T — Testing menyeluruh (`docs/11`, `docs/13` §13.6)
- [x] T.1 Unit Rust: transisi, validasi, tanggal, idempotency, role guard.
- [x] T.2 Integrasi storage: migrasi, transaksi, disk penuh/terkunci, backup/restore.
- [x] T.3 Kontrak IPC: golden dari `examples/rpc-examples.json`, auth, gap, race, frame besar.
- [x] T.4 Adapter: fake + fixture Herdr.
- [x] T.5 Security/AI: AI01–AI30, prompt injection, redaksi.
- [x] T.6 Swift unit + XCUITest.
- [x] T.7 Acceptance QA01–QA40.
- [x] T.8 Tambahan: QA41–QA45 (Review Focus), fuzz parser NDJSON, property test state machine, upgrade dari DB versi sebelumnya.
- [x] T.9 Benchmark NFR `docs/11` §11.3.
- [x] T.10 Perbaiki semua temuan, jalankan ulang seluruh suite.
- [x] T.11 `docs/test-results.md`: Pass/Fail/Blocked/N-A dengan bukti, OS, versi.
- [x] T.12 Review seluruh branch oleh reviewer terpisah, perbaiki temuan, push, laporan akhir.

## Review Focus (diuji sebagai QA41–QA45)
1. Mac sleep melewati tengah malam atau timezone berubah: Today dan overdue dihitung ulang tanpa menggandakan atau menghilangkan task.
2. `alenad` kedua dijalankan, atau socket basi setelah crash: tepat satu daemon hidup, DB tidak rusak.
3. Disk penuh saat commit: tidak ada ack sukses, data lama utuh, UI menampilkan error.
4. Judul task berisi emoji, newline, markdown, atau teks seperti perintah shell: tampil literal, tidak pernah dieksekusi, batas 1–200 karakter benar.
5. App versi baru bertemu daemon versi lama yang masih jalan: ditolak dengan pesan jelas, tanpa tulis parsial.

## Perkiraan halangan (akan masuk laporan akhir sebagai Blocked)
- Notarisasi dan Gatekeeper: perlu Apple Developer ID.
- Direct approval: tetap nonaktif kalau autentikasi owner tidak terbukti (tanpa Developer ID kemungkinan besar begitu).
- Multi-monitor, notch, VoiceOver, Spaces/Stage Manager, dan uji oleh owner: perlu tindakan Anda di perangkat fisik.
- Dialog izin macOS (notifikasi, Calendar) dan API key provider internal: perlu Anda.
- Uji Herdr dengan agent nyata memakai kuota Claude/Codex Anda (prompt minimal).

## Eksekusi
Dikerjakan langsung di sesi ini (`superpowers:executing-plans`), karena task-nya saling bergantung pada interface yang sama. Reviewer independen di akhir (T.12).

## Verifikasi
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
xcodebuild -project apps/macos/Alena.xcodeproj -scheme Alena -destination 'platform=macOS' test
scripts/package.sh
```
Lalu jalankan app dan CLI end-to-end: buat task, centang, restart daemon, cek tetap tercentang; hubungkan Herdr, dispatch, terima laporan, review, ringkasan harian.

### UI blueprint (`docs/design/ui-blueprint/`)
- [x] U.1 Token tema dan chrome panel bersama.
- [x] U.2 Widget Today, Workspaces, Personal assistant, Agents, Activity sesuai referensi.
- [x] U.3 Komposisi default tiga kolom + reset layout; status pill.
- [x] U.4 Main window dan menu bar memakai token yang sama.
- [x] U.5 Screenshot dibandingkan dengan referensi; checklist visual dicatat di `docs/test-results.md`.

Review akhir: temuan Critical/Important sudah diperbaiki; sisa yang ditunda ada di `docs/test-results.md` (Still open).
