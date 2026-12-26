# Documentation validation
This is a design package, not a deployed application. Validated locally during authoring:
- Executed contracts/schema.sql against an in-memory SQLite database: integrity check returned ok; 27 tables.
- Inserted workspace/manual task; completed task persisted in the smoke-test transaction; checked invalid waiting state and invalid foreign key rejection.
- Checked uniqueness constraints for active run, one approval decision, one approval delivery job.
- Parsed JSON files; validated all 12 tool descriptor input/output schemas against JSON Schema Draft 2020-12. Four RPC request examples with matching registry method schemas were validated, including manual create/report/approval request examples where applicable.
- Checked tool registry did not expose approvals.decide or runs.dispatch as model tools.

Limits: portable schema/JSON checks do not prove state machine/application logic, authentication, native Swift UI, Herdr provider behavior, exact command availability on user's install, performance, packaging or approval safety. No real daemon, macOS app or live integration was implemented. Phase 0 and subsequent release gates are mandatory. Sources are linked in docs/12; contract files are drafts. JSON examples and all test counts inside sample reports are illustrative.

## AI governance validation

Static checks executed during preparation:
- Parsed both machine-readable JSON contracts.
- Compared exact allowlists of all 12 registered tools across four authenticated actor kinds; no owner-only or explicitly excluded method appears in catalog.
- Confirmed task update patch field allowlist equals its registered schema; R2 tools only store proposals/requests.
- Confirmed assistant defaults off, automatic approval/dispatch denied, owner confirmation required, no reusable allow-always.
- Confirmed all 30 planned AI acceptance cases are uniquely numbered and role prompt files are present.
- Checked standalone files for obsolete temporary codename references.

These are **documentation/contract checks**, not runtime security tests. No Rust enforcement code, real native confirmation, adapter, model integration or macOS application is implemented or tested by this document package. Use the implementation gate and actual test evidence in a real repository.
