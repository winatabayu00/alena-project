# 01 — Product scope, requirements dan batasan
## Tujuan
Membuat voice interface yang terasa seperti ngobrol: gaya Indonesia sehari-hari, intonasi sesuai konteks, onset cepat, bisa menghentikan jawaban, dan identity suara konsisten. Alena tetap aplikasi produktivitas native: Plan, Delegate, Monitor, Approve, Review, Report tetap independen. Voice bukan workflow baru yang mengunci navigasi.

## Feature matrix
| ID | Prioritas | Requirement & hasil |
|---|---|---|
| V01 | P0 | Speak/stop pada assistant reply final yang benar-benar tersedia |
| V02 | P0 | Voice engine local-first, model terpasang dan terverifikasi, offline speak test |
| V03 | P0 | Normalisasi Bahasa Indonesia, campuran Inggris, angka, singkatan |
| V04 | P0 | Personality: ramah, profesional, tenang; format teks tampilan tidak diubah |
| V05 | P0 | Voice settings, opt-in auto-read, test voice, fallback teks |
| V06 | P0 | Isolasi helper, cancel/restart, health/capabilities, bounded buffers |
| V07 | P1 | Text streaming → sentence/chunk segmentation → audio queue |
| V08 | P1 | Push-to-talk, permission mic, STT lokal, preview/edit transcript |
| V09 | P1 | Submit via existing assistant.message dan provider route; tool result final provenance |
| V10 | P1 | Per-turn context consent, history dan conversation binding yang konsisten |
| V11 | P1 | Voice session diagnostics, CPU/memory/latency benchmark, model manager |
| V12 | P2 | Hands-free sesi eksplisit, VAD, end-of-turn & barge-in |
| V13 | P2 | Emotion/prosody native jika model mendukung; capability-driven |
| V14 | P2 | Custom voice profile dari materi berizin; model assets immutable & revocable |
| V15 | P2 | Release bundled native, update/rollback, offline regression dan license manifest |

## User stories
- Sebagai owner, saya dapat menekan ikon speaker, mendengar jawaban dengan suara jelas, lalu stop tanpa memengaruhi status task.
- Sebagai owner, saya dapat bicara tanpa mengetik; transcript dapat diperiksa sebelum dikirim. Sesi hands-free hanya setelah opt-in.
- Sebagai owner, saya boleh memilih kecepatan, voice dan style sesuai capability, mengetahui model mana dipakai, dan menerima teks jika audio gagal.
- Sebagai owner, saya dapat menghentikan Alena ketika sedang bicara, lalu mengirim instruksi baru tanpa jawaban bertumpuk.
- Sebagai owner, saya tetap melakukan decision berisiko (dispatch, approve, review acceptance) melalui trusted native owner UI.
- Sebagai developer, saya bisa mengganti mesin TTS/STT tanpa mengganti ChatGPT atau core domain.

## Bukan scope
Training foundation model dari nol; clone suara tanpa consent; unlimited ChatGPT/API usage; memanen cookies/session token atau mengakses endpoint tidak resmi; mengirim raw mic ke cloud; hotword/background microphone; automatic approvals via audio; new cloud service or multi-user model; mandatory new external voice provider. Full duplex sejati bukan jaminan chained TTS; P2 mengimplementasi turn-taking dan barge-in terukur.

## Definition of done level fitur
Kode nyata pada UI → authorized alenad service → helper/provider → event/state; tests lulus; verify sound actual pada Mac; UI state truthful; runtime evidence; model/license documented. Jika environment tidak tersedia, tandai BLOCKED dengan langkah konkret, bukan IMPLEMENTED_VERIFIED. Jangan klaim voice expressive bila baru mengubah speed atau prompt text.
