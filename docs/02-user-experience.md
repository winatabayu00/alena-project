# 02 — UX, workflows and screens
## 2.1 First run
1. Open Alena.app → welcome: local storage, optional features, UI language/timezone.
2. Create/open local profile. Start/connect per-user daemon (normal user; user consent for login service).
3. Select starter widgets (Today, workspace, agents/attention, PM). No sample tasks unless **Try demo**; demo uses separate DB namespace and clear badge.
4. Optional Link Herdr: discovery shows real runtimes and version, user picks workspace and confirms mapping. Skip works.
5. Optional Assistant: Off / External PM / Internal provider; defaults off. Never ask for API key unless user selects provider.
6. Show dashboard and Desktop widgets preview. Restore menu bar is always available; permissions prompted only when features enabled.
7. User can later opt in to notification permission, start at login, calendar. Permission denial just disables that feature.

## 2.2 Navigation and surfaces
| Surface | Navigation/actions |
|---|---|
| Main app sidebar | Today, Inbox, Workspaces, Agents, Approvals, Reports, Assistant, Settings |
| Today | progress, overdue, tasks grouped by priority/date, quick add and checklist |
| Workspace detail | task list/board, agent links, activity, reports, files/evidence links, settings |
| Agent detail | name/provider/runtime, actual status and freshness, current task/run, report history, Open pane, explicit dispatch |
| Approvals | pending and history; exact target + request + option + safety; owner confirmation; stale/open-terminal state |
| Reports | per-run and daily summaries; filters; open evidence, export and review |
| Assistant | conversation, context scope chip, tool preview, pending user choice, provider fallback |
| Settings | desktop layout, workspace mapping, runtime adapters, assistant provider, secrets reference, privacy, storage/backup, login & permissions |
| Menu bar | toggle/restore widgets, quick capture, pending decisions count, open main app, disconnect runtime, quit UI/quit all |
| Desktop panels | independent, pinned low window level, configurable floating, native controls; limited screen clutter |
| Dynamic Island custom | compact status; click to expand; links to task/approval, no sensitive detail by default |

## 2.3 Desktop composition
Suggested starting layout (not pixel copy of reference):
```text
  macOS menu bar                  Alena status / timer / attention
                 [ small assistant status ]
+------------------+-----------------------+---------------------+
| Today 3/5        | Personal assistant    | Agents              |
| [x] Personal     | Conversation          | Codex     working   |
| [ ] TicketHub    | Task proposal /       | OMP       idle      |
| [ ] Asterion     | report / decision     | PM        ready     |
+------------------+-----------------------+---------------------+
| Workspaces       | Optional approval popover / report reader   |
| Inbox / Project  | Exact change, option, target, expiry         |
+------------------+---------------------------------------------+
```
Initial widgets: Today, Workspaces, Agent status, PM assistant; approvals & reports as widgets or separate windows, selected by user. For small laptop screens use one/two columns and compact modes; no fixed pixels. Support dark/light, opacity only where text contrast remains, drag without capturing entire background, keyboard navigation, reduced motion.

## 2.4 Main workflow
```mermaid
flowchart LR
  Plan[Plan / Inbox] --> Manual{Delegated?}
  Manual -- no --> Checklist[Manual checklist]
  Checklist --> Done[Completed]
  Manual -- yes --> Select[Target + prompt preview]
  Select --> Dispatch[Dispatch run]
  Dispatch --> Work[Agent working / progress]
  Work --> Decision{Needs user?}
  Decision -- yes --> Request[Exact request]
  Request --> Valid{Same current request?}
  Valid -- no --> Fallback[Open origin pane / reconcile]
  Fallback --> Work
  Valid -- yes --> Owner{Owner decision}
  Owner -- approve or supported option --> Work
  Owner -- reject/revise --> Revise[Explain / rework or stop]
  Revise --> Work
  Decision -- no --> Report[Completion report]
  Report --> Review{Owner accepts evidence?}
  Review -- changes --> Revise
  Review -- yes --> Done
  Done --> Daily[Daily report]
```

