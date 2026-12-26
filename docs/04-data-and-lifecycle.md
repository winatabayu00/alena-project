# 04 — Domain data and lifecycle
## 4.1 Canonical entities
All entity IDs UUID strings, human-friendly short codes optional (display only). All persisted instants UTC RFC3339, date-only fields YYYY-MM-DD with workspace timezone semantics; do not coerce due date-only to UTC midnight. Every mutable aggregate has monotonic version and updated_at. Text lengths bounded by application. Database constraints complement domain rules, not replace them. Schema file is bootstrap draft executable on SQLite; migrations split and immutable after real deployment.

| Entity | Important fields & relationship |
|---|---|
| workspace | id, name, mode, path, timezone, archived_at, version |
| tasks | workspace_id, title, description, kind manual/delegated, status, waiting_reason, priority, plan_date, due_date / due_at, position, version, completed_at |
| subtasks | task_id, title, checked, checked_at, position, version |
| tags / task_tags | workspace unique normalized label, join |
| runtime_connections | runtime kind, endpoint reference, name, observed generation/status, capabilities |
| workspace_links | confirmed local workspace ↔ external workspace identity (connection and runtime workspace id) |
| agent_sessions | connection + external pane + occupant identity/generation, current runtime status/observed_at, mapped workspace; not persistent credentials |
| task_runs | task, target agent session, target binding fingerprint, business state, started/ended, generation/revision |
| agent_grants | hashed/opaque token reference, run + scopes, expiry/revocation |
| report | run_id, kind progress/completion/failure, sequence, summary, evidence, outcome, submitted_at |
| approval_requests | run_id optional for independently discovered attention only if actionable policy permits; agent binding, immutable fingerprint, details/options, state, expiry, version, source |
| approval_decisions | one immutable owner decision per request, selected option/reject/reason, decision time, owner actor |
| jobs | domain command effects (dispatch, approval delivery, assistant send), dedupe key, target fingerprint, delivery state, attempts, claim, result |
| review_records | task/run/report, owner decision accept/revise, notes/evidence |
| conversations/messages | scope and mode/provider, sender, reply correlation, delivery job; no secrets |
| widgets | type + instance + workspace scope/settings/frame/profile/display reference |
| notes/focus_sessions/time_blocks | user-authored content/time data; P2 |
| domain_events/idempotency_keys | durable sequence, type, version, actor, scoped payload; dedupe write |
| settings/secret_refs/attachments | versioned prefs, opaque references, managed file hashes/content type |

Relationships:
```mermaid
erDiagram
 WORKSPACES ||--o{ TASKS : contains
 TASKS ||--o{ SUBTASKS : has
 WORKSPACES ||--o{ WORKSPACE_LINKS : maps
 RUNTIME_CONNECTIONS ||--o{ WORKSPACE_LINKS : binds
 RUNTIME_CONNECTIONS ||--o{ AGENT_SESSIONS : observes
 AGENT_SESSIONS ||--o{ TASK_RUNS : targets
 TASKS ||--o{ TASK_RUNS : attempts
 TASK_RUNS ||--o{ REPORTS : produces
 TASK_RUNS ||--o{ APPROVAL_REQUESTS : asks
 APPROVAL_REQUESTS ||--o| APPROVAL_DECISIONS : has
 TASK_RUNS ||--o{ JOBS : dispatches
 TASKS ||--o{ REVIEW_RECORDS : verifies
 REPORTS ||--o{ REVIEW_RECORDS : supports
```

## 4.2 Task state machine
Canonical states: `todo`, `in_progress`, `waiting`, `awaiting_review`, `completed`, `cancelled`. waiting_reason only in waiting: `paused`, `agent_blocked`, `approval`, `dispatch`, `dependency`, `other`. Not a second independent state.

| From | Event / actor | To | Guard and side effects |
|---|---|---|---|
| create | owner or allowed assistant with explicit intent | todo | valid workspace, manual/delegated kind |
| todo | owner manual start | in_progress | manual, not archived |
| todo | owner approves explicit delegation | waiting(dispatch) | pinned target, create run + queued job atomically |
| waiting(dispatch) | authenticated agent start / acknowledged run start | in_progress | same bound run; sending prompt alone not start |
| in_progress | run-blocked report / owner pause | waiting | update reason; approval link if applicable; no forged agent status |
| waiting | owner resume or authenticated run progress | in_progress | no unresolved required decision for run; owner pause not canceled by agent report |
| todo / in_progress / waiting | owner manual checkbox complete | completed | manual task, explicit check; completed_at; incomplete subtask handling below |
| in_progress / waiting | valid completion report with success outcome | awaiting_review | same run, no required pending approval; evidence captured; missing evidence shown not silently verified |
| awaiting_review | owner accepts | completed | report exists, review record immutable; confirmed evidence/checklist policy |
| awaiting_review | owner requests revision | todo | record revision, previous run stays reported; new run on next delegation |
| completed | explicit owner reopen/uncheck | todo | clear completed_at, preserve completion event; delegated new attempt if assigned |
| todo / in_progress / waiting / awaiting_review | owner cancels | cancelled | cancel local queued jobs; no automatic external process kill; invalidate approvals or mark stale |
| cancelled | owner restores | todo | record reason; new dispatch only explicitly |
| waiting | run failed/lost | waiting(other) | report failure/unknown; owner retry/reopen; no completion inferred |

