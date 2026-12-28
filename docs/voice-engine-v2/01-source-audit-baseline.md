# 01 — Source audit & gap register
## Evidence boundary
Baseline fixed to main 5faf610f9634c8a09422c014fbec763163a22f79; source inspection and existing documentation, not assistant execution. PR #21 reports scripts/test.sh passing. There is no independent CI run verified in this assessment; owner previously chose no CI. Re-run tests and record results at actual HEAD. Current docs status V02/V03/V06 verified (3/15), V01/V04/V05/V08/V09/V10/V12 in progress (7), V07/V11/V13/V15 not started (4), V14 deferred (1). Status is from existing project documentation, not new acceptance.

## Existing positive evidence
- apps/macos/Sources/Alena/Voice.swift: on-device DictationTranscriber for id-ID, macOS 26+ guarded. Silence/flush flow and partial transcript already exist. Swift owns mic/session.
- apps/macos/Sources/Alena/LocalVoice.swift: generation token and playback queue; local render settings; calls voice.synthesize and decodes base64 PCM.
- VoicePanel invokes voice.say for responses and some step notifications; entry points require common policy.
- crates/application/src/voice.rs: settings CAS, voice.speak reads committed reply by message/conversation, validates synthesis length/model (1–400 chars); download initiated explicitly.
- crates/application/src/spoken.rs: normalizer and 240-char segments; preserve canonical transcript separate from render text.
- crates/voice/src/worker.rs: supervised subprocess, env cleared, one serialized lock, 30 s timeout, 4 MiB PCM ceiling, ~120 s idle. Existing constraints valuable.
- crates/voice-worker/src/main.rs: Sherpa local inference; scripts/package.sh bundles/signs worker.
- docs/voice-engine/ and docs/12-decisions-and-references.md (locate actual directory): approved Apple STT, native session, mic not sent daemon, per-segment base64, pinned model, local distribution license caveat.
- contracts/tool-exclusions.json: voice settings/UI own feature; voice must not become a callable assistant action.
- Existing settings/persistence must remain source of truth; CAS prevents concurrent overwrite.

## Benchmark reported by existing project
Owner M1 16 GB / macOS 27.3, Sherpa-ONNX 1.13.8, Nina v3 revision 79ce45d25753e0ab3795199d9b7a9a392e6041ef, two threads. Cold start 0.86s; 20 runs warm p50 0.21s/p95 0.22s on sentence 4.1s audio. Reported RTF 0.05–0.21 and RSS about 298 MB. These are model/backend measurements, not audible end-to-end latency or listening-quality validation. Repeat on target machine and report exact revision, environment and test text.

## Gap register
| ID | Severity | Existing observation | Required change |
|---|---|---|---|
| G01 | P0 | generation and callback race risk across STT/playback/response | single session actor/epoch, stale reject at every boundary |
| G02 | P0 | cancelling caller mid-worker I/O may desynchronize framing | worker owner drains safely or kills/restarts; never reuse ambiguous stream |
| G03 | P0 | stop playback doesn't reliably stop synthesis | explicit cancellation, deadline and legacy noncancellable discard |
| G04 | P0 | local failure may switch to Apple voice partway silently | explicit fallback preference, clear indication, no mixed speaker per utterance by default |
| G05 | P0 | auto-submission after 1500 ms silence plus flush/finalization | preview mode, PTT and bounded handsfree end-of-turn gate |
| G06 | P1 | no semantic/acoustic completion decision | local VAD + Smart Turn gated experiment |
| G07 | P1 | full committed reply before TTS; step notification path can speak | stable eligible response deltas if adapter supports, single speech policy |
| G08 | P1 | queue bounded by buffer count rather than durations/bytes; default AsyncStream may grow | time/byte caps and explicit overflow policy |
| G09 | P1 | no explicit observable engine/chunk latency lifecycle | timestamp-only diagnostic counters + redacted error events |
| G10 | P1 | current profiles alter speed/pauses, not inherent expression | original persona text style + capable voice runtime A/B |
| G11 | P1 | download single long call, no cancellation | progress, cancel, atomic staging, digest checks |
| G12 | P1 | no production-quality barge-in/echo/false-positive gate | distinguish user speech from playback; PTT fallback |
| G13 | P0 release | code/model licenses and GPL dependency unresolved for public redistribution | component-level review, SBOM, notice and distribution decision |
| G14 | P0 integration | existing ChatGPT adapter uses Codex-specific backend; authorization/support not established here | retain adapter only if supported and authorized, disable unsupported path, official alternatives by owner decision |
| G15 | P2 | no validated expressive engine packaged for Apple Silicon | optional MLX provider, memory and latency benchmark before default |
| G16 | P1 | STT callbacks/transcription buffers may outlive session | bound buffers; finalize at most once; discard zombie callbacks |
| G17 | P1 | app latency/A-B listening not proven | fixtures, real device trace, user acceptance, publish benchmark raw metrics only |

Severity is proposed risk prioritization, not production incident evidence. Keep v1 feature IDs; map new gaps to them in implementation status, do not relabel verification without evidence.

## Audit first on new HEAD
Record git rev-parse HEAD, git status, relevant tests, dependency lockfiles; inspect call sites with rg for voice.say, voice.speak, voice.synthesize, start/stop, generation, tool progress, user turn submission. Trace one turn through Swift, transport, application and worker. Check actual current provider event schema before defining adapter. Record changed gap states as substantiated, no invented files or endpoints. Verify no duplicate mic/audio engine/session ownership. Review current model download and settings migration before editing. Avoid rewriting unrelated app modules.
