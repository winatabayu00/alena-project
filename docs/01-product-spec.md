# 01 — Product specification
## 1.1 Product positioning
Alena is a privately owned standalone productivity and AI workspace for macOS. Primary persona: Fadias as developer/project owner who uses Herdr and multiple coding agents across projects (e.g. TicketHub, Asterion, personal work). It also works as a general-purpose checklist without agents. A personal assistant coordinates planning; coding agents execute; user controls final decisions and verification.

### Problem
- Tasks and deadlines scattered across terminal sessions, repositories and notes.
- A blocked agent waits while its operator is looking elsewhere.
- Finished agent turn ≠ accepted task. Reports and review evidence are often unstructured.
- User needs persistent, low-friction desktop interactions, not another web dashboard or obligatory chatbot.

### Outcomes
- Today view accurately shows outstanding and completed items after restart.
- User can identify which workspace, task and real agent needs attention.
- Report, decision and review are linked to correct task and run.
- User can answer a supported permission/choice from an independent native widget, with clear fallback.
- User can work offline and without Herdr or external LLM. No external server/account required.

## 1.2 Roles and boundaries
| Role | Responsibilities | Forbidden |
|---|---|---|
| Owner | Creates, delegates, reorders, checks manual tasks, reviews results, approves requests, manages settings | Silent broad grant via tool |
| Personal assistant (external/internal) | Suggests plan; reads scoped data; creates task when asked; requests delegation, summaries, decisions | Self-approval, treating terminal text as authorization, credential access |
| Coding agent | Executes assigned work in own provider/session; sends progress/report; requests input | Acting as owner, assigning itself arbitrary workspace scope, marking verified completion for delegated task |
| alenad | Enforces scope, validates, commits, dispatches, audits, reconciles | Bypassing provider restrictions |
| Runtime (Herdr) | Discovers panes/agents, displays state, sends supported input | Authoritative business task status |

Single local OS user in MVP. Names such as PM, Codex are display labels; real identity is run binding credential + target references. No multi-tenant roles or cloud collaboration yet.

## 1.3 Workspace modes
- PERSONAL: notes, reminders, routine tasks; no repository or agent needed.
- PROJECT: directory/repository optional, one or more linked runtime workspaces, agent mapping, task board, report history.
- INBOX: system default workspace for uncategorized quick captures. Can move tasks to another workspace.
- Workspace archive is non-destructive. Move open tasks or archive with history; no automatic deletion of terminal workspace or source repo.
- A project can link multiple Herdr sessions/projects; do not infer equivalence from same title. User confirms path/identity. A workspace may contain unrelated tools or no code.

