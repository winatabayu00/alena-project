# 09 — Security, privacy, reliability

> **Aturan mengikat:** `AI_RULES.md` §3, §7, §9, `docs/13-ai-policy-implementation.md` §13.1.
## 9.1 Threat model
Assets: task/notes/project paths, reports, prompts, runtime socket access, agent grants/owner decision tokens, API keys, Git credentials, backup files. Boundaries: native owner UI, local CLI/MCP, agent process, Rust daemon, Herdr process/socket, filesystem, optional external provider. Untrusted: all agent/model content, terminal text, external messages, project/PR contents, arbitrary third-party process. Same-user compromise is a residual risk. Unix UID checks alone cannot distinguish trusted UI from another app under same user; don't claim complete isolation.

Risks: accidental approval wrong pane, prompt injection, replay/duplicate dispatch, shell injection, stale UI, unauthorized DB read, exfiltration to models, background service race, malicious symlinks, oversized report, secret leakage, cross-workspace context, stuck daemon, failed migration/restore.

## 9.2 Local IPC credentials & authority
- User-only private runtime directory strict 0700 and socket 0600; verify owner/path/type/no symlink, peer UID via macOS getpeereid or equivalent. Single daemon lock, safe stale socket cleanup only if proven owned and no liveness. Use secure short path for Unix socket length limitations.
- Logical actor grants independent of user ID: owner_ui capability, owner_cli restricted, agent_bridge run-scoped, assistant audience, read-only monitor. Server authenticates real credentials, not declared actor/client_kind. Never give UI token to CLI, child agent env, log or model context. Use random 256-bit tokens or platform-authenticated channel, revocable TTL, store hashes for grants, sensitive refs in Keychain or OS-protected store. Never pass secret via argv.
- For sensitive owner UI actions, prefer authenticated native XPC channel/helper or validated signed application identity with peer audit token where supported; investigate in Phase 0. Explicit user gesture plus short-lived action-bound confirmation (request fingerprint + target+version+option+expiry) generated in trusted UI path; stronger local user-presence verification for high-risk operations where policy supports it. Daemon fails closed when owner identity cannot be established. Prototype can use private UI credential for local demo, but same-UID attack remains; production direct approval disabled until credible owner-only auth mechanism is implemented and tested. CLI cannot mint owner approval token. Native user confirmation is not a claim other malicious same-UID binaries are impossible.
- Scope bridge tokens to exact run/workspace and action set (report progress/completion, request/consume matching decision). Enroll owner-mediated, expire/revoke, hash compare constant time where applicable, ignore forged run IDs. Existing agent without enrollment remains monitor-only.
- Phone access (ADR A20) is the one network listener: opt-in, Tailscale addresses only, per-device signed requests, fixed method list.
- No unauthenticated public server, loopback HTTP not required. MCP stdio inherits scoped grant. Avoid root/sudo, no launch daemon as root. Daemon rejects unknown methods and denied actions, auditable without secrets.

## 9.3 Approval and dispatch safeguards
- One-time explicit decision; target/session/occupant immutable binding, fingerprint, candidate options and expiry. Check before decision and immediately before delivery; serialize local senders. Terminal UI has race with another client; no direct input without verified atomic/correlated provider support or tightly tested safe adapter policy. Prefer structured bridge. Fail closed for ambiguous, changed target, dangerous action, timeout, multi-select, no user consent, unsupported provider. Open original pane.
- Transaction and durable job claim unique key; do not retry after ambiguous send. Separate decision/delivery/resolution. Owner explicit retry after reconciliation with duplicate warning.
- Only exact user command/prompt or verified provider API, no arbitrary shell via RPC/tool. Process launch uses exec with structured args; no concatenated sh -c/eval; allowlisted binary path and optional cwd resolved under approved workspace. Text content never converted into shell command. Git access optional read-only, external changes disabled by default.
- Never grant 'allow always', folder trust, escalation, production migration/merge/deploy/data deletion automatically. High-risk requests require native agent terminal or independent reviewed future policy, no synthetic bypass.

