# Implementation status

Baseline: [MASTER_IMPLEMENTATION_PROMPT.md](MASTER_IMPLEMENTATION_PROMPT.md). Updated 26 December 2026.
Test evidence and the QA/AI matrices are in [test-results.md](test-results.md); provider support is in [capability-matrix.md](capability-matrix.md).

- **IMPLEMENTED_VERIFIED**: UI or CLI path to the Rust service, exercised by a test or a recorded real run.
- **IN_PROGRESS**: built, but part of it has never run against the real thing. The gap is named.
- **BLOCKED**: needs something only the owner can supply.
- **DEFERRED_P3**: outside the approved baseline.

Tool column: `tool` means a registry descriptor exists; `excluded` means `contracts/tool-exclusions.json` lists the reason. A test fails when a method has neither.

| ID | Feature | Status | Paths | Tool | Evidence, gap and next action |
|---|---|---|---|---|---|
| F01 | Workspaces | IMPLEMENTED_VERIFIED | `crates/application/src/workspaces.rs`, Settings, CLI | tool (list) | `core::*`, XCUITest rename |
| F02 | Manual tasks and checklist | IMPLEMENTED_VERIFIED | `tasks.rs`, `Tasks.swift`, widgets | tool | XCUITest add, check, relaunch, widget checkbox |
| F03 | Today and Inbox | IMPLEMENTED_VERIFIED | `tasks.rs`, Plan view | tool | `core::qa01_03`; DST change not tested |
| F04 | Native desktop layout | IN_PROGRESS | `Widgets.swift`, `Navigation.swift` | excluded | `LayoutTests`, XCUITest. Unplug, Spaces, full screen, sleep need a person (QA32–QA34) |
| F05 | Main window | IMPLEMENTED_VERIFIED | `App.swift` and screens | n/a | XCUITest, contract tests. The six-menu bar is on the desktop only |
| F06 | Herdr monitoring and link | IMPLEMENTED_VERIFIED | `runtime-herdr`, `Agents.swift` | tool (agents) | Smoke test and a real run. Two same-named sessions not tested (QA11) |
| F07 | Dispatch | IMPLEMENTED_VERIFIED | `runs.rs`, Delegate view | tool (propose only) | Real Claude Code received a task; preview test |
| F08 | Agent reports | IMPLEMENTED_VERIFIED | `reports.rs`, Monitor and Review | tool (own run) | Real Claude Code sent progress and completion |
| F09 | Decisions and approval | BLOCKED | `approvals.rs`, `Decisions.swift` | tool (request only) | Rules tested with a software key. **Owner:** enrol Touch ID and approve a real request (QA38). Direct approval stays off until then |
| F10 | Review | IMPLEMENTED_VERIFIED | `runs.rs`, `RunInspector` | excluded | `agents::qa04_05`, `qa06`. Accept and revise have no UI test |
| F11 | External PM | IN_PROGRESS | `assistant.rs`, `Assistant.swift` | tool (reply) | Tested with a fake runtime. A real PM session has not replied; needs owner quota |
| F12 | Daily summary | IMPLEMENTED_VERIFIED | `reports.rs`, Report view | tool | `ai::qa26`. AI narration not built |
| F13 | Notifications | IN_PROGRESS | `Platform.swift` | excluded | macOS permission and click-through never exercised |
| F14 | Status panel | IN_PROGRESS | `Island.swift` | excluded | Builds and renders; full screen and focus behaviour not checked |
| F15 | Notes, ideas, templates | IMPLEMENTED_VERIFIED | `notes.rs`, `Extras.swift` | excluded | Core tests; screens decode real responses |
| F16 | Calendar and scheduler | IN_PROGRESS | `schedule.rs`, `Platform.swift` | excluded | Time blocks tested; Calendar permission never exercised |
| F17 | Focus timer | IMPLEMENTED_VERIFIED | `focus.rs`, `FocusView` | excluded | Service tests; Mac sleep not tested |
| F18 | Internal assistant | BLOCKED | `crates/assistant` | 9 tools | Fake model only. **Owner:** an Anthropic API key for one real call |
| F19 | Git and PR status | IN_PROGRESS | `git.rs`, `WorkspaceFooter` | excluded | Local status tested; the Git screen was not looked at |
| F20 | Analytics | IMPLEMENTED_VERIFIED | `ReportsScreen` | excluded | Counts from events; focus time only when recorded |
| F21 | Automation and adapter SDK | IMPLEMENTED_VERIFIED | `automation.rs` | excluded | Built ahead of P3. XCUITest creates and enables a rule |
| F22 | Backup, export, import | IMPLEMENTED_VERIFIED | `system.rs`, `portable.rs` | excluded | Restore, encrypted and attachment tests |
| F23 | Distribution | BLOCKED | `scripts/package.sh` | n/a | Unsigned `.app` and `.dmg` built. **Owner:** Apple Developer ID to notarize |
| F24 | Tool registry and MCP | IMPLEMENTED_VERIFIED | `tools.rs`, `apps/cli/src/mcp.rs` | n/a | `ai::*`; real Claude Code listed tasks over MCP |

## Gap-closing pass (26 December 2026, branch `feat/close-gaps`)

