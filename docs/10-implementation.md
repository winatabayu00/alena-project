# 10 — Implementation roadmap

> **Aturan mengikat:** gate AI per fase di `docs/13-ai-policy-implementation.md` §13.7.
## 10.1 Method and order
Build native desktop proof + one complete task vertical slice first, then secure runtime integration. Do not build every theoretical crate at once. Each phase is an independently verifiable milestone, not a calendar promise. Estimate assumes one full-time developer/coding agent with access to a real Mac and provider fixtures; actual time depends on bridge API/version and signing. Indicative effort: P0 foundation+productivity+desktop ~2–4 weeks, P1 agent bridge/approval/PM/report ~3–5 weeks, robust package+validation ~1–2 weeks; P2/P3 after user uptake. No promised delivery date.

### Gate overview
| Phase | Exit deliverable | Depends |
|---|---|---|
| 0 | Native technical spike + architecture decisions | Mac + Xcode, Rust |
| 1 | Rust service + durable local task slice | 0 |
| 2 | Native productivity UI + widget manager | 1 |
| 3 | Real Herdr read-only + assignment and reports | 2; supported Herdr/provider |
| 4 | Decision center + review + external PM + report | 3; trusted owner auth & tested bridge |
| 5 | MVP installer, security/reliability & Mac acceptance | 0–4; signing if public |
| 6 | Internal AI + advanced productivity | stable MVP |
| 7 | Extensibility, optional platforms/WidgetKit | validated demand |

Every phase: inspect existing implementation, make small changes, run tests, evidence and status update. No “100%” from compile only.

## 10.2 Phase 0 — technical spike
| ID | Work | Acceptance |
|---|---|---|
| T00.1 | Inspect target Mac: OS 14+ baseline, architecture, Xcode/CLI tools, Rust stable version, Herdr version/installation, sample provider capabilities | matrix recorded; if user Mac older, decide minimum/change explicitly |
| T00.2 | Cargo workspace minimal binary & Xcode app; build script artifacts, Swift IPC to Rust ping/health | exact commands build/run from clean checkout on macOS; Linux Rust core build separately |
| T00.3 | Prototype low-level native window with task checkbox, move/resize, menu bar hide/show, desktop ordering and focus | actual Mac evidence for desktop mode; standard utility fallback; test screen change/fullscreen |
| T00.4 | Validate per-user daemon socket path/lock lifecycle, login registration and owner UI authentication approach (signed identity/XPC/user-confirmation) | owner-only approval authority design validated; if not, direct approval disabled; no global config edits without consent |
| T00.5 | Inspect Herdr raw socket and CLI capability, actual session snapshot/blocked fixture, decide supported agent version and structured bridge feasibility | read-only probe reliable; record adapter capability matrix and permission limitations |
| T00.6 | baseline ADR, docs, tests, CI (Rust portable and macOS runner) | no speculative API; lock baseline decisions; no sensitive fixtures |

Gate G0: prove Mac window/daemon integration and identity approach; architecture constraints confirmed. If Mac unavailable, continue portable development but block native claims.

## 10.3 Phase 1 — local core and task data
| ID | Work | Acceptance / test |
|---|---|---|
| T01.1 | Domain entities/state transitions & stable errors | unit transition tests (manual vs delegated, cancellation, review) |
| T01.2 | SQLx migrations, repository, versioning, foreign keys, WAL, backup | clean DB/migration/integrity, restart same state, archive safe |
| T01.3 | Private IPC transport/auth handshake, typed DTO, body limits, health | malformed/auth/bounded/reconnect integration tests |
| T01.4 | Atomic mutation + event + idempotency; outbox job infrastructure | race expected_version and dedupe, crash-after-commit replay |
| T01.5 | Workspace CRUD, task CRUD, priority/date/subtask/checklist, read filters | manual task complete/uncheck survives daemon restart, dates correct |
| T01.6 | CLI Clap + JSON; user auth path; docs + error mapping | CLI reads/writes same Rust services, no privileged approval command |
| T01.7 | Backup create and restore dry-run, retention and safe config | verify exported backup with integrity_check and isolated restore |
| T01.8 | Swift DTO and state reducer, snapshot/subscription | two clients see same committed state; event gap resync; disconnected read-only |

