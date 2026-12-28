# 04 — Intelligent turn detection and interruption

Natural conversation involves pauses inside thoughts, repairs, fillers, short affirmations and overlaps. Existing silence timer alone cannot distinguish thinking pause from completion. Example: "Alena, tolong ... eee, besok jam sembilan ingetin rapat" must not submit before "besok". Use VAD, completion analyzer and finalized transcript.

## Modes
- Push-to-talk: explicit release ends capture; optional transcript edit and send. No auto-submit on partial. Reliable fallback in noise.
- Review first: endpoint suggests end, display editable final transcript, Send or continue. Recommended first-run mode for unvalidated detector.
- Handsfree: explicitly enable active session; auto-submit one finalized nonempty transcript when analyzer/guardrails agree. Visible mic status; stop upon permission loss, sleep or session close. Never background activate by default.
- Read-aloud without mic independent. Barge-in only active conversation mode with validated echo/noise handling.

## Local analyzer integration
1. Reuse native capture tap; no second microphone, no daemon waveform. Resample outside real-time callback; Smart Turn reference audio rate 16 kHz mono but graph may receive extracted features rather than PCM.
2. Pin official Smart Turn v3.2 CPU ONNX model revision and SHA-256. Verify I/O shapes, dtype, upstream extraction, padding/truncation, silence handling and scoring. Compare native implementation against official local analyzer oracle using fixed WAV fixtures and numerical tolerances. Verify BSD code license and artifact terms.
3. Choose native runtime only after parity and arm64 packaging test; do not assume Swift package API. Helper receiving mic data violates existing ADR unless explicitly amended.
4. Ring buffer bounded by duration/bytes to model documented window; clear after turn; no raw audio logs. Configurable pre-roll/hangover avoid clipping.
5. VAD detects speech presence; completion analyzer estimates end from recent audio, not infallible semantics. Run async on candidate silence, not each callback. One evaluation per turn; ignore stale result.
6. Unavailable or low-confidence analyzer: continue within max duration; switch to visible silence or explicit review/PTT fallback. No silent submission of poor partial.

## Initial tuning proposals, not measured or upstream defaults
| Knob | Experiment range | Reason |
|---|---|---|
| Candidate pause | 300–500 ms | debounce then evaluate |
| Thinking grace | 1–2 s adaptive | tolerate fillers |
| Max turn | 45–60 s | bounded resources; finalize to review, not silent truncation |
| Pre-roll | 200 ms | preserve onset |
| Interrupt confirmation | 150–300 ms actual sustained user speech | reject playback leakage |
| Confidence threshold | calibrate against labeled data | no guessed score |
| Analyzer compute | p95 <=150 ms target | measure on target hardware |

Keep controls developer-only except simple modes. Any value unsupported by runtime must be disclosed.

## Endpoint decision table
| Condition | Decision |
|---|---|
| Active speech | keep listening, cancel pending endpoint |
| Silence, insufficient transcript | keep listening |
| Likely incomplete | listen; no submission |
| High calibrated completion | finalize STT, wait bounded final callback |
| Empty/uncertain final | review/retry, never empty send |
| Matching turn, review mode | editable transcript |
| Matching turn, handsfree enabled | send exactly once with unique turn/request ID |
| Late callback/generation mismatch | discard |
| Timeout/permission loss | stop or review |
| User Send/Stop | explicit intent takes precedence |

STT finalization ends input once, bounded drain, reconciles partial vs final, terminal once. New speech during pending finalization restarts only if no submit happened; otherwise new turn. Never call LLM on every partial. Typed input vs voice conflict must have one policy.

## Barge-in
While speaking, check capture active and echo mitigation verified. Assess native processing/AEC capability per route/device; avoid promising universal AEC. Alena's own audio must not be treated as user intent. Combine VAD, playback state and tested echo/noise detection. If uncertain, manual interrupt always available; disable auto-barge-in on unsafe routes.
Confirmed interrupt increments generation, stops playback, signals cancel synth/response, invalidates queues, starts new turn and preserves pre-roll. LLM cancel best-effort; committed tools/actions persist, no undo or duplicate. Before confirmation, no destructive cancel; optional ducking only if tested. After destructive cancel, do not auto-resume old speech unless user explicitly resumes with safe offset/new generation. Stop button bypasses full queues.

## Evaluation
Owner-recorded consented or synthetic non-identifying fixtures: silent hesitation, fillers, list continuation, ending conjunction, short complete request, "iya", TV, keyboard, room speaker echo, headset, ID/EN code-switch, fast/slow. Label complete/continue/ambiguous. Compare silence baseline on same data. Track false early-end, missed-end, duplicate sends, PTT accuracy, end-to-decision p50/p95 and false interruptions. No promotion until P0s cleared and owner accepts tradeoffs.
