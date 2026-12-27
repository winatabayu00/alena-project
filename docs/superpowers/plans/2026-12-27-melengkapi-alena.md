# Checklist: melengkapi Alena (disetujui owner 27 Des 2026)

### Tahap 0: Kirim ke Claude
- [x] Prompt blok `plan`, kartu plan, laporan suara, tes
- [x] PR, merge, hapus `feat/send-to-claude`

### Tahap 1: menu Alat, kalender, tautan cepat
- [x] `migrations/0011_tool_items.sql`: `tool_items(id, kind, workspace_id, data_json, version, created_at, updated_at)`
- [x] RPC `tools_data.list/save/delete`, validasi per `kind`, cek versi, event
- [x] `tasks.list`: filter `due_from`/`due_to` (`crates/application/src/tasks.rs`)
- [x] `Navigation.swift`: menu **Alat**; `Tools.swift` baru
- [x] Kalender bulanan dari task dan `schedule.list`
- [x] Tautan cepat: hanya `http`, `https`, dan file/app yang dipilih lewat dialog; dibuka saat diklik

### Tahap 2: KPI, palet, moodboard
- [x] KPI: target, capaian, satuan, bar progres
- [x] Palet: hex, klik menyalin, tambah lewat `ColorPicker`
- [x] Moodboard: folder pilihan per workspace, thumbnail dibaca lokal, tidak dikirim ke mana pun
- [x] Data alat ikut ekspor, backup, dan hapus data (`data.rs`, `portable.rs`)

### Tahap 3: profil, tema, wallpaper
- [ ] Setting `profile` (developer default, marketing, design): hanya mengatur yang tampil
- [ ] Setting `theme` (gelap, terang, pastel, anime, comic): `Theme.swift` satu set token per tema, warna sendiri
- [ ] Wallpaper dari gambar owner dengan lapisan agar teks terbaca
- [ ] Tes: kontras teks tiap tema memenuhi 4,5:1

### Tahap 4: MCP hub
- [ ] Baca daftar server Claude dan Codex **tanpa** menjalankan server; nilai env/token disembunyikan, tidak disimpan
- [ ] Tambah/hapus lewat CLI resmi (`claude mcp add-json|remove`, `codex mcp add|remove`)
- [ ] Pratinjau perintah, backup file config, baru **Terapkan** (klik owner)
- [ ] Tes dengan `HOME` sementara; config asli tidak disentuh

### Tahap 5: iPhone lewat Tailscale
- [ ] ADR, `AGENTS.md`, `docs/09-security-reliability.md`: pengecualian listener jaringan
- [ ] Listener di `alenad`: mati default, hanya alamat 100.64.0.0/10 pada `utun*`, tidak pernah `0.0.0.0`
- [ ] Pairing QR sekali pakai (5 menit), kunci per perangkat (pola `security.enroll_owner_key`), bisa dicabut, tiap permintaan ditandatangani
- [ ] Actor `PhoneRemote`: task (lihat, tambah, centang manual), laporan, kalender, pesan asisten. Ditolak: approval, chat Claude, pengaturan, rahasia, hapus data, audit repo
- [ ] `AlenaKit` bisa dikompilasi untuk iOS; app `apps/ios` dengan suara
- [ ] Tes: belum dipairing, dicabut, di luar allowlist, replay, dan interface lain semuanya ditolak
- [ ] Panduan pasang lewat Xcode

### Tahap 6: Windows/Linux (dokumen saja)
- [ ] `docs/15-windows-linux.md`: bagian yang portable, yang harus diganti (Unix socket, Keychain, jalur data), usulan UI Tauri