### Scenario A: personal task
Quick add from menu bar or desktop → choose workspace/plan day → persisted task appears everywhere → user checks → Rust validates status/revision & emits event → progress updates → user unchecks later (reopen audited). If daemon unavailable, display disconnected and preserve input locally in view; do not silently queue mutation where outcome unclear. Permit retry using same idempotency key only after reconciling.

### Scenario B: delegated TicketHub task
1. Owner creates task “Integrasi AI Tools”.
2. Assistant proposes target and prompt; owner reviews repo/path/agent, checklist and deliverable.
3. Rust atomically creates run and dispatch job, returns queued; job sends only to pinned live target. Show delivery state.
4. Agent bridge reports started/progress, Herdr status also visible. Runtime status alone does not modify task.
5. Agent requests decision (structured or adapter-detected). Attention widget differentiates “need attention” from actionable approval.
6. Owner reviews change details/options, approves one action or rejects with reason; invalid/ambiguous target → open pane.
7. Agent submits summary/tests/changed files/PR link and outcome. Valid successful report → awaiting_review; report with failure → blocked or failed run, task remains open.
8. Owner verifies evidence, accepts → task completed or requests revision → new/reused run only through explicit dispatch policy.
9. Daily report groups completed, ongoing, waiting, canceled, focus time, decisions and next work.

### Scenario C: external PM
Owner pins PM session in Settings, sends contextual question from widget; message shows queued/sent/delivery_unknown/replied. Structured reply links conversation + run/task, may propose action or create safe task if requested. Assistant-generated choices are distinct from permission approvals. A text reply to PM is not authorization unless user separately confirms an actionable decision.

## 2.5 Widget interactions
| Widget | Primary actions | Empty/error state |
|---|---|---|
| Today | quick add, check, reopen, detail, filter by plan date | no task → add; disconnected → last snapshot, disabled writes |
| Workspace | switch filter, view pinned project and progress | no workspace → create |
| Agent | show runtime state; open origin pane; choose assign | missing Herdr → link; stale → muted status, not idle |
| Approval | click card → exact details, option, owner confirmation; dismiss visibility only | empty; expired/stale/no adapter/unsupported → Open pane, not Send |
| Reports | latest report, open files/link, accept/revise in detail | no reports; report incomplete shows gaps |
| Assistant | scoped chat, compose, cancel pending, safe tool proposal | disabled/offline → local UI still available |
| Focus | start/pause/resume/end timer | owner chooses task optional; background timestamp recovery |
| Notes | create/edit; convert idea | local-only; conflict handling |
| Calendar | internal time blocks, permission-based calendar integration | denied → local scheduler unaffected |
| Status island | running count, time, alert; opens corresponding detail | hidden, compact, reduced motion, no sensitive preview |

## 2.6 Display state contract
- Task labels: To do, In progress, Waiting, Review, Done, Cancelled. Subcaption for blocked, revision requested, etc. Disabled checkbox on delegated active task opens review rather than silently completing; manual tasks are direct.
- Agent labels: Working, Idle/Done (turn only), Blocked, Unknown, Offline/Stale. Include source, observed time.
- Delivery: Queued, Sending, Sent/Confirmed, Failed, Unknown. Sent means runtime accepted input; not evidence execution.
- Approval: Pending, Decided (approved/rejected), Expired, Stale/Canceled; separate delivery status and resolution observed/unknown.
- All commands retain optimistic state only as pending; reconcile after ack/event. Duplicate click disabled; preserve input on validation error.
- Notifications dedupe by request/event ID. Quiet mode hides notification only, pending approval remains accessible in main app.
- “Approve once” or real option label; never universal yes. Unknown tool action or missing exact details → no direct approval. Dismiss does not approve.
- UI no fake counters, no success before durable ack (for state mutation), no running agent claimed when no runtime.

## 2.7 Interaction acceptance
User can reach every action from keyboard, close every native window while retaining menu bar, restore widgets after unplugged display, switch workspace without losing draft, see progress update in all open windows, reject request and leave task open, review a report, navigate to correct pane; demo behavior explicitly separated from real mode. Presentation should be tested on narrow laptop screens, Retina/scaled and external monitors, reduced motion, fullscreen/Spaces/Mission Control and Stage Manager.
