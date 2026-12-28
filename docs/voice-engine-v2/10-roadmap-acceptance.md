# 10 — Roadmap and acceptance criteria

No percentage progress inferred from docs. Existing V1 status retains IDs; new implementation uses named milestone gates mapped to changed files and tests. Estimates omitted because coding/build performance depends on current HEAD, provider authorization and hardware.

| Milestone | Scope | Exit gate |
|---|---|---|
| M1 stabilize | G01–05, G08/09/11/16, provider eligibility | deterministic stop, no stale frames or duplicate sends, bounded queues, transparent fallback, existing tests |
| M2 conversational | G06/07/12, integration to app | calibrated local turn detection, PTT/review, supported incremental text or final-only, safe interruption |
| M3 expressive | G10/15/17 | capability-driven provider, reproducible candidate A/B, owner approval; optional only |
| M4 ship | G13/14/17, package/security and QA | install/update/recovery, docs and SBOM, approved integration, actual release decision |

## M1 execution order
A. Audit new HEAD; add regression tests around existing failure/races before refactor.
B. Voice session single authoritative generation, callback lifetime, cancel and exactly-once finalization; worker supervisor cancellation-safe framing and reset.
C. Queue limits time/bytes, synthesizer timeout, playback consistency, explicit fallback and errors; PTT/review.
D. Settings migration, download progress/cancel integrity; redacted timing instrumentation.
E. Run unit/integration tests and existing test script; capture failures, no claim "done" without logs.

## M2 execution order
A. Isolated analyzer parity + evaluation fixture set, default fallback. Introduce feature flag and native integration with CPU budget.
B. Integrate VAD/endpoint guards and STT finalization; calibrated threshold and no auto-submit before consent.
C. Audit supported provider events; implement eligible stable-delta only if available, else keep final. Unified speech policy, incremental segment composer and streaming capability negotiation.
D. Barge-in with echo-risk validation and PTT fallback; actual real-device testing. No network recording.
E. Compare against timer baseline; owner validates Indonesian pauses; promote mode when accepted.

## M3
Runtime spike and provenance -> provider registry -> isolated adapter (if GO) -> capability-based UI -> offline test, performance and audition -> optional release. Candidate rejection is successful evaluation, not obligation to ship. Nina remains stable. Keep existing personal-use model pin. Owner default approval separate from candidate code merge.

## M4
Full regression suite, signed package test, license/SBOM and model provenance, privacy review, compatibility/rollback, update docs and changelog. If legal or provider approval unresolved, block public-release milestone; do not bypass. Personal-use test scope documented. No mandatory hosted CI if owner prior decision stands; reproducible local results required.

## Measurement targets (proposed acceptance, NOT achieved)
| Metric | Start/end | Initial gate |
|---|---|---|
| Stop-to-silence | user Stop event -> actual audio silence | p95 <=150ms, device test |
| Confirmed interrupt-to-silence | decision -> actual silence | p95 <=150ms |
| Endpoint computation | analyze start/end | p95 <=150ms target |
| Endpoint latency | final human speech -> endpoint decision | report p50/p95; target p95 <=1.2s on clearly complete turns, ambiguity separated |
| Warm first PCM | segment request -> valid first PCM | Nina compare owner baseline; <=1s candidate target |
| Playback start | first valid PCM -> audio output | p95 <=250ms proposed |
| Audible first response | end user speech -> heard first AI audio | report component timings, no absolute LLM guarantee |
| RTF | synthesis wall time/audio duration | <=1 sustained candidate target |
| False early endpoint | labeled incomplete incorrectly submitted | <=5% proposed, zero critical truncation on acceptance corpus |
| False barge-in | playback/noise interpreted as user | 0 on core route fixtures; report broader rate |
| Duplicate/stale turn | duplicate submission or stale audio | 0 all deterministic stress tests |
| Download integrity | corrupted/missing/partial | 100% rejected and old model preserved |
| Memory | RSS and system memory pressure/swap | baseline compare; no runaway, no UI freeze, owner ceiling |
| Pronunciation | critical numeric/name cases | zero critical meaning changes on core fixture set |

Tune thresholds and confidence based on hardware/fixtures; justify modifications in ADR, do not lower gate unnoticed. Timestamps monotonic per run. Record t0 speech end labeled, t1 endpoint, t2 finalized transcript, t3 submit, t4 first eligible provider text, t5 segment queued, t6 synth request, t7 PCM available, t8 playback actual onset, t9 stop decision, t10 actual silence. Use acoustic/manual instrument to validate actual onset rather than scheduled callback alone. Do not log content. Report warm/cold, PTT/handsfree, provider final/delta, route, engine/model. Benchmark sheet examples/benchmark-cases.json.

## Test matrix
- Unit: normalizer decimals and bilingual, segment identity/order, state invariants, fake clock, migration CAS, schema validation, hash/path limits.
- Worker integration: fake child partial I/O cancellation, malformed/oversized bytes, crash, timeout, next request good, model unload, stale response.
- Swift integration: fake STT and renderer, review mode, session lifetime, queue limit, stop/interrupt while old callbacks in flight, route change, permission denial, offline.
- Real hardware: mic/headphones/speaker, ID/EN pauses, ambient noise, repeated turns, app sleep/resume, first/last-word clipping, performance, A/B.
- Package: clean install, upgrade preserves settings, model download consent/cancel, corrupted artifact reject, offline installed model, removed model repair.
- Security/license: no audio to third parties, no credentials in child/logs, unsupported authorization disabled, provenance/notice review.
- Regression: existing app chat, tools and read-aloud, no newly exposed voice action or duplicated side effect.

## Definition of done
Each milestone PR/commit references gap+existing V ID, tests/run logs, actual HEAD, acceptance evidence (not merely test implementation), unresolved blockers, flags, migration and rollback. Owner approval recorded where required. Update project docs/IMPLEMENTATION_STATUS.md and voice-specific status without inventing feature completion. If actual runtime/hardware unavailable say NOT RUN, not PASS. Review final diff for no unrelated modifications.