Gate G1: complete local vertical slice using actual DB and CLI + one native view, no Herdr or network required.

## 10.4 Phase 2 — productivity UI and desktop
| ID | Work | Acceptance |
|---|---|---|
| T02.1 | First run/local profile, navigation, Today/Inbox/Workspace detail | skip integration, real persisted task UI |
| T02.2 | Task editor, quick add, checklist/subtask/priority/date, review placeholder only if feature disabled explicitly | validation/reopen, updates everywhere; no mock production actions |
| T02.3 | Widget registry/manager, independent Today and Workspace windows | toggle/move/resize/lock, focus, restore |
| T02.4 | layout persistence by display/profile, menu bar and app lifecycle | remove display/reboot recovery, hide/show; no stranded window |
| T02.5 | Notifications basic, accessibility + dark/light/locale, error/empty states | keyboard and VoiceOver, no secret previews |
| T02.6 | Core + native UI e2e | manual workflow tested on target Mac, no internet |

Gate G2: usable actual to-do app for everyday work. Basic .app available to owner for dogfooding, integration remains optional.

## 10.5 Phase 3 — agent runtime and reporting
| ID | Work | Acceptance |
|---|---|---|
| T03.1 | runtime adapter port, fake fixtures, capability registry | unavailable/degraded states verified |
| T03.2 | Herdr version discovery, socket connect, CLI fallback for read, workspace/pane snapshot | named sessions separate; read-only safe; no automatic start |
| T03.3 | event subscription/recovery/staleness/backpressure | events_lost + resnapshot, no stale status success |
| T03.4 | workspace mapping and agent widget, “open origin” | pane focus only verified target, stale/no access explanation |
| T03.5 | run assignment/confirmation, durable dispatch worker and target revalidation | actual target receives one prompt, dup request no duplicate, unknown no retry |
| T03.6 | structured bridge enrollment/grants + CLI/MCP status/report | grant scope wrong run denied, report sequence idempotent, no token in args/log |
| T03.7 | task_run progress/report UI and evidence | report visible; agent done not completed; review state |
| T03.8 | tested adapter/provider capability matrix | at least one real provider report workflow and documented unsupported paths |

Gate G3: owner can monitor actual agents, dispatch explicitly and receive structured reports; no direct approval enabled without secure gate.

## 10.6 Phase 4 — decision center, PM and daily summary
| ID | Work | Acceptance |
|---|---|---|
| T04.1 | Decision domain, request fingerprint/expiry, one-time owner confirmation | stale/expired/wrong target/wrong option refused |
| T04.2 | Structured provider bridge decision delivery and separate state | supported request consumes matching decision exactly once, no auto-approve |
| T04.3 | Attention widget and dialog parser optional, safe fallback | blocked signal itself cannot approve; unknown parser opens original pane |
| T04.4 | Native decision center + report inspector and review | user sees exact impact/target; accepts only current report/checklist, revision cycle |
| T04.5 | Durable delivery outcome + reconciliation tests | crash/timeout/pane reuse/expiry between steps no blind send |
| T04.6 | External PM assistant pinned target + conversation/reply correlation | owner sends scoped prompt, real reply arrives, no active pane fallback |
| T04.7 | Daily deterministic summary, report Markdown/JSON export | accurate counts/limitations, timezone and late updates, no AI needed |
| T04.8 | Registry + MCP stdio, credential auth and feature rule CI | tool descriptor coverage; sensitive tools excluded; scoped client tests |
| T04.9 | P1 end-to-end and native privacy/security gate | tested real structured/approved adapter, other providers capability-gated; no unverified universal approve |

Gate G4: full flow Plan → Delegate → Monitor → Approve (supported scope) → Review → Report verified with demo fixtures + real compatible agent. If direct approval not feasible for provider, defer direct action openly and keep read-only alert; MVP release decision must name unsupported feature or test alternate structured bridge.

