# 15. Windows and Linux (plan only)

Nothing here is built. Alena is a macOS app today; this records what carries over and what does not.

## Carries over
- The rules and storage: `domain`, `application`, `storage`, `protocol`, the SQLite migrations, the tool registry and the AI policy. They are plain Rust.
- The protocol: newline-delimited JSON-RPC, so another interface or the CLI can speak it unchanged.
- The model and Claude Code adapters, provided the CLIs exist on that system.
- `ipc::data_dir` already has a Linux path.

## Has to be replaced
| macOS piece | Linux | Windows |
| --- | --- | --- |
| Unix socket with peer user check | the same | named pipe limited to the current user |
| File modes 0600/0700 (`std::os::unix`) | the same | per-user ACLs |
| Keychain for tokens | Secret Service | Credential Manager |
| Secure Enclave and Touch ID for approvals | no equal everywhere; approvals stay off until there is one | Windows Hello |
| `utun` Tailscale interface (phone access) | `tailscale0` | the Tailscale adapter |
| SwiftUI app, widgets, voice, notifications, calendar | a new interface | a new interface |

## Proposed order
1. Linux daemon and CLI only, with tests passing there. This is the cheapest proof that the core is portable.
2. Windows daemon: the pipe transport, ACLs and data folder.
3. One interface for both, suggested with Tauri (small, Rust behind it). Tasks, reports and the assistant first; agent terminals, approvals and widgets only after their security has an equal on that system.

## Decide before starting
- Which system first, and whether there is a machine to test it on. Untested platform behaviour is a release blocker (AGENTS.md).
- Whether approvals may exist without hardware-backed user presence. Recommended: no.
