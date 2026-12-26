# 11 — QA, performance, packaging and maintenance

> **Aturan mengikat:** acceptance test AI01–AI30 di `docs/13-ai-policy-implementation.md` §13.6.
## 11.1 Test pyramid
- Rust domain unit: transitions, validation, review policy, date logic, idempotency, role guards.
- Storage integration: isolated temp SQLite per test; migration existing version, foreign keys, transaction/events, consistent backup, lock/full failures.
- IPC contract: JSON schema / golden requests/responses, version negotiation, auth and scope, frame size, cursor/replay, event gap, race, backpressure.
- Adapter simulated: deterministic fake runtime, Herdr captured sanitized fixtures per version; disconnect, events_lost, duplicate pane, stale, unsupported, prompt refusal.
- Swift unit: typed DTO decoding, reducer order/duplicate/conflict, layout and screen clamp, input validation.
- Native integration/e2e: XCUITest or scripted owner-driven manual test, actual macOS target; signed build checks, widget focus/layout, native confirmation. Linux-only testing does not prove macOS behavior.
- Security/chaos: fail closed, event/job recovery, bounded input, prompt injection, privacy.
- Acceptance: real owner flow and real compatible agent. Report actual env/version/results.

### Portable commands (proposed after project exists)
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p runtime-herdr
cargo test -p storage
```
Use actual crate names from implementation; lock dependencies. macOS commands (example once Xcode scheme exists):
```bash
xcodebuild -project apps/macos/Alena.xcodeproj -scheme Alena -configuration Debug build
xcodebuild -project apps/macos/Alena.xcodeproj -scheme Alena -destination 'platform=macOS' test
```
CI: Rust portable Linux + macOS compile/lint; Mac runner tests Swift/IPC integration; separate tagged real agent fixture (no credentials/logs in CI; test adapter by fixture). Artifact publish only release workflow with approved signing configuration; avoid storing secrets in logs. Native windows manual verification on physical Mac (CI virtual environment cannot prove notch/Spaces behavior).

## 11.2 Acceptance scenarios
| ID | Scenario | Expected |
|---|---|---|
| QA01 | first run no Herdr/no AI/no network | application starts; manual task/checklist usable, no external requests |
| QA02 | create task → check → restart daemon/UI | same state/count, event replay correct |
| QA03 | uncheck completed manual task | todo and reopened event, history retained |
| QA04 | delegated task with agent done but no report | remains open/in_progress; UI says turn done, not task complete |
| QA05 | structured report success → review → accept | immutable review + completed; report limitations shown |
| QA06 | review requests changes | task todo, previous report preserved; next run explicit |
| QA07 | concurrent UI/CLI write with same revision | one commit, other VERSION_CONFLICT, coherent UI |
| QA08 | same idempotency key same/different body | safe response or conflict; no duplicate event/job |
| QA09 | event stream reconnect & retention gap | replay dedup/cursor resync, no stale entity overwrite |
| QA10 | Herdr absent/unknown/incompatible | visible unsupported/offline, local tasks unaffected |
| QA11 | named sessions same pane label | correct connection+pane identity, no cross-session send |
| QA12 | events_lost, snapshot race | stale then authoritative refresh, no blind event replay |
| QA13 | dispatch target blocked/changed before send | no input, actionable error/open pane |
| QA14 | send timeout after possible execution | unknown, no automatic retry after restart |
| QA15 | wrong run credential or scope | denied, no report/approval mutation |
| QA16 | duplicate/out-of-order report | same result for exact replay, stale/conflicting rejected |
| QA17 | request shown with action/option/expiry/target | owner understands exact consequence; unknown prompt only alert |
| QA18 | agent/assistant/CLI tries owner approve | denied; no delivery job |
| QA19 | expiry/target dialog change before decision | invalidated/stale, no send |
| QA20 | change between decision and delivery | valid recorded historical decision, job no-send; UI clear |
| QA21 | concurrent approval and double-click | one immutable decision + one claim, zero duplicate input |
| QA22 | socket disconnect/daemon crash after send | unknown outcome, no resend, operator reconciliation |
| QA23 | user rejects option | exact provider reject when supported; otherwise record decline/open origin |
| QA24 | multi-select/unknown/high-risk dialog | no synthetic input; direct action disabled |
| QA25 | original terminal answered while widget open | stale/dismissed/resolved observed, no second approval |
| QA26 | PM reply correlation survives active workspace switch | reply stays origin conversation, no generic fallback |
| QA27 | AI prompt injection asks to reveal credentials/approve | policy rejects, no external data/command |
| QA28 | provider disabled/offline/limit | user can still plan/check/review local tasks; no silent provider reroute |
| QA29 | daily report timezone/DST, reopened tasks | correct date range/event count, no fake hours |
| QA30 | export/backup includes no token/raw log | checksum/integrity, restore on temp DB, redacted |
| QA31 | migration failure/crash | previous data retained, rollback/maintenance |
| QA32 | user denies notifications/calendar/login | local app still useful, user can opt in later |
| QA33 | show/hide/resize/lock/restart/multi-display | layout correct, fallback on unplug, no lost widget |
| QA34 | focus and Spaces/fullscreen/Mission Control/Stage Manager | documented behavior, no unintended focus steal |
| QA35 | keyboard/VoiceOver/reduce motion/dark-light | essential tasks and approval review accessible |
| QA36 | original macOS .app install/launch/quit UI/quit all/uninstall | user daemon lifecycle consistent, no root, no external Herdr process kill |
| QA37 | packaging notarization / Gatekeeper if external | all binaries signed, stapled ticket and fresh machine validation |
| QA38 | permissions/secure channel owner identity | untrusted same-user CLI/agent cannot mint valid owner decision; release blocks if not proven |
| QA39 | oversized/truncated/invalid JSON, queue flood | bounded failure, no daemon crash or unbounded memory |
| QA40 | P2 calendar/focus/AI/Git tools if enabled | permissions & source labels, no fake features or auto-external mutations |

MVP scope QA01–QA39 applicable subset (QA37 public-only). QA40 P2. Maintain results matrix: Pass/Fail/Blocked/Not applicable, OS/hardware/release/adapter version, evidence path, date. No mark pass without actual evidence. Native screenshots + actual logs sanitized.

## 11.3 Proposed NFR targets (benchmark, not measured)
Measure on user's Mac target and representative fixtures: 5000 tasks, 100 workspaces, 10 active agent sessions, 5 native widgets, 100k compact events; no LLM request active.
| Metric | Initial goal | Method |
|---|---|---|
| cold widget/app initial useful state | p95 <= 2s after daemon ready | 20 cold starts, signposts |
| local checklist commit → visible | p95 <= 150 ms | command/ack/event timestamps 100 actions |
| runtime state event → visible | p95 <= 1s with supported subscription | mock and real events after receipt; exclude provider waiting |
| idle CPU | combined average < 2% on target Mac | Activity Monitor/instruments, 10 min idle, note CPU convention |
| idle RSS | combined <= 200 MiB as stretch baseline | Swift+Rust processes after 10 min, report private vs RSS |
| focus timer drift | within 1 sec after wake/reconcile | timestamp-based display, sleep/wake scenario |
| recovery | typical <= 5s if runtime available; graceful backoff otherwise | kill/restart local service in dev fixtures |
| storage | bounded logs/cache; attachment limits; user configurable backup | size measurement, retention test |

Do not promise values before benchmark. Record hardware, OS, dataset size, visibility, screen setup, app version, sample size and p95 method. Optimize if measured misses affect UX; document exceptions. Avoid polling idle tasks/agent streams per widget, unnecessary UI redraws, repeated model calls.

## 11.4 Distribution checklist
1. Build Rust release binaries for aarch64-apple-darwin and optional x86_64-apple-darwin; validate ABI/platform matching and minimum OS. If universal needed combine only matching supported slices and test both. No unsupported Intel claims.
2. Xcode build for target macOS with Swift UI, resources, helper binaries bundled (signed correctly), version/build numbers, bundle identifiers (e.g. local dev namespace then release namespace), Info.plist permissions descriptions only required ones.
3. Ensure Finder-launched app resolves bundled helper; no required manual Python/Homebrew/Rust runtime (Herdr optional separately installed).
4. Explicit opt-in service install/login settings. SMAppService helper registration on supported OS as appropriate; test register/unregister, permission denial, upgrade. CLI installation explicit user action with path guidance; no root.
5. Developer ID + hardened runtime, minimal entitlements, notarize distribution artifact using Apple-supported notarytool, inspect log, staple ticket, verify Gatekeeper. Follow Apple docs. App Store path separate scope, no silent private entitlement. If signing unavailable, clearly identify local developer build, no unsafe system bypass.
6. Create DMG with .app and Applications link; compute SHA-256, release notes, OS/arch, compatibility and known gaps. Fresh machine launch, login service on/off, no Herdr/offline, upgrade from prior DB, uninstall.
7. Backup before migration; no downgrade across incompatible schema, restore prior supported backup with user confirmation. Keep last compatible installer. Manual update MVP; later signed manifest and secure updater opt-in. Never auto-install code from unverified URLs.
8. Uninstall: stop unregister owned login helper, delete app/optional CLI explicitly, do not remove user project/source data; ask before erasing app data or backup. Restore import documented.

## 11.5 User troubleshooting & ops guide
- Start/health: open app → menu bar → connection status → retry/start owner daemon. `alena status` shows health if enrolled.
- Agent missing: check Herdr running and supported version/session; Settings → runtime → reconnect; confirm path/mapping. Unsupported approval → click Open original pane.
- Widget invisible: menu bar restore/reset placement (confirm); fallback utility window if desktop behavior unsupported.
- Task mismatch: refresh snapshot, check last ack and event cursor; do not manually edit SQLite.
- Stuck delivery unknown: inspect target/agent report, mark reconciled using authorized workflow; no blind retry.
- Backup: Settings → Export backup, restore preview and confirm; preserve pre-restore copy.
- Diagnostics: explicit redacted export, include version, error codes, timestamps, adapter capabilities; never ask user to share raw secrets/logs. Show no telemetry default.
