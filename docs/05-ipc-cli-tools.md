# 05 — IPC, CLI and Tool Registry

> **Aturan mengikat:** `AGENTS.md` §4 dan §7, `AI_RULES.md` §8, `contracts/tool-registry.json`, `contracts/ai-policy.json`.
## 5.1 Private local protocol
Use versioned newline-delimited UTF-8 JSON-RPC 2.0-style protocol over local Unix domain socket. Request/response follow JSON-RPC fields; Alena-specific auth handshake and events are extensions. Not public HTTP, not Herdr protocol, not MCP transport. Initial negotiation accepts compatible major versions and reports feature flags/minor range. Max request 256 KiB initially; large attachments via managed import, max 20 MiB per file by policy, no arbitrary path reads from agent. Set timeouts, size bounds per method, bounded rate/concurrency. Subscription on dedicated socket; command connections use request IDs. No remote binding. Validate schemas/unknown enums; unknown optional fields handled by negotiated minor version. Reject unsupported major clearly.

### Envelope
```json
{"jsonrpc":"2.0","id":"r-1","method":"session.hello","params":{"protocol_version":"1.0","client_kind":"owner_ui"}}
```
Handshake also establishes authenticated actor from actual transport credential/scope; client_kind does NOT grant privileges. Credential exchange occurs out of band or through challenge over private channel, never echo in logs. Server returns actor_id, scopes/capabilities, protocol_version, event_epoch, max_frame_bytes, daemon health. Owner UI identity path in docs/09. Request after authentication:
```json
{"jsonrpc":"2.0","id":"r-2","method":"tasks.complete","params":{"task_id":"00000000-0000-4000-8000-000000000002","expected_version":3,"idempotency_key":"complete-task-2-rev3","confirmation":null}}
```
```json
{"jsonrpc":"2.0","id":"r-2","result":{"task_id":"00000000-0000-4000-8000-000000000002","status":"completed","version":4,"event_seq":24}}
```
Error response:
```json
{"jsonrpc":"2.0","id":"r-2","error":{"code":-32009,"message":"Task has changed","data":{"error_code":"VERSION_CONFLICT","retryable":false,"current_version":4}}}
```
Event notification (only scoped events):
```json
{"jsonrpc":"2.0","method":"event","params":{"epoch":"e-1","seq":24,"type":"task.changed","entity_id":"00000000-0000-4000-8000-000000000002","entity_version":4,"occurred_at":"2026-12-26T02:05:00Z"}}
```
For every mutating command, pass idempotency_key and expected_version where an existing aggregate is changed. Do not take actor from params. Cursor uses event_epoch+sequence, snapshot state & sequence captured together. Subscribe with last observed seq; server replays allowed events then streams newer events with explicit token/watermark (filtered scopes may omit sequence numbers; UI owner sees full minimal event sequence, restricted clients use server watermark rather than assuming contiguous authorized events). Retention/epoch mismatch returns RESYNC_REQUIRED. Deduplicate event seq and entity version; ack may follow event. DTO fields root IDs + summary + versions; read allowed full record via query.

## 5.2 RPC catalog (initial)
All methods must map to typed application service and enforce actor scope. Preview-only run proposals may be stored in an expiring owner-reviewed conversation record; no dispatch unless a separate owner UI command is confirmed. P0 initial; P1 follow. Output shapes documented in examples. Pagination cursor opaque + bounded limit default 50 max 200; stable sort by date + id. Any read may include freshness and version. User auth: owner_cli may manage manual tasks/workspaces if explicitly enrolled; owner_ui only decision/review/admin-sensitive actions. Agent only its run/report/context.

| Method | Purpose / inputs | Actor | Output or side effect |
|---|---|---|---|
| session.hello | negotiate version | all (auth required) | negotiated auth capability |
| system.health | daemon, DB, adapter status | owner; restricted agent | health redacted |
| snapshot.get | scope, pagination policy | owner | task/workspace/widget summaries + cursor |
| events.subscribe | after_seq, epoch, scopes | authorized | replay & stream |
| workspaces.create | name, mode, timezone, optional path | owner / scoped assistant only if allowed | workspace + version |
| workspaces.list/get | scope, cursor/id | scoped read | DTO |
| workspaces.update/archive | id, patch, version | owner | updated workspace |
| tasks.create | workspace_id,title,kind,priority,plan_date,due_date/due_at,description | owner / allowed assistant | task id/version |
| tasks.list/get | scope, date/status/tag filters | owner or scoped | paginated DTO |
| tasks.update | task_id, patch, version | owner / limited allowed tool | task |
| tasks.move | task_id, workspace/position, version | owner | task |
| tasks.start/pause/resume | task_id, reason, revision | owner | task |
| tasks.complete | task_id, version, explicit override reason if allowed | owner UI/CLI manual only | completed event |
| tasks.reopen/cancel | task_id, reason, version | owner | task |
| subtasks.create/set_checked | task_id/subtask_id, checked, version | scoped owner | subtask version |
| runtimes.discover/connect/disconnect | config ref, runtime choice | owner UI | connection status |
| workspaces.link_runtime | workspace_id, connection_id, external workspace id, version | owner UI | link |
| agents.list/get | runtime/owner workspace scope | owner / authorized assistant | observed status & freshness |
| agents.open_origin | exact target | owner UI | platform request (focus, not typing) |
| runs.propose_dispatch | task_id, target_session_id, prompt, expected_version | authorized assistant | preview-only owner-confirmation proposal, no send |
| runs.dispatch | task_id, target_session_id, prompt, expected_version, owner confirmation | owner UI | run id, job id, queued |
| runs.get/list | task/run scope | owner/agent scope | current run state/delivery |
| runs.report | run_id, seq, kind, status/outcome, summary, evidence | scoped agent bridge | report_id, task state, seq |
| runs.cancel_local | run_id, expected_version, reason | owner | cancel local jobs, no kill |
| approvals.request | run_id, external request ref, action details, options, target digest, TTL | scoped agent bridge or verified adapter | pending id; dedup |
| approvals.list/get | scope/state | owner; agent own request limited | DTO + freshness |
| approvals.decide | approval_id, decision/option_id, expected_version, fingerprint, owner-confirmation token | ONLY verified owner UI | immutable decision id, queued or no-send |
| reviews.submit | task_id, run_id, report_id, decision, notes, expected_version, optional override reason | owner UI | accept/revise event |
| reports.daily | local_date, timezone, workspace scope | owner / read-scoped assistant | deterministic counts and items |
| reports.get | report_id | scoped | immutable summary/evidence |
| assistant.message | mode, conversation_id, message, scope, approved context refs | owner UI | pending message/stream correlation |
| assistant.reply | correlation_id, run/PM link, content, optional proposals | scoped PM bridge | stored reply |
| assistant.cancel | conversation/msg id | owner | cancellation/result |
| widgets.list/upsert/delete | instance id, type, scope, frame/settings, version | owner UI | layout persistence |
| settings.get/update | allowlisted prefs, version | owner UI | settings |
| backup.create/restore_preview/restore_confirm | approved path, summary, owner confirm | owner UI (manual create may allow CLI) | job + report |
| tools.list | actor scopes, feature flags | scoped | safe descriptors |

