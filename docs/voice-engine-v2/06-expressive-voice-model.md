# 06 — Expressive voice and audition

Natural speech requires (1) conversational wording, (2) phrasing/pauses, (3) acoustic expression, (4) interaction timing. Speed alone is insufficient. Improve Nina and latency first, then A/B.

## Existing LLM prompt
Use supported existing prompt extension, not second LLM request by default. Sample:
"Jawab seperti rekan ngobrol yang hangat dan jelas dalam bahasa Indonesia. Utamakan kalimat mudah diucapkan, ritme alami dan langsung ke inti. Boleh menggunakan 'nah', 'oke', atau jeda alami kalau sesuai konteks, jangan dipaksakan. Pertahankan fakta, istilah penting dan maksud pengguna. Jangan mengarang tindakan yang belum terjadi. Tampilkan kode/tabel/langkah rinci di UI; untuk suara gunakan teks yang memang ditujukan ke pengguna, bukan log atau sintaks mentah."
Preserve canonical truth, security instructions and tool permissions. Concise/casual/neutral styles must not impair accuracy. No artificial filler every response.

## Baseline
Nina v3 existing pinned Sherpa provider. Improve normalized pause/punctuation, segment boundaries, playback continuity. Speed/pause controls real; do not advertise emotional styles not implemented. Keep Apple on-device fallback optional and explicit.

## VoxCPM2 candidate
Upstream states expressive multilingual TTS, native Indonesian, voice design, 2B parameters, streaming. Model/runtime-specific capabilities require proof. MLX Audio candidate for Apple Silicon; test 4/8-bit variants vs baseline, verify model loader and generation, quantization artifact provenance and license. Actual disk and peak working set measured, no invented minimum. If native Swift runtime lacks model, optional isolated pinned helper may be feasible after ADR; no socket listener or mic data. Python runtime NOT mandatory until spike.

Provider reports model ID/revision, architecture, locales, sample format, proven style/voice conditioning, speed, incremental audio, cooperative cancellation, warm state, provenance. UI only exposes proven controls; style instruction not guarantee emotion. If voice design supported, create original warm Indonesian Alena preset, medium pace, clear articulation, consistent character. Use synthetic model-created or explicitly licensed/consented reference, no cloning identifiable speaker without authorization.

## Benchmark
Same target owner Apple Silicon machine: exact model revision/lock, quantization, OS, RAM, thermal conditions, format, text, output duration. At least 20 warm runs per representative short/medium class, 5 cold loads; separate warmup. Test greetings, multiclause, hesitant dialogue, empathetic/serious, prices/dates/abbreviations/names, ID/EN technical words, long continuous speech, repeated generations and interruption.
Measure first PCM and audible onset separately, generation time, RTF (wall generation/audio duration), peak RSS, system memory pressure/swap, idle and repeated memory, underruns, stop latency, failure. Vendor RTX 4090 numbers do not establish M1 numbers.
Blind audition random A/B, comparable loudness, no editing hiding artifacts. Owner plus additional listeners when available rate 1–5 naturalness, intelligibility, identity, pronunciation, rhythm and responsiveness; record preference/reason. Reference texts licensed/non-sensitive. Evaluate voice consistency across sentences.

## Proposed gates
No unacceptable Indonesian errors on critical names/numbers, naturalness owner >=4/5 or meaningful improvement e.g. 0.5 over Nina, clarity not regressed, no P0 queue/interrupt issues, owner accepts memory/battery profile. Warm first PCM <=1s target, sustained RTF <=1 where feasible; report end-to-end separately. If candidate misses latency but acceptable quality, optional quality mode only with owner approval. If no candidate passes, reject and continue Nina. No claims of human-like voice until audition.
Model install manual opt-in, size/license/provenance visible, digest checked, atomic activation/rollback. Do not ship unknown-license model. Generated output export separately reviewed. Voice identity immutable per turn.
