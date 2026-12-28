# 05 — Streaming, cancellation, backpressure

## Independent capabilities
LLM text deltas only if authorized adapter supports stable incremental events; else final message. Nina returns batches by segment; pipeline can synthesize segment N+1 while playing N. True TTS audio chunk streaming only when provider supports it. Playback always sequential native buffers. Do not call segment-pipelining true model streaming or fake metrics.

## Speech policy
Canonical response remains existing persisted message. Speak only user-visible eligible assistant text, not thinking, raw tool traces, Markdown, credentials, control labels. Normal chat, explicit final read-aloud and optional short status announcements go through unified dedupe policy; step notifications must not duplicate answer.
Stable deltas -> bounded composer -> complete clauses/sentences; guard punctuation, abbreviations, decimal, links, code fences, ID units, proper names. Proposed 60–180 chars natural chunks, max current 240-char normalizer and validated 400-char synth; tune. Long no-punctuation text waits for justified boundary. Maintain offset and deterministic segment ID, process each prefix once; final reconciliation avoids duplicates. Providers with rewrites: hold unstable tail or use final-only; if spoken phrase contradicts final, stop and offer reread, canonical final text authority. No invented connectors or factual rewriting. Normalize numbers, date/currency accurately. Skip raw code/tables, use only user-visible prose; no invented summaries.

## Queues and protocol
accepted turn -> authorized provider -> stable text -> composer -> segment queue -> worker -> PCM queue -> AVAudioEngine -> terminal.
Start one synth in flight; overlap next segment only when within caps. Example text cap 4 segments/1 KiB normalized UTF-8; PCM 2–3s playable and hard 4MiB current IPC, tighter bounds. Base64 encoded overhead 4/3; enforce encoded limit before decode allocation. Current batch may exceed short audio cap; split or permit validated bounded single batch without deadlock. Bytes = frames*channels*bytes/sample with overflow checks, duration=frames/sampleRate. Format explicitly validated. Capacity backpressures producer; control not behind audio. Real-time capture ring overflow drops bounded oldest data, marks incomplete/review, counts overflow; never silently skip output chunks. Sequence gap cancels with retry. If adapter no backpressure, bounded buffer or final-only; no unlimited tokens. Exactly one terminal per generation/request.
Existing voice.synthesize per-segment base64 and deadlines kept. Add negotiated streaming only after transport audit, additive fields: protocolVersion, requestID, engine/model revision, generation, operation, frame sequence, sample rate/channels/encoding, terminal. Control ack is receipt, not guarantee physical cancellation. Schema in contracts is proposed semantic contract, not RPC.

## Stop order
1. Atomically increment generation/mark cancelled.
2. Stop player immediately; flush scheduled buffers, logically detach callbacks.
3. Cancel composer, pending synthesis, dequeue and response listener; signal app/provider cancellation if supported.
4. Supervisor owns child framing. If cancellation occurs mid write/read, bounded drain of known response or kill/reap/reset. NEVER reuse stream on unknown boundary. If model noncooperative, kill or drain safely, not indefinite lock.
5. Reject stale chunks/errors/terminals at queue, UI, dispatch, settings; late response cannot revive.
6. Canonical text and committed tool outcomes independent. New turn can proceed while worker resets; display readiness.

## Failure
Structured categories missing model, incompatible, permission/route lost, malformed PCM, queue overload, timeout, worker reset, provider unavailable. No text telemetry. Default stop utterance and show retry; optional explicitly approved local alternate at next full utterance only, with identity displayed. Retry beginning uses new generation; no silent mid-sentence mixing.

## Tests
- 400+ char reply, decimals, code, links, final reconciliation.
- stop during provider wait, composer, synth, first PCM, playback, after finish.
- 20 rapid stop/start; no stale frames audible.
- final-only and delta fakes, duplicate/out-of-order events, corrections.
- fake child partial-frame cancellation, timeout, malformed frame, crash; next request succeeds.
- cap reached/control bypass, no deadlock/blocking callbacks.
- sleep, route changes, setting changes, duplicate status and tool trace protection.
