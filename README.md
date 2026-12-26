# Alena — Master Product & Engineering Blueprint
**Versi dokumen:** 1.0 · 26 Desember 2026  

Status per fitur: [docs/IMPLEMENTATION_STATUS.md](docs/IMPLEMENTATION_STATUS.md). Spesifikasi induk: [docs/MASTER_IMPLEMENTATION_PROMPT.md](docs/MASTER_IMPLEMENTATION_PROMPT.md).
**Status:** baseline disetujui pada percakapan; detail engineering adalah rancangan implementasi, belum merupakan aplikasi yang sudah dibangun.  
**Target:** standalone, local-first macOS workspace.  
**Bahasa UI awal:** Bahasa Indonesia dan English (fallback English).

> Alena menyatukan tugas pribadi, workspace project, laporan coding agent, persetujuan user, dan personal AI assistant di MacBook.

## Mulai dari sini
0. Baca `docs/00-ringkasan-id.md` untuk ringkasan keputusan dan diagram dalam Bahasa Indonesia.
1. Baca `AGENTS.md` untuk aturan coding agent.
2. Baca `docs/01-product-spec.md` dan `docs/02-user-experience.md` untuk kontrak produk dan flow.
3. Baca `docs/03-architecture.md`, `docs/04-data-and-lifecycle.md`, `docs/05-ipc-cli-tools.md` untuk fondasi teknis.
4. Baca `docs/06-herdr-agent-approval.md` dan `docs/07-ai-assistant.md` sebelum integrasi agent.
5. Baca `docs/08-macos-ui.md`, `docs/09-security-reliability.md`, `docs/10-implementation.md`, `docs/11-test-release.md` untuk implementasi dan verifikasi.
6. `contracts/schema.sql`, `contracts/tool-registry.json`, dan `examples/rpc-examples.json` adalah spesifikasi awal yang dapat diverifikasi secara programatik, bukan pengganti implementasi.
7. Gunakan `IMPLEMENTATION_PROMPT.md` sebagai instruksi awal coding agent. `docs/12-decisions-and-references.md` mencatat keputusan dan sumber teknis.

## AI governance (mengikat)
Nama final produk: **Alena** (daemon `alenad`, CLI `alena`).

| File | Isi |
|---|---|
| `AI_RULES.md` | perilaku AI di dalam Alena (normatif) |
| `AGENTS.md` | aturan engineering, termasuk overlay AI (bagian 7) |
| `docs/00-panduan-regulasi-ai-id.md` | panduan regulasi AI (Bahasa Indonesia) |
| `docs/13-ai-policy-implementation.md` | enforcement di Rust, acceptance test AI01–AI30 |
| `contracts/ai-policy.json`, `contracts/tool-registry.json` | policy dan registry tool |
| `prompts/` | template role: assistant, external PM, worker |

Urutan otoritas: otorisasi Rust (application service) menegakkan izin; `AI_RULES.md` mengatur perilaku AI; `AGENTS.md` mengatur pengembangan; prompt tidak pernah memberi izin. Jika dua dokumen bertentangan, pakai yang lebih ketat dan catat ADR di `docs/12-decisions-and-references.md`.

## Keputusan inti
- Rust core, Tokio, SQLx + SQLite; Swift/SwiftUI/AppKit UI; Cargo workspace + Xcode.
- Satu daemon per user (`alenad`) yang memegang business logic, database, policy, dan event log. Desktop app, CLI, MCP client/bridge memakai application service yang sama.
- UI native: custom desktop windows yang persisten dan interaktif; main app, menu bar, notification; Dynamic Island custom panel tahap berikutnya. WidgetKit bukan syarat MVP.
- Herdr adalah adapter pertama; aplikasi tetap berfungsi tanpa Herdr, AI atau internet.
- Task business lifecycle ≠ runtime state agent ≠ dispatch/approval delivery state. Agent selesai tidak memaksa task selesai.
- Human-in-the-loop: tidak ada auto-approve, tidak ada default allow, tidak ada eksekusi ulang otomatis untuk aksi yang belum pasti berhasil.
- External PM assistant dahulu, internal multi-provider assistant setelah domain tools stabil. Bukan clone DeskWidgets.
- Prioritas pertama installer macOS yang benar-benar usable, checklist persisten, workspace, laporan agent dan approval terbatas pada adapter yang terverifikasi.

## Dokumentasi dan kontrak
| Dokumen | Isi |
|---|---|
| 00 Ringkasan ID | ringkasan produk, diagram, roadmap Bahasa Indonesia |
| 01 Product | scope, prioritas, user stories, non-goals |
| 02 UX | alur visual, navigasi, status & failure |
| 03 Architecture | komponen, boundary, proses & deployment |
| 04 Data | model, states, transaksi, event |
| 05 IPC/CLI/Tools | contract, metode, validasi, capabilities |
| 06 Herdr/Agent/Approval | adapters, routing, report, keputusan & race |
| 07 AI | external/in-app assistant, tools, memory |
| 08 macOS | native panel, widgets, layout, focus, accessibility |
| 09 Security | local threat model, auth, retry, privacy, recovery |
| 10 Implementation | urutan kerja, dependensi, deliverables, DoD |
| 11 Test/Release | matriks uji, target performa, packaging, rollback |
| 12 Decisions | ADR, asumsi, sumber, deferred decisions |

## Definisi sukses MVP
User dapat memasang aplikasi pada MacBook, membuat workspace + task secara manual, checklist dari widget tanpa kehilangan data setelah reboot, melihat agent Herdr jika tersedia, menugaskan task ke sesi yang valid, menerima laporan terstruktur, memberikan keputusan hanya ke permintaan yang masih valid, dan mereview task hingga selesai. Ketika integrasi tidak tersedia, UI menjelaskan batasannya dan fitur lokal tetap bekerja.

## Catatan scope
Project belum ada di repository yang terverifikasi pada saat dokumen dibuat. Jangan mengklaim code sudah diimplementasikan. Minimum macOS 14, single-user, local distribution, target waktu/ukuran di dokumen adalah baseline usulan; verifikasi OS dan hardware user pada milestone pertama. Apple Silicon target utama, Intel target tambahan jika resource tersedia. Referensi DeskWidgets MIT; jika mengambil kode, pertahankan pemberitahuan lisensi dan atribusi; UI Alena dibuat berbeda.

## Using and extending
- [User guide](docs/user-guide.md)
- [Adapter SDK](docs/adapter-sdk.md)
- [Phase 7 scope](docs/14-phase7-spec.md)
- [Implementation status](docs/IMPLEMENTATION_PLAN.md)
- [UI design blueprint (normative for visuals)](docs/design/ui-blueprint/UI_DESIGN_SPEC.md)
