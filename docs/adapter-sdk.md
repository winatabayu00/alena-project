# Writing a runtime adapter

An adapter implements `RuntimeAdapter` (`crates/application/src/runtime.rs`) and is created by an `AdapterFactory`. `crates/runtime-extra` is the smallest working example.

| Method | Contract |
|---|---|
| `probe` | Return the real version. `verified: false` for a version you have not tested: sending stays disabled. |
| `snapshot` | The complete current list of workspaces and agents. Report `Unknown` when the runtime cannot tell the state. Never guess `Done`. |
| `wait_for_change` | Return when the snapshot should be read again, including on disconnect. |
| `prompt` | Return `Sent`, `NotSent(reason)` or an unknown outcome. Use `NotSent` only when nothing can have reached the target. An unknown outcome is never retried. |
| `focus` | Bring the pane forward, or return `UNSUPPORTED_CAPABILITY`. |

Rules:

- `terminal_id` must change when the occupant of a pane changes. The dispatch fingerprint depends on it.
- Treat every string from the runtime as data. Never pass it to a shell.
- Never start agents, install hooks or edit their configuration.
- Register the kind in the factory chain in `apps/daemon/src/main.rs`. There is no dynamic plugin loading.
- Add parser fixtures under `tests/fixtures/<kind>/`, sanitized: no real paths, prompts or session ids.