Manual checklist UI: if manual has unchecked required subtasks, allow explicit owner confirmation of override (record reason) or refuse until completed. Default require all subtasks checked for manual completion; no implicit check-all. Delegated review requires user confirming checklist/evidence; if tests unrun show limitation and require explicit override reason; no assumption that PR merged. A delegated task may be converted to manual only owner, no active run or pending approval, record reason.

Status moving into waiting because of approval should remember earlier state or conservatively recover to in_progress only after a valid agent progress report; delivered rejection does not automatically resume. Multiple approval requests can exist, but one actionable terminal dialog per target; no progress that falsely clears other unresolved approvals.

## 4.3 Runtime and run states
Herdr observed runtime state: working, idle, done (turn seen/idle semantics), blocked, unknown; offline and stale are local connectivity overlays. Observe never means success. External pane identity may be reused; scope by runtime connection + session + workspace + pane + occupant generation/fingerprint. Unknown occupant = monitor-only for actions requiring identity.

Run business states: assigned (dispatch queued/sent maybe), running, blocked, reported, failed, cancelled, lost. At most one active run (assigned/running/blocked) per task in MVP; one active dispatch per bound agent target to avoid interleaving. Agents not forced to close; if canceled locally ignore late mutation but retain allowed diagnostic or mark late report separately in audit. A reported run is immutable; revisions normally create new run. Run report kinds progress/completion/failure/block; progress monotonic seq per run, duplicate same idempotency_key returns previous result, conflicting digest rejected. Completion transition from running/block only; require explicit outcome, summary, verification state, evidence links or explicit “no evidence”. Out-of-order events never overwrite newer state.

Delivery job states: queued → claimed → succeeded | failed | unknown | cancelled. Failed only when transport proves no execution or explicit failure; unknown when timeout/crash after send may have occurred. No requeue beyond definitive safe failure with policy. In MVP a new explicit dispatch retry requires reconciliation, closing the old run as failed/lost, and creates a new run/job ID/key with duplicate-risk warning. For an approval delivery, never re-use a decided request; a fresh provider request and fresh owner decision are required, or use the original terminal. Succeeded means accepted by transport, not business completion. Approval response delivery may require provider confirmation; track resolved independently.

## 4.4 Approval state machine
```mermaid
stateDiagram-v2
 [*] --> pending
 pending --> decided: owner confirms exact valid option
 pending --> stale: prompt/target changed
 pending --> expired: TTL elapsed
 pending --> cancelled: task canceled or requester withdraws
 decided --> [*]
 stale --> [*]
 expired --> [*]
 cancelled --> [*]
```
Approval state is user-decision state. Store separate `jobs` delivery state and resolution observation (unobserved / observed / unknown). A decision is immutable and cannot be reused. Invalid pending request must not be decided. If decision accepted then prompt changes before send, do not send; mark job failed/stale and show earlier decision history without misleading “approved & executed”. Expiry check at both confirm and send. User rejecting is a decision, not network failure. Option must match immutable list/ID, no generic yes. Request details and target are bound to canonical digest, version and expiry; external permission prompt might be only partially observable, then no actionable request.

## 4.5 Persistence transactions and invariants
- foreign_keys ON per connection; WAL; durable event seq, index on (workspace_id,status,plan_date), report run id/seq, approvals state/expiry; writes serialized or short transaction.
- Every successful mutation changes aggregate version exactly once and creates durable event(s). Entity + event + job + idempotency response same transaction. No event containing secret, raw prompt or complete terminal screen by default. Event payload minimal IDs/changed fields; fetch details via scoped query.
- Event clients use initial snapshot with last seq in same read transaction, then replay seq > cursor. Duplicate ignored; gap → resync. Event retention only if clients can get fresh snapshot.
- Idempotency key scoped by actor + method; normalized parameter digest (same key with different body → conflict). Store safe result, not secret grant token; one-time secret delivery separate. Expiry configured (at least 7 days for user writes; keep dispatch/decision dedupe longer via jobs/decision uniqueness).
- optimistic expected_version on mutations; create checks unique key. Concurrent same task operations → one succeeds, other conflict/reload.
- Soft archive workspace; hard-delete only export+explicit owner confirmation; restrict cascades on audit/approval history. Orphan file cleanup only managed content (never repo files).
- Persist dates and timezone; check local DST using IANA zone (owner can select). Report counts based on events within local date interval converted to UTC; manual history preserved when reopened.
- Schema migrations in ordered SQLx migrations; schema.sql includes bootstrap reference, not live migrations. Forward upgrades verified on copy; restore compatible backup on migration failure. No auto-drop.

## 4.6 Retention and export
Defaults proposed: reports/task history persist until owner deletes; activity event payload minimal, retain 90 days then prune safe replay (audit decisions retained per owner policy); temporary terminal samples not persisted by default; cached runtime snapshot TTL and bounded size; logs rotate 7 days local. Attachments managed only with consent and size/type/path checks; use SHA-256 content digest, safe relative path, no symlink following. Private backups local 7 rolling daily + manual, configurable. Export JSON/Markdown excluding tokens, secret references if unnecessary, hidden terminal output by default; show selection and redaction preview. Restore dry run integrity_check, stop writer, preserve previous database and compatible backup, start new event generation. Do not copy live SQLite file without SQLite backup API or coordinated shutdown.
