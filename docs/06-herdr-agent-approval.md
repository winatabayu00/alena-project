# 06 — Herdr, agent bridges, reporting and approval

> **Aturan mengikat:** `AI_RULES.md` §6–7, `AGENTS.md` §5, `prompts/worker-agent-rules.md`, `docs/13-ai-policy-implementation.md`.
## 6.1 Integration design
Herdr is an optional runtime adapter. User can connect a specific local session/socket, confirm workspace mapping, and attach to existing sessions. No automatic creation, kill, or hijack of user sessions. Support adapters via capabilities: discover, snapshot, events, focus, prompt, read_visible, send_supported_choice, structured_bridge, per-agent parser. Version probe each connection and route only supported actions. Unknown protocol/version → read-only / unsupported. First adapter Herdr; fake adapter only for tests/demo, then optional tmux/standalone providers.

Observed references in Herdr docs:
- Local newline-delimited JSON protocol; request contains id/method/params (not internal JSON-RPC).
- Methods `session.snapshot`, `events.subscribe`, `workspace.list`, `agent.list`, `agent.prompt`, `agent.wait`, `agent.focus`, `pane.read`, `pane.send_keys`, etc. Verify parameters/actual version before use.
- `herdr api snapshot`, `herdr workspace list`, `herdr agent list`, `herdr pane read ... --source visible`, `herdr agent prompt <target> <text>`, `herdr agent focus <target>` are documented CLI surfaces.
- Default socket commonly ~/.config/herdr/herdr.sock, named sessions ~/.config/herdr/sessions/<name>/herdr.sock per docs, or env HERDR_SOCKET_PATH / HERDR_SESSION and explicit session. No blind trust of any filesystem entry; version/ownership/connection validation. Not all installs share same release surface.
- A blocked agent can reject normal `agent.prompt`; do not try alternative raw injection to bypass. `agent.wait` observes runtime turn, not task success.

Example probe (read-only):
```json
{"id":"probe-1","method":"ping","params":{}}
{"id":"snap-1","method":"session.snapshot","params":{}}
```
Documented response e.g. {"id":"probe-1","result":{"type":"pong"}}. Use separate long-lived subscription and command/snapshot connection. User may explicitly configure CLI path if installed via Homebrew/shell; GUI minimal PATH resolution via known explicit path, not shell eval.

## 6.2 Snapshot and event reconciliation
```mermaid
sequenceDiagram
 participant Adapter
 participant H as Herdr
 participant Cache as Runtime cache
 Adapter->>H: Connect, ping, probe version
 Adapter->>H: Subscribe to supported lifecycle/status events
 H-->>Adapter: subscription_started
 Adapter->>H: Snapshot (separate connection)
 H-->>Adapter: Current authoritative snapshot
 Adapter->>Cache: Replace observed cache + generation
 H-->>Adapter: pane.agent_status_changed / lifecycle
 Adapter->>Adapter: Invalidate; coalesce refresh
 Adapter->>H: Read authoritative state
 H-->>Adapter: Updated snapshot
 Adapter->>Cache: Update freshness and publish local event
 Note over Adapter,H: On events_lost / EOF / invalidation during reads: resubscribe, resnapshot; do not replay old changes blindly
```
Herdr event history is not durable; events and snapshot lack a shared sequence boundary (documented). Subscribe first where possible using valid target entries; read snapshot; use events as invalidation hints (serialize refresh, refresh again if dirty while reading). If subscription requires pane IDs, initial discovery lists target IDs; resubscribe when topology changes, then reconcile. On events_lost mark cache stale, reconnect with jitter backoff, resubscribe+snapshot. Poll read-only fallback only while adapter enabled (start 5s active, 30s idle, adaptive); no every-widget independent polling. Herdr missing/offline/incompatible means truthful disabled integration, task data stays. No automatic deletion of tasks when pane closes.

