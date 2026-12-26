# Ringkasan — Alena (Bahasa Indonesia)
Dokumentasi ini adalah blueprint engineering untuk membangun aplikasi, bukan hasil implementasi. Dokumen utama berbahasa Inggris supaya dapat langsung dipakai coding agent; halaman ini merangkum keputusan produk dalam bahasa Indonesia.

## Apa yang kita bangun?
Alena merupakan aplikasi standalone macOS: task/checklist, workspace, widget desktop, monitoring coding agent, laporan, approval, dan personal assistant. Herdr tetap menjadi tempat terminal/agent berjalan. Alena tidak menggantikan terminal dan tidak wajib terhubung ke Herdr.

## Flow sehari-hari
```mermaid
flowchart TD
    A[Buka MacBook<br/>Widget Today dan Workspace] --> B{Task pribadi atau delegasi?}
    B -- Pribadi --> C[Checklist manual<br/>Simpan ke SQLite]
    B -- Delegasi --> D[Assistant siapkan instruksi<br/>Owner pilih agent]
    D --> E[Herdr menerima prompt<br/>Monitor status dan laporan]
    E --> F{Agent perlu keputusan?}
    F -- Ya --> G[Widget approval<br/>Periksa target dan pilihan]
    G --> H{Masih valid dan didukung?}
    H -- Tidak --> I[Buka sesi terminal asal]
    H -- Ya --> J[Owner memilih sekali<br/>Kirim ke permintaan asal]
    J --> E
    I --> E
    F -- Tidak --> K[Agent kirim completion report]
    K --> L{Owner review hasil}
    L -- Revisi --> D
    L -- Terima --> M[Task completed]
    C --> N[Daily Summary]
    M --> N
```

### Contoh pekerjaan TicketHub
- Owner membuat task “Integrasi AI Tools”, menetapkan prioritas, checklist dan workspace.
- Personal assistant membantu menyusun instruksi. Owner konfirmasi delegasi ke Codex yang tepat.
- Agent melaporkan progres dan bukti pekerjaan. Status runtime working/done ditampilkan terpisah.
- Ketika agent benar-benar membutuhkan izin, Alena menampilkan permintaan, bukan menyetujui otomatis. Jika dialog ambigu/berubah, buka terminal asal.
- Laporan selesai belum membuat task selesai. Owner verifikasi hasil, lalu checklist melalui review.
- Laporan akhir hari dihasilkan dari data task/event aktual, bukan dugaan AI.

## Arsitektur dalam satu gambar
```mermaid
flowchart TB
    subgraph Mac["macOS • Swift + SwiftUI + AppKit"]
        W[Desktop Widgets]
        U[Main App]
        M[Menu Bar / Optional Island]
    end
    subgraph Core["alenad • Rust + Tokio"]
        I[Private IPC / Scoped Auth]
        T[Task + Workspace Services]
        R[Run + Agent + Reporting]
        A[Approval + Policy]
        Q[Assistant + Tool Registry]
        E[Durable Events / Jobs]
        I --> T
        I --> R
        I --> A
        I --> Q
        T --> E
        R --> E
        A --> E
        Q --> T
    end
    W --> I
    U --> I
    M --> I
    CLI[alena CLI / MCP] --> I
    E --> DB[(SQLite)]
    R <-->|Adapter| H[Herdr]
    H <--> CA[Coding agents]
    Q -. Izin user .-> L[LLM provider opsional]
```
Rust adalah otak (aturan, database, audit, event, AI). Swift adalah UI native (window/widget, fokus dan menu bar). Satu daemon per user; semua operasi konsisten melalui service yang sama.

## Fitur prioritas
- P0: checklist berfungsi, workspace, native widgets, data tetap ada setelah restart, backup, menu bar.
- P1: monitoring Herdr, delegasi agent, report, approval terbatas pada adapter teruji, review, external PM assistant, laporan harian dan MCP/tool registry.
- P2: built-in assistant multi-provider, Dynamic Island, notes, kalender, timer, Git/PR, statistik.
- P3: automation, integrasi tambahan, opsi WidgetKit/cross-platform setelah kebutuhan teruji.

## Rencana pengerjaan
Mulai dari proof-of-concept window Swift + daemon Rust pada Mac asli. Selanjutnya bangun vertical slice workspace/task yang benar-benar bisa dipakai, baru UI desktop, integrasi Herdr, approval & report, installer, kemudian AI lanjutan. Detail pekerjaan, dependensi, kriteria selesai dan matriks testing tersedia di bab 10–11. Perkiraan awal MVP 6–11 minggu developer-time (gabungan milestone), bukan tenggat; sangat bergantung versi provider dan verifikasi auth/approval. Bisa dogfood lebih awal setelah fase 2.

## Aturan yang tidak boleh berubah tanpa keputusan baru
1. Single source of truth Rust dan SQLite.
2. Aplikasi tetap berfungsi offline dan tanpa AI/Herdr.
3. Task agent tidak otomatis selesai ketika runtime done.
4. AI tidak boleh menyetujui permintaan sendiri; owner memilih tindakan tepat, satu kali.
5. Tidak ada retry otomatis untuk tindakan eksternal yang tidak diketahui hasilnya.
6. Fitur baru masuk registry tools jika relevan; yang sensitif tetap UI-only dan didokumentasikan.
7. Tidak ada pengiriman data kepada model tanpa persetujuan scope.
8. Jangan menjanjikan dukungan provider atau native behavior yang belum diuji.

## Cara memberi dokumentasi kepada coding agent
Dokumentasi sudah berada di root repository ini. Berikan prompt dari IMPLEMENTATION_PROMPT.md. Minta mulai Phase 0 lalu Phase 1, bukan langsung membuat semua modul. Verifikasi bukti tiap milestone sebelum lanjut.
