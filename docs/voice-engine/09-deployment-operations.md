# 09 — Deployment, observability and operations
## Dev workflow
1. Read current repo/AGENTS, build existing baseline and document failures. Add voice feature flag disabled by default.
2. Run independent model smoke with installed dev dependencies, record exact hardware/revision/license/hash, actual WAV metadata/listening. Run native playback/capture spike on Mac.
3. Implement helper protocol and mock only as tests; real local inference behind adapter. Wire Rust service, native UI, existing assistant via stable events. Keep all existing core features offline usable.
4. Reproducible builds: Cargo fmt/clippy/test, platform Xcode actual scheme build/test, lock verified dependency versions and model manifest. Do not guess repo scheme.
5. Use dedicated portable tests on Linux for fixtures/schema/logic. macOS build/device/permissions/audio are separate real verification.

## Package layouts (adapt to existing app)
```text
Alena.app/Contents/
  MacOS/Alena
  Helpers/alenad
  Helpers/alena-voice-worker
  Frameworks/              # signed runtime dependencies if needed
  Resources/voice/        # schemas/manifest/samples; optional licensed bundled model
  Resources/licenses/
~/Library/Application Support/Alena/
  alena.db               # existing canonical DB
  Voice/Models/<id>/<pinned-revision>/
  Voice/Downloads/       # temporary, quota, remove partial
```
Follow actual existing app bundle paths, do not alter production database paths blindly. Runtime sockets short private per-user path selected by existing daemon. Helper started with managed lifecycle, absolute executable inside verified bundle. No root, no launch service opened to network, no user manually start process. Bundle runtime per arch; macOS 14+ primary Apple Silicon, Intel optional separate support lane. Optional model packs offline import with signed manifest/signature or trusted verified catalog, file hash and license review. User consent for network downloads; no startup auto-download.

## Release and update
- Ensure app works with voice off and no weights. Install/model activation only after real verify; model install/health statuses survive restart, interrupted downloads safely removed/repairable.
- Version lock: app/protocol/helper/model capabilities, voice config schema migration compatibility. Update helper atomically as app upgrade; preserve previous model revisions until verified new activation. Rollback config via explicit supported previous model selection; no silent voice identity change. If downgrade incompatible, export/backup and documented migration handling.
- Developer local build label; distribution signs all executables and frameworks with appropriate Developer ID/hardened runtime, notarize/staple/test Gatekeeper per Apple. No disabling security protections. Actual credentials not supplied: mark signing/notarization BLOCKED.
- Uninstall stop mic/worker, existing application uninstall policy, keep user data by default and offer explicit delete including models/profile. Backup existing settings/history by approved core mechanism, no transient audio and model blobs unless user opts.
- No publishing, external deployment or package redistribution until owner authorization and license gate.

## Required metrics
Report hardware, OS, arch, memory, model revision, helper build, thread count, output samples, text length class, cold vs warm, provider name/capability (not secrets), date. Local timestamps monotonic for duration. Define:
- TTS time to first audio: accepted synthesis → first native playable output / actual playback (report both).
- End-of-turn latency: speech endpoint → final STT; final submit → first assistant text; first safe text → first PCM; first PCM → actual playback; total separately. Cloud assistant variance not attributed to local TTS.
- RTF = wall time to synthesize / audio duration (lower than 1 is faster than speech); include concurrent STT+TTS and cold warm separately.
- STT WER/CER on transcribed gold Indonesian + English terms, proper nouns, noise; human task-impact accuracy on numbers/negation.
- Cancellation onset/stop button → last old audio sample; stale frames count, clipping, underruns, queue depth, crash rate, invalid input.
- CPU/RSS/peak memory and model size, battery/idle behavior on Mac, helper lifecycle/unload.
- Quality listening rubric (docs/10). No claims based solely on generated WAV size.
Gather metadata only by default. Logs local structured severity/component/session hashed or ephemeral ID/generation/error, no raw text/mic/user paths/credentials. Redacted diagnostic export with owner preview. Avoid permanent event journal flooding.

## Initial target SLOs (proposed, benchmark-dependent)
Warm TTS first actual audio p95 <= 500ms after safe text chunk; RTF < 1 CPU for chosen baseline, aim <= 0.5; stop old playback p95 <= 250ms on actual Mac; P1 STT 5s utterance p95 <= 2s after end for selected model; voice idle no hot mic, worker unload policy reduces memory; target additional idle CPU < 1% measured 2 min, no hard global app RSS claim. For P2 hands-free, end-to-first-audio report separated by provider latency; propose p95 <= 3s on representative connection, not promise. Threshold misses cause optimization or capability disabled/blocked; never quietly lower criteria. Owner chooses quality/latency tradeoff after results.

## Runbook
| Code / symptom | Recovery |
|---|---|
| VOICE_MODEL_MISSING | explicit install/import, keep text; don't auto-download |
| VOICE_MODEL_CORRUPT | quarantine, inspect pinned hash, explicit repair |
| VOICE_MODEL_INCOMPATIBLE | select compatible verified model or text only |
| VOICE_PERMISSION_DENIED | native permission UI, no prompt loop |
| VOICE_BUFFER_OVERFLOW | cancel bounded queue, offer shorter input/retry |
| VOICE_ENGINE_CRASHED | release mic/playback, next explicit run restart/backoff |
| VOICE_ASSISTANT_UNAVAILABLE | preserve text/local services, configured integration setup |
| latency too high | CPU profile, model/rate/chunk tuning, compare warmed bench, disclose |
| wrong pronunciation | dictionary entry or model switch after owner test |
| echo self-trigger | use push-to-interrupt / headphones, disable hands-free until verified |
| sleep/lock | end session, no resume without user intent |

## Verification artifacts
Actual tests, selected model manifests/locks/SBOM, sanitized benchmark CSV, voice-quality scores, screenshots of native states, audio samples only with consent and no personal data, build/sign logs, known gaps, user manual. Keep separate data file for results; proposed thresholds not measurements.