## 6.3 Target identity & dispatch
Target = runtime_connection_id + runtime session name/socket identity + external workspace id + pane/agent identity + occupant fingerprint/generation. Store actual observed agent metadata (when available native session ID, process identity/start generation, cwd/path, agent kind), not display name only. If occupant identity cannot be validated, don't send privileged decisions; user may explicitly focus terminal and act manually. Do not infer current session based on most recently active pane for dispatch without user selection and revalidation.

1. Owner selects workspace/task and compatible idle/ready target, exact instructions/attachments preview. Validate path and scopes; target can accept existing agent by explicit link.
2. Rust transaction creates run assigned, task waiting(dispatch), dispatch job queued; verify no active run for task and no concurrent local dispatch to same target.
3. Worker claims job via CAS; resolves target authoritatively again; stale/blocked/not ready → definitive no-send and visible failure. Do not prompt a working agent automatically; allow explicit owner override only separate documented capability in future.
4. Send prompt via official method using argument arrays/structured fields, never shell interpolation. Transport ack = sent, no completion assumption.
5. Agent bridge start acknowledgment or correlated explicit structured progress → run running and task in_progress. Without bridge, display runtime working separately and keep assignment sent/no report; owner can manually inspect/review (do not invent reports).
6. If socket disconnects after send, job unknown, inspect run/provider state, owner explicit retry only after reconciliation, closure of old run and creation of new run/job with duplicate warning. Persist outcome. Do not silently reroute to another pane or PM.
7. Cancel local run stops local jobs only. Termination/interrupt external work is separate explicit owner action; never close workspace or agent process by default.

## 6.4 Agent bridge and structured reports
Adapters:
- Managed launch (P1 proof first): user authorizes provider start; runner supplies one-time enrollment capability (not in prompt/logs or shell argv), bound to run + target; scoped process environment/config or protected token file as supported. TTL, revoke on run end; owner can revoke.
- Attached existing sessions: read-only monitoring by default. Owner explicitly enrolls compatible bridge/skill in that session; no assumption environment can be injected; use verified provider hook/CLI setup/manual enrollment with dedicated scoped credential. Never auto-edit provider configuration, install hooks or send secrets.
- Hook integration optional, version-specific and explicitly installed. Hook events are hints/structured evidence; untrusted terminal text not auth. Back up config and idempotent install/uninstall after owner consent. If provider lacks a structured callback/bridge, show monitoring + open pane, not fictional full approval support.
- Native runtime permission mechanism remains authoritative; Alena does not bypass sandbox/policy. For compatibility, produce matrix tested provider × version × capability (monitor / prompt / reports / structured decisions / terminal choices). Initial target one tested provider; Codex/Claude/OMP/OpenCode not guaranteed parity.

Report example (design, no raw output default):
```json
{
  "run_id":"00000000-0000-4000-8000-000000000010",
  "seq":2,
  "kind":"completion",
  "outcome":"success",
  "summary":"Tool registry implementation and migration added.",
  "evidence":{"changed_paths":["src/tools.rs"],"tests":[{"command":"cargo test","status":"passed","summary":"18 tests passed","provenance":"agent_asserted"}],"pr_url":"https://github.com/example/project/pull/128","commit_sha":null},
  "limitations":["Not tested on macOS"]
}
```
Require idempotency key, monotonic report seq and run-scope auth. Evidence is agent-asserted unless verified through approved local read/provider. A report may be progress, block, failure, completion; completion success -> awaiting_review, not completed. If report arrives late after cancellation or wrong run reject mutation; optionally write redacted late diagnostic. Provide JSON schema validation and size limits on lists/text. No reconstructing agent work from random screen scrape. Reports in widget and history, open explicit safe evidence links; prevent path traversal and secret risks.

## 6.5 Decision center sources
| Source | What it means | Direct action |
|---|---|---|
| Structured assistant question | ordinary choice between plans, not security permission | answer as scoped message, not generic approve |
| Structured agent request via bridge | exact action/options/target/correlation, provider waits for reply via trusted mechanism | user explicit decision if policy + current request verified |
| Herdr blocked signal | attention indicator only | Open origin; no automatic yes |
| Known terminal dialog parser (opt-in) | provider/version-specific exact prompt + options fingerprint detected | only if parser and target verification support a safe one-time choice; otherwise open pane |
| Unknown/multiselect/ambiguous/elevated/destructive dialog | cannot accurately resolve or dangerous | never send keystrokes; open original terminal |

