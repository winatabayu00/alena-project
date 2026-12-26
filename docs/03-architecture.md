# 03 — System architecture
## 3.1 Architecture decision
Use hybrid Rust + Swift. Native SwiftUI + AppKit draws interface and owns macOS lifecycle. Rust daemon is long-lived application backend; owns SQLite, policy, tasks, run state, event log, approvals, assistant orchestration. Both deployed as a single product; not two independent user databases. No requirement to run a backend server manually. The system does not require Python, frontend WebView, root daemon, or mandatory cloud.

## 3.2 Context
```mermaid
flowchart TB
  Owner[Local owner] --> Mac[Alena macOS app / widgets]
  Owner --> CLI[alena CLI]
  Agent[Claude / Codex / OMP / compatible agent] --> MCP[Scoped MCP stdio / agent CLI]
  Mac -->|owner UI protocol| D[alenad]
  CLI -->|scoped local RPC| D
  MCP -->|run-scoped local RPC| D
  D --> DB[(SQLite + attachments)]
  D <-->|local socket / CLI fallback| H[Herdr runtime]
  H <--> Agent
  D -. opt-in .-> LLM[External or local model provider]
  D -. opt-in .-> Git[Git / authorized PR provider]
  Mac --> OS[AppKit / notifications / Keychain bridge / login]
```

## 3.3 Containers and ownership
| Component | Responsibilities | Out of bounds |
|---|---|---|
| Alena.app (Swift) | Main app, menu bar, native windows, widget layout/display, platform permissions, UX confirmation | No direct SQL writes, no agent raw input authorization bypass |
| alenad (Rust) | Application services, SQLite writer, typed RPC, domain events, hooks/dispatch registry, secret policy, assistant, reports, health | No rendering; no global terminal injection |
| alena (Rust CLI) | Typed commands, JSON output, explicit contexts, authenticated scoped clients | No root or owner-decision bypass |
| alena mcp serve | MCP stdio bridge, per-client capabilities; delegates every call to Rust application services | No arbitrary tools or shell, no global agent config writes |
| alena-agent bridge | Credential scoped to run, sends status/report/requests, reads decisions for its bound request; may be implemented via CLI subcommands | Does not sign owner decisions |
| Herdr adapter | Discover/version, snapshots, event subscriptions, target resolution, guarded prompt and supported decision delivery | Not authoritative task owner |
| macOS platform integration | Lifecycle/login helpers, native user confirmation, Keychain access adapter, notification routing | No credentials in UI logs |
| SQLite / attachments | durable business state and minimal metadata/evidence | No full terminal log by default |
| Optional provider adapters | LLM, Git/PR, calendar (Swift adapter boundary), future runtimes | opt-in, bounded capabilities |

## 3.4 Layering and repository
```text
alena/
  Cargo.toml / Cargo.lock
  apps/
    daemon/             # alenad composition root, RPC listener
    cli/                # alena + mcp serve + agent bridge commands
    macos/
      Alena.xcodeproj
      Sources/
        App/ | IPC/ | State/ | Screens/ | Widgets/ | Platform/
      Tests/
      Resources/
  crates/
    domain/             # entities, value types, lifecycle, policy enums
    application/        # use cases + ports, transaction interfaces, actor
    storage/            # SQLx repo, migrations, outbox, backup
    protocol/           # versioned request/response DTO + schemas
    ipc/                # server/client framing and capability middleware
    runtime-herdr/      # adapter implementation and fixtures
    agent-bridge/       # structured run report / approval provider contract
    assistant/          # tools/registry, bounded orchestration, provider ports
    platform/           # cross-platform ports or macOS-specific Rust adapters
  migrations/
  contracts/
  tests/fixtures/
  scripts/
  docs/
  .github/workflows/
```
Start with first five crates and two binaries; split engine modules into crates only when code/dependency/test isolation justifies it. Prefer a single application service layer with domain modules task/workspace/run/approval/report; avoid prematurely creating dozens of crates. Dependency direction: domain → none; application → domain; storage/runtime/assistant → ports/protocol where needed; composition root wires everything. Swift depends on versioned DTO/RPC only. No cyclic crates.

### Core traits sketch (design, not code completion)
```rust
trait RuntimeAdapter {
    // async in implementation: capabilities, discover, snapshot, watch
    // dispatch pinned target, read visible dialog, resolve supported response
}
trait Repository {
    // Transactional aggregate write + event + optional job + idempotency record.
}
trait AssistantProvider {
    // capabilities, stream/cancel conversation, normalized tool call/result
}
trait SecretStore {
    // store/resolve/remove opaque references; no export by default
}
```
Use typed structs/serde, async traits or native async traits where object-safety requires boxed futures, concrete errors with thiserror, Tokio cancellation. Use structured logs (tracing) and controlled redaction. User-readable errors carry stable codes and recoverability.