## 9.4 Data privacy
- Local storage by default (application support). No telemetry, no network unless owner selects external integration/model or update channel.
- SecretRef only in SQL/config; provider API token in Keychain, least scope, secure adapter, no export. Unlock/denied handled gracefully. Do not scrape other apps' credentials. Provider sends only consented content; preview exact scope and optional full-context attachments. Explicit external provider authorization separately; no remote retrieval on unrelated request.
- Logs structured and redacted by design. Do not persist full pane transcripts/screenshots by default. If user explicitly captures screenshot/file, attach managed copy only; validate size/mime/path, permission, hash, safe renderer.
- Files managed under approved attachment root; resolve canonical path, deny traversal/absolute path/symlink, avoid TOCTOU with no-follow and fd, enforce per-file and per-workspace cap. User links to source repo require explicit open; never overwrite/delete source code.
- URL validation allow https/http where needed, block file/custom schemes from agent content unless owner-intended safe platform route. Open links with explicit user interaction; no automatic request. Render markdown safe, literal terminal text. Treat OCR/log/AI as data, not instructions.
- Data retention policies in docs/04. User can view/export/delete managed local data. Backups/diagnostics private; default no secrets, redact tokens. macOS disk encryption dependent on user settings; SQLite not encrypted at rest by default. Document limitation; SQLCipher optional after assessment.

## 9.5 Reliability matrix
| Failure | Required behavior |
|---|---|
| Daemon not running | UI disconnected banner, read-only cached view, reconnect/request start; no phantom writes |
| UI process exits | daemon keeps running if user enabled service; UI restarts snapshot/replay; external agents unchanged |
| DB locked/full/migration failed | bounded timeout, rollback cleanly, no success ack; maintenance/backup/restore; no destructive migration |
| Socket truncated/invalid frame | size/UTF8 validation, clean per-connection failure, no daemon crash |
| Duplicate command / retry | same actor/method/key/body returns safe cached result; mismatched digest conflict |
| Event gap / retention / crash post-commit | snapshot/replay persistent seq; UI not permanently stale |
| Runtime offline/events_lost | mark stale, reconnect jitter, authoritative reconciliation; task statuses unchanged |
| Pane replaced / target changed | invalidate pending request, no send, explicit rebind |
| Crash after sending external request | claimed job → unknown; reconcile; never blindly replay |
| Assistant unavailable/budget denied | local UI still functions; show last state, cancel and retry explicitly |
| Report incomplete or invalid evidence | validation/label limitation; never mark delegated completed |
| Notification blocked by OS | still show attention in widget/menu bar; no prompt spam |
| Display removed / spaces changed | clamp fallback, restore, no invisible widget |
| Logout/sleep/reboot | pause observers, resume snapshot; timers derive elapsed; expired decisions not usable |

Retry local transient reads exponential 1s→30s with jitter; bounded attempts; cancel on shutdown. Writes with proven transaction idempotency can retry same key after connection recovery; external delivery unknown requires user action. Queue caps and per-target serialization; backpressure instead of unbounded memory. Expiry evaluator at launch and during decisions; scheduled cleanup observability. Notification dedup per stable event/request, prioritize owner attention and quiet settings. Log correlation IDs and elapsed metrics, not raw user data.

## 9.6 Security gates
- Unit policy tests cross-scope owner/assistant/agent, forged identity, token replay/revocation, disallowed tools, stale confirmation, changed payload, failed bridge; ensure CLI cannot decide.
- Fuzz NDJSON framing/parser, unknown enums, oversized/truncated input; schema validation and queue caps; injection through path/title/prompt markdown.
- Race tests concurrent decisions/jobs and duplicate delivery, approval expiry between confirm/send, pane reuse/connection generation change, user answers in real terminal, crash before/after claim.
- Privacy tests diagnostics/export redact tokens/raw terminal samples, default no outbound network, no global config changes, local model scope.
- macOS credential/UI identity proof and native action test mandatory before direct approvals default enabled. Unit-only tests on Linux not proof.
- No acceptance if dangerous privileges exposed, agent auto-approves, unknown job replays, task silently completed, or missing auth simply allows request.
