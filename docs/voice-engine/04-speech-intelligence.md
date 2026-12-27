# 04 — Natural Speech and personality
## Two outputs, one factual source
Canonical assistant response remains authoritative for text display and audit. Build spoken segments from visible response (not hidden reasoning). Speech may remove markdown/readability artifacts and adjust delivery, never change facts, dates, amounts, status, negation, warnings, or approval semantics. No extra cloud model call required to speak. Optional style hint in existing authorized assistant prompt under versioned governance; disabled for strict reports/tool results.

Example:
- display: "Anda memiliki 3 agenda hari ini. Yang pertama mulai pukul 09:00."
- spoken: "Hari ini kamu ada tiga agenda. Yang pertama mulai jam sembilan pagi."
- do not transform "Belum berhasil mengirim" into "Sudah aku kirim."

## Pipeline
1. Receive visible assistant delta/final from trusted existing service. Ignore tool calls, tool argument JSON, raw diagnostics, hidden reasoning and redacted content.
2. Markdown parse: speak paragraphs, headings as sentence, list items concise, table high-level only if semantically safe; URLs/code omitted with explicit "Detailnya ada di layar" when relevant. Never read credentials or hidden data; user may opt to read explicit code content separately.
3. Language-aware normalization: numbers, decimals, currency, dates, timezone, abbreviations, acronyms, punctuation and English names. Preserve source string and mapping for audit/read-along. Deterministic golden cases; ambiguous names keep original pronunciation or dictionary override. Don't change units. Locale id-ID default and user-config override.
4. Style policy from context classification: neutral default; work/professional, casual/friendly, empathetic/tenang, urgent/clear, playful if independently appropriate. No pretending to feel or human status; no filler spam. On high-stakes or confirmations use neutral exact wording, no joking.
5. Segment into sentences, punctuation pauses and bounded clauses; avoid splitting decimal/time/initialism/URL/Unicode grapheme; aggregate tiny chunks, cap segment size; flush on final. Do not speak unstable streaming Markdown/code until parser knows boundaries.
6. Map abstract intent to provider capabilities: rate, pitch, pauses, conditioning or style tokens. Validate supported ranges, clamp, omit unsupported. Never pass invented SSML or raw tags to user speaker. Model cannot express emotion? use timing/sentence phrasing only and clearly label limited support.
7. Synthesize incrementally with bounded queue; maintain identity profile, sequence and generation.

## Data model examples
```json
{
  "text": "Hari ini kamu ada tiga agenda.",
  "locale": "id-ID",
  "style": "friendly",
  "rate": 1.0,
  "pause_after_ms": 180,
  "segment_index": 0,
  "source_message_id": "msg-fixture-01",
  "generation": 1
}
```
Only supported style fields sent to actual engine. Pitch/emotion parameters not assumed universal, and ASR cannot reliably infer user emotions. Optional classifier should use explicit user text/type of task and no sensitive psychological inference.

## Personality profiles
| Preset | Default diction | Prosody target |
|---|---|---|
| Friendly | aku/kamu, everyday Indonesian | medium pace, warm, short clauses |
| Professional | concise, exact statuses and dates | measured, clear |
| Calm | gentle, respectful | slower and natural pauses |
| Casual playful | light humor when invited | varied pitch if supported |
Persistent explicit preferences override presets; never override policy. Support stop talking, slow/fast change effective next segment or next turn, preview safe sample. No extra emotional fillers in every sentence.

## Streaming strategy
If provider supports reliable user-facing text stream, accumulate until speakable boundary. Proposed start segment min ~25 graphemes, max ~240, latency timer ~350–700ms for safe clause (tune actual). Final flush regardless minimum. Avoid fragmenting abbreviations. If no safe boundary or source revision unsupported, wait final. Respect backpressure (e.g. 2–4 seconds buffered PCM, max 2 synth jobs in flight but preserve order; baseline concurrency 1). Stop old generation when stream is canceled/revised. Do not speak superseded drafts. If app consumes spoken rewrite from model output, treat it as untrusted data, validate and compare to canonical; prefer deterministic transformation for P0/P1.

## Golden fixture examples
| Input | Expected property |
|---|---|
| Rp1.250.000 | Value retained: satu juta dua ratus lima puluh ribu rupiah |
| 09:30 WIB | jam sembilan tiga puluh, WIB retained |
| API, JSON, GitHub, SQL | dictionary/pronunciation, not letter spam by default |
| 3.5 GB | decimal and units retained |
| Deploy gagal; retry belum dilakukan | negative and unknown action status unchanged |
| `rm -rf ...` | code omitted by default; text remains visible |
| Pending: approve request #123 | prompt exact status, no claim approval |
| hari ini meeting lalu deploy ke production | correct code-switching according to chosen model |

Quality review: blind listening with owner-selected sample of normal conversation, reminders, mixed ID/EN, figures, serious notices, list/code. Compare canonical facts and naturalness; failures tagged pronunciation/prosody/content/style/latency. Voice identity only changed by user selection.