## 3.5 Command and event paths
```mermaid
sequenceDiagram
  participant UI as Native widget
  participant RPC as alenad IPC
  participant S as Application service
  participant DB as SQLite
  participant W as UI event stream
  UI->>RPC: tasks.complete (idempotency_key, expected_version)
  RPC->>S: Authenticated Actor + validated command
  S->>DB: BEGIN / verify / update / event / result key
  DB-->>S: COMMIT
  S-->>RPC: result + new version + event_seq
  RPC-->>UI: acknowledgement
  DB-->>W: committed event delivery
  W-->>UI: task.changed (seq)
  Note over UI,W: event may arrive before ack; use version/seq to merge
```
Mutations:
1. Authenticate and validate schema/scope/size.
2. Begin SQLite write transaction; verify aggregate revision and idempotency key (actor + operation + normalized body digest).
3. Update entity, event log, idempotency record and optional job row atomically.
4. Acknowledge only after commit. Event broadcaster wakes after commit and tails persistent log; if publish fails, consumers replay.
5. For external side effects, durable job worker claims separate record (CAS). It records definitive result or unknown; never keeps DB transaction open over IPC/model call.

## 3.6 Data authority and integration
| Information | Source of truth |
|---|---|
| User task, workspace, completion, request decision | alenad SQLite, mutation service |
| Agent runtime / pane state | Herdr snapshot (cache has observed_at, connection generation) |
| Agent report | authenticated bridge run report, immutable version/digest; unverified assertions explicitly labeled |
| Prompt send state | local durable job record + runtime transport response |
| Review and owner decisions | owner-confirmed event and versioned DB record |
| Layout/prefs | Rust persistence; native display placement recalculated on Swift |
| Model reply | conversation message; not truth for domain facts or authorization |
| PR status | authorized Git provider if available, otherwise user-supplied link unverified |

## 3.7 IPC + deployment
One instance per local owner. Use secure runtime directory, lock file and socket path validation; don't make socket accessible to other users. User-owned launch service, no root. Use app bundle default build; daemon/helper binary and CLI built via Cargo then staged in Xcode packaging. Development starts daemon via script; production registration via SMAppService or an explicit manually managed per-user launch agent, after native spike. The app handles “daemon unavailable” with connect/retry, no competing daemon. CLI install optional via explicit action; do not modify shell profiles silently. Unix socket path may be limited by platform; choose verified short per-user runtime dir. See docs/09 for auth and threat model. JSON-RPC-inspired v1 contract, newline-delimited bounded messages, separate subscriptions. Do not conflate Herdr raw wire with internal RPC.

## 3.8 Event fan-out and performance
- DB event journal with monotonic sequence, durable replay, transaction entity version.
- One multiplexed client subscription per UI process; Swift @MainActor stores fan out to widgets, not per-window polling.
- Runtime adapters on demand; subscribe to supported events, debounce reconciliation reads, backoff. On disconnect stale status immediately, no task auto-complete.
- Bounded Tokio channels, cancellation tokens, timeout and concurrency budget per target/provider.
- Periodic backup/retention, but no frequent unconditional reads. Focus timer views derive time from timestamps; refresh display only when visible.
- Use read transactions/WAL; queue writes, cap DB busy_timeout, indexes; no synchronous DB on renderer.
- Local core can run portable tests on Linux. Native Swift tests, package and window behavior require macOS with Xcode. Cross-platform later reuse domain/protocol and replace native shell; not promised today.

## 3.9 Recovery
At startup migrate with lock + backup, verify DB health, establish new process generation, rehydrate jobs/tasks. Pending non-claimed jobs may be processed once if valid; previously sending job becomes unknown unless adapter supports definitive idempotent reconciliation. Reconcile runtime snapshots; cached mappings held stale until validated. UI handshake gets snapshot/cursor then replays newer events; on retention gap new snapshot. Do not recreate/kill attached agents on UI exit. “Quit all” cancels local observers gracefully, leaves external Herdr sessions running and flags pending work as unresolved.

## 3.10 Contract and observability
Correlation: command_id/request_id → task_id → run_id → runtime_target → report_id / approval_id → job_id → event_seq. Maintain actor and redacted provenance; request revisions and version-gated optimistic concurrency. Metrics locally: daemon uptime, socket health, number of jobs by delivery state, runtime freshness, event lag, UI latency, CPU/RSS. Diagnostic export explicit, redact sensitive paths/snippets/prompt/credentials. No telemetry by default.
