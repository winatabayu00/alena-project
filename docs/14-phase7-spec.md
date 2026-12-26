# 14. Phase 7 mini-spec

`docs/10` §10.9 names these items without detail. The scope below is the chosen interpretation.

| Item | Built | Not built |
|---|---|---|
| Automation rules | Triggers: `task.created`, `review.submitted`, `report.submitted`, `approval.requested`. Actions: create task, create note, propose dispatch. Dry run over 30 days. Saved per workspace, owner UI only. | Scripting, shell or HTTP actions, automatic sending or approval. |
| Standalone adapter | A folder inbox: a confirmed dispatch writes a `prompt-*.md` file (mode 0600). | Starting any agent. |
| tmux adapter | Lists panes running a known agent command and focuses them. State is always `unknown`. | Sending keys. |
| Encrypted backup | Argon2id + XChaCha20-Poly1305, passphrase of 12+ characters, never stored. | Passphrase recovery. |
| Folder sync | Push or pull the whole encrypted database through a folder the owner picks. A pull replaces data only after `backup.restore_confirm`. | Merging, servers, background sync. |
| Cross-platform shell | Daemon and CLI build and test on Linux. | A Linux GUI. |
| Adapter SDK | `docs/adapter-sdk.md`. Adapters are compiled in. | Loading third-party binaries. |
| Updates | Fetch an HTTPS manifest, verify a P-256 signature with the owner-configured key, report newer versions. | Download or install. |
| WidgetKit | Blocked, see below. | |

**WidgetKit is blocked.** A widget extension needs an Xcode target, and sharing data with it needs an App Group tied to a signing team. Neither exists on the build machine. The desktop panels cover the same information.

## ADR A18 — Automation safety
A rule runs under the actor `automation` and ignores events written by that actor, so rules cannot trigger each other. Effects and the rule cursor commit in one transaction. A failing rule is switched off and shows its error. Anything that leaves the app is a proposal that still needs owner confirmation.