Reference project DeskWidgets differentiates PM popups from read-only alerts for other agents; Alena should preserve the safe distinction and expand capabilities only after testing. Herdr does not offer a universal approve API; `pane.send_keys` / `agent.send_keys` are input helpers, not semantic permission APIs.

## 6.6 Request and owner decision lifecycle
```mermaid
sequenceDiagram
 participant Agent
 participant D as Rust service
 participant UI as Owner widget
 participant R as Runtime/bridge
 Agent->>D: request with bound run + options + evidence
 D->>D: Validate grant, dedup, create pending ID + expiry
 D-->>UI: approval.requested
 UI->>D: get request + freshest target info
 UI->>UI: Owner sees exact action, option and consequence, confirms
 UI->>D: approvals.decide(expected_version, fingerprint, confirmation)
 D->>R: Revalidate present request, target identity; no input yet
 R-->>D: Current state or stale
 D->>D: CAS decision + audit + job if still valid
 D->>R: Immediately revalidate then deliver supported one-time response
 R-->>D: Transport outcome (confirmed/failed/unknown)
 D-->>UI: Decision history and separate delivery state
 Agent->>D: Optional resolution report
```
Approval request fields: id, creator/grant, run_id, runtime_target, external_request_id, kind, exact question, tool/action, scope/cwd, risk classification, immutable options [{id,label,meaning}], can_direct_respond flag, source (structured bridge or parser), fingerprint SHA256 of canonicalized immutable fields + target/occupant + provider dialog identity, observed_at, expires_at, revision, status. TTL default proposal 5 minutes for parser, 15 minutes for structured request configurable and bounded; provider expiry if earlier. Canonical JSON sorted keys, stable Unicode normalization policy; never hash only visible title. Do not include response token in render DTO.

Owner decisions: one-time approve/select/reject as actual supported option; optional note not injected as command. Confirm exact action and consequence, display request age and source. R3 high risk (production deploy, delete data, credential, elevated permissions, account/security changes) default original terminal only; future scope-specific explicit policy required, no always-allow. “Approve once” only when actual same meaning exists. Rejection may map to provider reject/cancel if known; otherwise record decline and open origin. Dismiss UI is not a decision.

Revalidation twice: (1) before accepting decision, compare current external request vs stored fingerprint and target; (2) immediately before delivery claim send, compare again including expiry, connection generation, prompt identity. Serialize per target, no multiple local senders. Terminal screen read+input is not atomic; if other terminal clients can alter dialog and provider supplies no atomic/correlated choice, direct action stays disabled or restricted to provider-verified bridge. Never send sequence based on stale cursor, generic Enter or assumed option number. If bridge supports correlation and one-time consume, return decision by request id and require execution acknowledgement. Native approval UI is not a provider permission override.

State rules: pending → decided/expired/stale/cancelled. Persist owner decision and job in one DB transaction. Job CAS queued→claimed then one physical dispatch unless definitive no-send. If changed after decision mark job failed/no-send; if outcome uncertain show unknown and never auto-resend; request may have been handled in original terminal. Absence of dialog ≠ proof operation succeeded. Invalidate on pane replacement, session restart unless provider can prove same request generation, cancellation, expiry, user answered directly. Reconcile to observed resolved/stale, do not alter immutable decisions, do not send fallback to active pane.

## 6.7 Testing requirements
Simulated adapter fixtures: Herdr unavailable, incompatible, socket close before/after send, events_lost, out-of-order snapshots, named sessions with identical pane labels, pane reuse, blocked agent prompt refusal. Agent bridge tests: wrong token/run/workspace, expired grant, duplicate/conflicting seq, late report, oversized data. Approval tests from docs/11; real macOS + at least one compatible provider version mandatory before claiming actionable production support. If not verified, production only attention/open-pane and structured decisions against tested bridge; demo may show clearly labeled simulation.