## 1.4 Feature catalog
| ID | Feature | Priority | Acceptance (product-facing) |
|---|---|---|---|
| F01 | Workspace CRUD/archive | P0 | create/name/color, optional local directory, filter tasks; archive retains history |
| F02 | Manual task CRUD / checklist | P0 | quick add, edit title/body, priority, due date, subtask, check/uncheck, reopen, reordering, persist after restart |
| F03 | Today & Inbox | P0 | show dated/overdue tasks + explicitly planned today; progress uses eligible tasks, no forced completion |
| F04 | Native desktop layout | P0 | per-widget show/hide, move/resize/lock, persistent monitor-safe layout, menu bar restore |
| F05 | Main app | P0 | navigation, task inspector, workspace filter, reports and settings; offline states |
| F06 | Herdr monitoring/link | P1 | link explicit runtime, view status and freshness, open matching pane, reconnect without duplicating tasks |
| F07 | Assignment & dispatch | P1 | explicit target, exact prompt preview, task/run correlation, acknowledgement; uncertain delivery not auto-retried |
| F08 | Agent reports | P1 | progress, outcome, evidence and attachments under scope; report readable from widget and task detail |
| F09 | Decisions/approval | P1 | review exact request, option list, owner decision, delivery outcome, safe fallback for unsupported dialog |
| F10 | Review workflow | P1 | report moves delegated task to review only after validated submission; accept/revision with history |
| F11 | External PM assistant | P1 | configure pinned PM target; send message & structured reply; approval stays in owner UI |
| F12 | Daily summary | P1 | deterministic task/event summary; date/timezone filter; copy/export Markdown |
| F13 | Native notifications / attention | P1 | actionable link to detail; no approve in locked notification; de-duplicate, quiet hours |
| F14 | Dynamic Island-style panel | P2 | compact working/blocked status, expands on explicit action or configured event, never steals focus |
| F15 | Notes, ideas, templates | P2 | create/edit/search local notes, convert idea to task with origin link |
| F16 | Calendar/internal scheduler | P2 | time blocks, due reminder and focus session; calendar access opt-in only |
| F17 | Focus timer | P2 | start/pause/end, recover elapsed from timestamps, one active session per configured scope |
| F18 | Internal AI assistant | P2 | pluggable local/remote provider; context preview, constrained tool registry, tool audit |
| F19 | Git / PR integration | P2 | read-only local status; opt-in provider integration; no merge or deployment tool by default |
| F20 | Productivity analytics | P2 | explain task throughput/counts; no fabricated hours, exact focus duration only if tracked |
| F21 | Custom automation/adapter SDK | P3 | rule preview, scoped tool capability, manual approval on mutations, no arbitrary scripts by default |
| F22 | Backup/import/export | P0 backup; P2 advanced | SQLite consistent backup, dry-run restore, local JSON/Markdown export with redaction |
| F23 | Update/distribution | MVP manual; release | signed/notarized artifacts if externally distributed, explicit install/start permission |
| F24 | Tool registry/MCP | P1 baseline | allowlisted safe tools reuse Rust services, new functional features registered or documented exclusion |

### MVP composition
P0 + F06–F13 + F24 scoped read/report/request tools + basic backup; installable .app, manual update. Agent-mediated approvals must have at least one supported structured decision adapter or a verified safe terminal UI adapter with fail-closed guard; unsupported prompts remain attention alerts with open-pane action. Native WidgetKit, voice, phone sync, multi-user, cloud, public automation marketplace are **not MVP**.

## 1.5 Task details
Title (1–200 chars), description/markdown (bounded), workspace, priority (low/normal/high/urgent), optional due instant/local date, optional plan date, tags, estimate, subtasks/checklist, created_by, assigned run/agent if delegated, evidence, related repo/PR as link, timestamps, status, revision. Manual tasks have explicit owner checkbox, reopen restores todo; delegated tasks go through review even if agent sends completion report; outcome review can reject with checklist of changes. Cancellation and pause distinct and audited. Search includes title, notes and status. No full-disk index by default.

## 1.6 User stories and examples
- As owner I open Mac and see Inbox, Today's progress, overdue tasks, and workspace next actions; I check a personal task and it remains checked after restart.
- As owner I see blocked Codex on TicketHub, understand exactly what it asks, and choose a safe option in decision center; if its pane changed I get an honest stale request and open terminal.
- As owner I ask the assistant “apa prioritas hari ini?” It reads actual tasks and separates estimates from evidence, asks before sending task to agent.
- As agent I submit progress and a completion report for my own run; I receive valid ack; if the report lacks tests I can declare unverified and wait for review.
- As owner I can use Alena without internet and can switch all integrations off; no tasks disappear.
- As owner I can inspect or export local reports, clear retained content, and restore a known-good backup.

## 1.7 Product metrics (targets, not measured)
Completion rate = completed eligible tasks / eligible tracked tasks (exclude canceled; define period by plan date; show numerator/denominator and no divide-by-zero). Task throughput = accepted/manual completions by event within requested range. Agent blocked time = observed interval only, mark gaps unknown. Report/approval latency = daemon receive to visible UI, not agent network latency. Focus time only from real timer sessions; no screen surveillance. No analytics sent by default.

## 1.8 Non-goals
Not IDE, not terminal multiplexer, not arbitrary remote command tool, not monitor for employee activity, not exact reproduction of DeskWidgets, not provider-specific permission bypass. Not storing SSH passwords, secrets or entire terminal transcript by default. No auto trading or external financial actions. No forced multi-agent scheduling when user just wants personal checklist.