## 10.7 Phase 5 — packaging and release
| ID | Work | Acceptance |
|---|---|---|
| T05.1 | memory/CPU/idle/event latency benchmark baseline, optimize hot loops | targets docs/11 or documented measured exception |
| T05.2 | recovery, backup restore, upgrade path, data export/delete | test packaged build across restart and crash; no data corruption |
| T05.3 | Xcode bundle staged signed helper, launch item opt-in, manual CLI install/uninstall | executable path works from Finder, no root, user data kept by default |
| T05.4 | CI clean builds/lint/tests, macOS real-machine checklist & capability matrix | test artifacts and screenshots, exact OS/provider versions |
| T05.5 | distribution .app/.dmg, signing/notarization for external release | Gatekeeper verified on fresh Mac; if only dev build say so |
| T05.6 | README/user guide, troubleshooting, changelog, rollback, open gaps | release notes accurate, restore tested |

Gate G5: actual installable MVP package, not web demo. No pending critical security bugs; P0/P1 acceptance evidence. Owner manually tests checklist, workspace, agent report and supported approval. If signing credentials not available, ship local developer build only with clear limitations (no unsafe Gatekeeper bypass).

## 10.8 Phase 6 — internal AI + advanced productivity
| ID | Work | Acceptance |
|---|---|---|
| T06.1 | provider ports+one internal provider, secure credentials, opt-in context, cancel/budget | no external content by default, fixture tests |
| T06.2 | tool-loop policy, owner proposals and scoped memory/deletion | no self-approval, prompt injection fixture, visible source |
| T06.3 | Notes & ideas, task templates & convert-to-task, search | persistent, one source of truth, registry rule |
| T06.4 | Internal scheduler/focus, optional Calendar permission with Swift platform adapter | pause/restart/DST correctness, denied permission local fallback |
| T06.5 | Git/PR read-only adapters, opt-in provider data | actual evidence labels, no auto-merge/deploy |
| T06.6 | Dynamic Island native custom panel, animations, privacy | test notch/no-notch, fullscreen, reduced motion, no focus steal |
| T06.7 | Dashboard analytics, user-selectable widget catalog | correct counts and missing-data treatment |

## 10.9 Phase 7 — future
- Automation rules dry-run and bounded action catalog, approvals for external or high-risk.
- Additional runtime adapters with contract tests: tmux and standalone first if user needs; agent provider fixture per version.
- Optional native WidgetKit extension with lightweight UI and tested bridge; not live monitor replacement.
- Encrypted backup option, optional sync, cross-platform shell, plugin SDK and update pipeline only after security/design review; no public marketplace assumed.

## 10.10 Backlog management & AI coding prompt
Start with tickets T00.1–T00.6. Each issue includes scope/FR ID, dependency, service contract, migration impact, UI flow, tool exposure decision, tests, evidence. PRs small, CI gate; no deployment/merge automation by coding agent without owner authorization. Commit messages and changelog track phase IDs. Follow AGENTS.md, IMPLEMENTATION_PROMPT.md. Use status checklist per milestone:
- [ ] Real implementation, no fake runtime paths
- [ ] Contract & registry update / explicit exclusion
- [ ] Unit, storage, IPC, integration and native tests where relevant
- [ ] Failure/recovery/security evidence
- [ ] Docs, source version, limitations, review
- [ ] Owner feedback for UX and release-critical choices

## 10.11 Risks and critical path
| Risk | Mitigation |
|---|---|
| macOS desktop ordering/focus differs by OS | early G0 native spike and graceful normal-window fallback |
| Herdr/provider API changes | adapter capability discovery, version fixtures, no direct action unverified |
| same UID auth insufficient | validate trusted native decision channel; disable direct approval until passed |
| external action duplicate | outbox claim, idempotency, unknown delivery reconciliation |
| multi-language maintenance | typed versioned DTO, shared fixtures and Swift reducers, simple app service boundary |
| scope creep in AI or calendar | MVP gates, off by default, advanced features P2 |
| battery/memory | event-based single store, idle backoff, real benchmark before optimization |
| signing/access constraints | local development build vs distribution label, user approval, documented blockers |

## 10.12 Traceability overview
F01–F05 → T01.5/T01.8/T02.1–4; F06–F08 → T03.1–8; F09–F11 → T04.1–6; F12–F13 → T04.7/T02.5; F24 → T04.8 plus every PR; F22 → T01.7/T05.2; F23 → T05.3–6; F14–F21 → T06/T07 per feature. Each release note must list implemented vs deferred vs unsupported provider combination.
