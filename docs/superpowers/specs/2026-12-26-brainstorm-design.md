# Brainstorm jadi task

## Tujuan
Owner mematangkan ide lewat obrolan, lalu hasilnya menjadi task di project yang dipilih, setelah ditinjau.

Harus ada: tombol khusus, tempat ngobrol yang nyaman, dan tahap tinjau sebelum task dibuat.

Bukan tujuan: mengubah kode, mengirim task ke agent secara otomatis, menampilkan teks secara bertahap (streaming), menyimpan riwayat obrolan.

## Pendekatan
| Cara | Untung | Rugi | |
|---|---|---|---|
| A. Instruksi baku ke `claude` di terminal | Kode paling sedikit | Tampilan terminal; tinjau tidak dijamin | |
| B. Asisten bawaan (API key) | Chat biasa | Ditagih terpisah; tidak membaca kode | |
| C. `claude -p` di folder project | Membaca kode, pakai langganan, tinjau dijamin app | Kode paling banyak | **Dipilih owner** |

## Alur
1. Project dipilih di widget, lalu tombol **Brainstorm**. Tampil di dalam widget yang sama.
2. Obrolan berbentuk chat. Setiap pesan menunggu satu balasan, dengan tanda sedang berpikir.
3. **Jadikan task** meminta Claude merangkum obrolan menjadi usulan task.
4. Daftar usulan: centang, ubah judul, pilih **agent** atau **saya**.
5. **Buat N task** membuat yang dicentang lewat `tasks.create`. Tidak ada task yang dibuat sebelum tombol ini.

## Bagian teknis
- RPC baru `brainstorm.send {workspace_id, message, session_id?}` menghasilkan `{session_id, reply, tasks[]}`. Hanya owner UI: masuk `CLI_DENIED` dan `tool-exclusions.json`, sehingga agent tidak bisa memanggilnya.
- Daemon menjalankan `claude -p` di folder project dengan `--restricted`, `--tools "Read,Grep,Glob"`, `--output-format json`, `--json-schema`, dan `--resume` untuk pesan lanjutan. Pesan owner dikirim lewat stdin, bukan lewat shell.
- Berjalan di luar transaksi database, batas waktu 3 menit, satu panggilan per project.
- Kode proses `claude` berada di balik trait, supaya tes memakai pengganti.

## Kegagalan
`claude` tidak ditemukan, belum login, kuota habis, batas waktu, atau balasan tidak sesuai skema: pesan error ditampilkan, ketikan owner tidak hilang, dan tidak ada task yang dibuat.

## Batasan yang disadari
- Obrolan hilang kalau app ditutup.
- Obrolan ini terpisah dari `claude` yang berjalan di terminal.
- `claude -p` melewati dialog trust folder. Karena itu alat dibatasi hanya membaca, dan hanya folder project yang ditambahkan owner yang dipakai.
- Claude bisa membaca file di folder project dan isinya terkirim ke Anthropic, sama seperti memakai Claude Code biasa.

## Sudah dibuktikan
26-12-2026, `claude` 2.1.358 asli: balasan sesuai skema, `--resume` melanjutkan sesi yang sama, dan alat shell serta tulis file tidak tersedia. Ditambah `--strict-mcp-config` supaya server MCP owner tidak ikut aktif.