P2: notes.*, focus.*, calendar.*; Git inspect, metrics query, tool registry health. Do not expose placeholder endpoints in production. Each write method documents allowed actor, validations, transition, idempotence, event, failure and recovery. Strict error codes: BAD_INPUT, AUTH_REQUIRED, FORBIDDEN, NOT_FOUND, VERSION_CONFLICT, IDEMPOTENCY_CONFLICT, INVALID_TRANSITION, ADAPTER_UNAVAILABLE, UNSUPPORTED_CAPABILITY, TARGET_STALE, APPROVAL_EXPIRED, REQUIRES_USER_ACTION, DELIVERY_UNKNOWN, RATE_LIMIT, DB_UNAVAILABLE, RESYNC_REQUIRED, INTERNAL_ERROR. No stack traces return to UI.

## 5.3 CLI user commands (planned, examples)
All commands below are proposed Alena commands, not existing APIs:
```bash
alena status --json
alena workspace create "TicketHub" --mode project --path ~/src/tickethub-stack
alena workspace list
alena task add "Implement AI Tools" --workspace <workspace-id> --priority high --kind delegated
alena task add "Review catatan kemarin" --workspace <personal-id> --plan-date 2026-12-26
alena task list --today --json
alena task done <manual-task-id> --version 3
alena task reopen <manual-task-id> --version 4
alena agent list --json
alena run show <run-id>
alena approval list --pending
alena approval show <approval-id>
alena report daily --date 2026-12-26 --timezone Asia/Jakarta --format markdown
alena mcp serve
```
Agent-only commands (credential already securely enrolled; do not send token via argv, prompt or stdout):
```bash
alena agent report --run <run-id> --seq 1 --kind progress --summary "Implementasi service selesai"
alena agent report --run <run-id> --seq 2 --kind completion --outcome success --evidence-file report.json
alena agent request --run <run-id> --request-file decision-request.json
alena agent decision --request <approval-id>
```
CLI dispatch/approval UX: owner CLI may open native approval/dispatch confirmation, never directly approve or issue a privileged keystroke. No `--yes` shortcut for owner-only security actions. Agent grants limited and no shell interpolation. JSON stdout only for --json/MCP, logs stderr. Exit statuses: 0 explicit success, 2 args/schema, 3 auth/scope, 4 state/version, 5 service/adapter unavailable, 6 delivery unknown, 1 unexpected. Human output includes next action. Completion ack distinct from run status. No automatic retries for non-idempotent operations.

## 5.4 Unified Tool Registry
Functional capabilities are defined once in Rust application service. Registry descriptor: name, version, title, description, input/output JSON Schema, actor scopes, risk class, requires_user_action, provider availability, idempotency semantics, audit event, service mapping. `contracts/tool-registry.json` gives starter descriptors. Use versioned JSON Schema and runtime validation; descriptor does not grant access. Tools exposed only by policy+capability; assistant not privileged. Tools must take explicit workspace/task IDs, not “whichever is active.” Tool result includes source/version/freshness as needed. No unbounded list, wildcard file access, raw command.

| Risk | Examples | Default policy |
|---|---|---|
| R0 read | list tasks, daily summary, report own run | scoped allow |
| R1 local write | create task, note, report progress | explicit owner intent and actor scope; audit; assistant bounded by configured policy |
| R2 external action | dispatch to agent, external provider upload, calendar write | owner action required, explicit target/context |
| R3 privileged/high-risk | approval decision, permission escalation, secrets, arbitrary shell, config changes | not model-callable; owner UI only or unsupported |

For MCP, prefer stdio process using maintained Rust SDK with supported negotiated protocol. MCP client exposes only registry subset; own auth/capabilities enforced by daemon. MCP stdout protocol-only. No `tools/call` tunnel into unrestricted RPC. Use structured errors and output schemas compatible with selected client; pin supported protocol versions and run compatibility fixtures. New features may stay UI-only with documented exclusion; e.g. credential changes, restoring backup, granting permissions, approval decisions.
