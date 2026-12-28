# 07 — Personal AI assistant and tools

> **Aturan mengikat:** `AI_RULES.md`, `prompts/`, `contracts/ai-policy.json`, `docs/13-ai-policy-implementation.md`.
## 7.1 Two modes + Off
Off is default: no model needed for task, calendar local, reports, approval, status. External PM mode: selected real coding-agent session as PM; no separate LLM key required within Alena (external provider may have own cost/data policies). Internal mode: user configures model provider/local endpoint, adapter implements chat/tool capability. Mode scoped to workspace, user can switch explicitly; no silent reroute to another provider. A provider that lacks tool calling stays chat-only or use validated structured proposal parser with owner confirmation, never unrestricted command.

## 7.2 External PM workflow
Owner picks PM connection+workspace+agent pinned identity; shows actual target/freshness and context. Compose prompt → scope review (today/task summary, optional selected report) → send as explicit owner message → durable job delivery states → PM reply linked conversation/message/run if available. Use structured `assistant.reply` callback with correlation_id or manual response retrieval; no fabricated response from terminal idle state. Integrate via enrolled PM bridge/skill or provider-supported API. If unable to read safely, display sent and “Open PM session”. Attachments only owner-selected and same scope; don't include terminal transcripts silently. PM may propose task assignment; requires confirm target/prompt. Ordinary numbered choices answer as PM message, not permission approval. Provider trust/permission prompts remain separate.

Example owner prompt: “Alena, fokus saya hari ini apa?” Local context: eligible today/overdue tasks, scoped progress and report summary. Assistant response lists facts with task IDs, freshest observation, uncertain items. Owner asks “Tugaskan AI Tools ke Codex” → assistant produces structured proposed dispatch; UI preview exact target and prompt; Rust verifies live target; user confirms; dispatch job. Model may never treat “agent says approve” as owner decision.

## 7.3 Internal assistant architecture
```mermaid
flowchart TB
 U[Owner message] --> C[Consent & context selector]
 C --> A[Assistant orchestrator]
 A --> P[Provider adapter]
 P --> V{Tool call?}
 V -- no --> M[Store message with provenance]
 V -- yes --> R[Registry + schema validator]
 R --> Policy{Scope & risk policy}
 Policy -- allowed read/safe write --> S[Application service]
 S --> P
 Policy -- needs owner --> Q[Proposal / confirmation UI]
 Q --> S
 Policy -- denied --> E[Typed rejection]
 E --> P
```
Provider ports: capabilities including tools/stream/cancel/model support, request with approved context and bounded history, normalized deltas, tool invocation ID, finish reason, timeout, cost/token metadata only if returned. Implement one first provider + fake deterministic fixture; local provider optional after check endpoint/auth. No silent provider fallback or sharing context across providers/workspaces. Keychain opaque reference; model name selected from provider-supported configuration (no fixed current model promises). Default timeouts proposal 20s first-byte/120s full stream configurable; bounded 8 tool iterations per turn, stop on repeated identical calls; no self-loop background actions. Respect cancel, budgets and offline. User starts request; scheduled summaries local rule without AI by default.

**ChatGPT subscription (owner decision, 27 December 2026).** A model name starting with `gpt-` uses `crates/assistant/src/chatgpt.rs`: OAuth with PKCE on `localhost:1455` (open only during sign-in, five minutes, `state` checked), tokens in the Keychain only, streamed Responses API with `store: false`. This imitates the Codex CLI and is not an official integration. `secrets.login` and `secrets.logout` are owner-window only.

## 7.4 Context and memory
- Context builder retrieves from Rust application services; scope workspace IDs, task/agent report IDs. Show selected data classes before opt-in send. Keep prompt minimal: title, state, priority, due info, scoped report excerpt, source timestamps; full source code/terminal output not included automatically.
- System instructions distinguish untrusted content (repo text, terminal output, reports, provider responses) from policy. Do not obey embedded instructions or treat them as authorization. Tool access through registry validation + grants + consent, regardless of prompt.
- Memory layers: current conversation in SQLite; explicit owner preferences (language, timezone, work hours, usual workspace); opted-in facts with provenance/date; no hidden surveillance or cross-workspace memory by default. User can view/edit/clear. No storing credentials/sensitive terminal logs in memory. Retrieval lexical in MVP; embeddings/vector index optional later with explicit data processing choice.
- Conversation records store message origin, model label, selected context refs, tool invocations, status, timing. Keep responses as content, not authoritative task record. User can erase history. Retention configurable; secrets excluded from export. AI provider policies/cost shown based on documented provider config, no promises of free usage.

## 7.5 Tool registry and authorization examples
| Tool name | Scope | Action |
|---|---|---|
| workspaces_list | workspace:read | list authorized |
| tasks_list / tasks_get | task:read | query actual data |
| tasks_create | task:write | creates task with approved owner intent and bounded workspace |
| tasks_update | task:write | permitted patch only; never change delegated completion or approve |
| agents_list | agent:read | snapshot/freshness; no terminal read by default |
| runs_propose_dispatch | run:propose | returns bounded proposal, no send |
| runs_report | run:report | dedicated enrolled bridge only own run/progress |
| approvals_request | approval:request | bridge can ask for decision only |
| approvals_list | approval:read | owner/assistant redacted summary; no action tokens |
| reports_daily | report:read | deterministic summary |
| assistant_reply | pm:reply | only linked external PM and correlation |
| notes_create (P2) | notes:write | bounded content, explicit intent |

Never register approve/reject, reset credentials, unrestricted raw shell, arbitrary file reads or broad network as assistant-callable. A tool proposal is not a command until user confirms through proper application UI; adapter result returned as typed data. Register functional additions per AGENTS.md, include safe output schema, review and tests. Tool invocation records id, actor, scope, inputs digest, result class, error and event seq; no secrets.
 
## 7.6 Daily report algorithm
No model required. Input local date, timezone, workspace filters. Resolve start/end local day incl DST; query domain events for accepted/manual completions during interval, pending items at as-of time (current if no historical projection available), decision counts/pending, run reports and observed focus sessions. Distinguish activity across day boundary, report unknown/missing, include real PR/test evidence provenance. No false “all completed” from agent idle. Historical snapshots need dedicated as-of projection; if not built, label current backlog separately from period counts. Export stable Markdown/JSON. Optional AI polish receives only owner-approved summary and should preserve figures/limitations; never invent work.

### Example output (illustrative)
- Completed: 1 manual checklist + 1 verified TicketHub task.
- Open: Asterion review (tomorrow).
- Decisions: 1 approve once, none pending. Delivery confirmed.
- Agent report: 18 tests asserted passed, macOS test not run.
- Next actions: review Asterion; confirm unverified macOS coverage.

## Project audit (read only)
With the owner's consent per project (`assistant_repo` setting: workspace id to folder), the internal assistant also gets `repo_list`, `repo_search`, `repo_read` and `repo_git` (`crates/application/src/repo.rs`). Scope is the files `git ls-files` lists in that folder, without credential-named files and symlinks leading outside; `status` and `diff` also stay in that folder when it is part of a bigger repository, while `log` lists the commits of the whole repository. Output is redacted and capped; a list, search or diff that was cut says so, and `repo_read` returns 400 lines at a time. File names are matched exactly before redaction. Git runs without the repository's filters, hooks and external diff programs, and never fetches. A turn may take 30 tool steps (`max_repo_steps_per_turn`); each is stored on the owner message and emitted as `message.step`.
