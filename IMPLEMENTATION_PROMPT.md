# Prompt — Coding Agent (bootstrap Alena)
You are implementing Alena from the attached master blueprint. Read README.md, AGENTS.md and AI_RULES.md, docs/01 through 13, contracts/ and prompts/. Inspect the real repository and available macOS build environment. Treat all proposed schemas as initial contracts, not implemented features.

## Execution order
1. Initialize a minimal Cargo workspace (domain, application, adapters/storage, IPC, daemon and CLI) and Xcode macOS app that calls daemon over user-owned Unix socket. Establish local dev commands and CI. Validate native desktop window proof of concept on macOS before going deep.
2. Implement migrations, task/workspace slices, event persistence, idempotent write API and manual checklist; then connect real native UI.
3. Build widget manager, menu bar and layout persistence. Test offline, restarts, Spaces, multi-display and keyboard interactions.
4. Implement Herdr capability discovery, read-only snapshot/events, explicit mapping, dispatch, structured reporting, native attention alerts; only then implement scoped user-approved actions on supported adapters.
5. Implement external PM bridge, review and daily reports, and AI tool registry; add internal providers later. Follow milestone gates in docs/10-implementation.md.
6. Package, test and document supported OS and agent versions. Do not ship demo-only or security-incomplete paths as production features.

## Constraints
- Keep Swift free from business logic, SQLite writes and secrets policy; Rust owns mutation.
- No implicit agents or external calls. No transmission of terminal output without scoped consent.
- Review approval state machine before coding. Unknown delivery is not retryable by default. No global terminal keystroke injection or auto-approval.
- Use real adapters, fake adapters only for deterministic test or visibly marked demo. If an API/version lacks support, explicitly degrade.
- Every functional change satisfies Tool Registry rule in AGENTS.md.
- Use design of Alena, not pixel copy of the reference. Maintain MIT notices for any reused code.
- Do not modify user-level configs or install background components without explicit consent.

## Required evidence
Provide changes by milestone: files and decisions, commands and actual results, screenshots on Mac where available, migrations tested, feature-to-contract traceability, known gaps. If working on a non-macOS host, implement portable Rust tests and report native work as unverified. Stop at gates requiring genuine Mac, agent fixture, credential or user consent; state what is needed.

Begin at Phase 0 in docs/10-implementation.md. Build the foundation and one complete vertical slice before proceeding. No broad scaffolding with pretend-complete endpoints.

## AI governance work order
Applies together with the phases above; phase mapping is in docs/13-ai-policy-implementation.md §13.7.

Implement the AI governance specification for Alena. Read README.md, AI_RULES.md, AGENTS.md, docs/00-panduan-regulasi-ai-id.md, docs/13-ai-policy-implementation.md, the contracts and three prompts. Read the real project repository and master implementation blueprint before modifying code. Merge the AGENTS.md overlay with existing rules. Treat prior temporary naming in the master blueprint as Alena; do not bulk rename existing repositories, deployed services or data without an explicit migration plan and owner authorization.

### Work in order
1. Inventory current domain, IPC, UI, tool registry, role grants, provider/Herdr integration and tests. Report real gaps. Do not invent existing capabilities.
2. Implement/version Rust actor authentication, scope, deny-by-default authorization, typed tool schema and policy compatibility validation. Ensure roles cannot forge actor/confirmation fields. Fail closed on invalid policy. Add unit tests.
3. Enforce safe local task tools and preview-only delegation through one service (not direct DB). Add authorization, intent, expected version, idempotency and audit tests.
4. Implement run-scoped worker reporting/enrollment and approval request-only path. Verify sequence, target binding, expiry and capability; keep privileged methods hidden from AI. Worker success transitions to awaiting_review only when the relevant invariants hold.
5. Implement trusted owner native UI confirmation for actual dispatch and applicable approvals; revalidate before delivery, separate delivery result, no automatic retry unknown. If provider/Mac trust path unverified, disable direct action and provide Open Origin fallback.
6. Implement external PM and later internal assistant with versioned role prompts, scoped context/redaction, consent, cancellation and tool budget. No silent provider switching or background model calls by default.
7. Implement CI checks for registry/policy coherence, PR tool exposure/exclusion and acceptance cases AI01–AI30 according to supported phase. Test actual native/provider interactions before claiming release.
8. Document exact tests, evidence, status, known gaps, capability matrix, supported versions and migration notes. Stop at gates needing actual Mac, integration or owner authorization.

Acceptance: no self-approval or delegated completion by AI; no privilege from prompt; protected APIs unreachable by model roles; no synthetic success status; local-first manual flow works without AI. Deliver code, tests and evidence by milestone. Do not install or deploy silently.