Gate: `scripts/test.sh` passed (96 Rust tests, 10 Swift tests, XCUITest, Herdr smoke). New methods are owner-only and listed in `contracts/tool-exclusions.json`; none is AI-consumable.

| Gap | State | Files | Evidence and limit |
|---|---|---|---|
| Silent model fallback | IMPLEMENTED_VERIFIED | `crates/assistant/src/lib.rs` | Request-shape and error tests. No real API call |
| Failed message shows why, owner retries | IMPLEMENTED_VERIFIED (service) | `assistant.rs`, `Assistant.swift` | Service test; the button has no UI test. Not in the widget's agent history |
| Provider, model and connection check | IN_PROGRESS | `assistant.check`, `Settings.swift` | Fake provider. **Owner:** check once with a real key |
| Brainstorm sends only after consent | IMPLEMENTED_VERIFIED | `brainstorm.rs` | Service test and XCUITest |
| Approval details, decision and delivery shown apart | IMPLEMENTED_VERIFIED (service) | `approvals.rs`, `Decisions.swift` | Tests with a fake agent. **Owner:** real request with Touch ID |
| Agents are told how to ask and collect | IN_PROGRESS | `runs.rs` | Text test. No real agent has followed it |
| Agent access: lifetime, renew, revoke, cleanup | IMPLEMENTED_VERIFIED | `auth.rs`, `runtime.rs`, `Settings.swift` | Service tests with a fake runtime; Settings controls have no UI test |
| Draft per agent, disconnected/stale/awaiting states, moved folder | IN_PROGRESS | `AgentChat.swift`, `Projects.swift` | Builds; no UI test. Herdr reports no starting, ready or waiting-for-input state, so none is shown |
| Review history, fuller daily report | IMPLEMENTED_VERIFIED (service) | `runs.rs`, `reports.rs` | `agents::qa06` |
| Review and blocked notifications | IN_PROGRESS | `Platform.swift` | Unit test of the notices. macOS delivery and click never exercised; a click opens the screen, not the item |
| Wide three-column widget | IN_PROGRESS | `Columns.swift`, `Widgets.swift` | One rendered snapshot with empty data. Not tested by automation |
| Release package | IN_PROGRESS | `scripts/package.sh` | `.app`, `.dmg` and checksum built; bundled `alenad` and `alena status` ran in an isolated folder. Launch from Finder, install and upgrade not rehearsed |

Not implemented: streaming replies from the internal assistant; a notification click that opens the exact item; drafts that survive a restart.
Not re-audited in this pass: calendar and reminders, focus timer across sleep, Git status, status panel, external PM with a real session, window behaviour (Spaces, full screen, sleep, monitor removal), VoiceOver and Reduce Motion.

## Claude chat (27 December 2026)
Design: `docs/superpowers/specs/2026-12-27-claude-chat-design.md`.

| Part | Evidence |
|---|---|
| Chat, permissions, expiry, stop, crash, restart, task run | `crates/application/tests/chat.rs`, stand-in engine |
| Claude Code JSON streams, deny, crash | `crates/assistant/src/chat.rs` test, stand-in program |
| Trust, permission card, deny in the app | XCUITest `testChatAsksBeforeATool`, stand-in program |
| Real Claude Code 2.1.358 | One run in a throwaway folder: two turns, permissions, a task reported to `awaiting_review`, access revoked on delete |

UI tests on the final code: two (chat, settings) failed once and were not rerun; both passed on the previous revision. Not verified: Alena's MCP tools used from a chat, questions and stop through the app's own screens, the changes view, VoiceOver. Not built: notification when a chat waits for permission; paging past 500 entries.

## Local voice (27–28 December 2026)

M0–M3 built: verified local Indonesian voice, spoken formatting, streamed replies, auto-read, push-to-talk, hands-free. Gate: `scripts/test.sh` without UI tests. Nothing was heard or spoken during testing; per-feature status and the owner checklist are in [voice-status.md](voice-status.md).

## Phases

| Phase | Status | What is left |
|---|---|---|
| 0 Foundation | IMPLEMENTED_VERIFIED | — |
| 1 Local core | IMPLEMENTED_VERIFIED | — |
| 2 Desktop and navigation | IN_PROGRESS | VoiceOver, reduce motion, multiple displays, Spaces (needs a person) |
| 3 Herdr, runs, reports | IMPLEMENTED_VERIFIED | QA11, QA20, QA25 have no test |
| 4 Approval, review, PM, MCP | BLOCKED | Touch ID approval, real decision request, real PM reply |
| 5 Packaging | BLOCKED | Notarization; install and uninstall not rehearsed; idle CPU and memory see `test-results.md` |
| 6 Advanced | BLOCKED | Real model call, Calendar, notification and status-panel checks |
| P3 | DEFERRED_P3 | WidgetKit (needs a signing team and App Group), more platforms, hosted sync, update service |

## Deviations from the master prompt

- **No CI.** The owner removed it on 26 December 2026. `scripts/test.sh` run locally is the gate.
- **Report narration by AI** is not built; the deterministic report is.
- **Screenshots are not committed.** They show the owner's name, and the repository is public.
- A separate `alena-mcp` binary does not exist; `alena mcp serve` is the entry point.
