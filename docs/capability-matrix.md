# Capability matrix

Recorded 2026-12-26. Only observed facts.

| Item | Observed |
|---|---|
| macOS | 27.3 (26C62), arm64 |
| Rust | 1.100.1 (Homebrew) |
| Swift | 6.4.4 (Command Line Tools) |
| Xcode | 27.3 (27C47) |
| Signing identity | none |
| Herdr | 0.9.5 (Homebrew) |
| XcodeGen | 2.49.1 |
| Claude Code | 2.1.358 |
| Codex CLI | 0.179.0 |
| tmux | not installed; adapter parser covered by fixtures only |
| Linux | not checked since CI was removed |
| Brainstorm (`claude -p`, read tools only) | verified with Claude Code 2.1.358; whether `--restricted` skips a project's `CLAUDE.md` is not established |
| Anthropic model check and replies | not verified: no API key used |
| Claude Code via Herdr | detected and `blocked` state read; dispatch refused while blocked. Dispatch, progress and completion reports verified; decision request not exercised. As an MCP client: connects and lists workspaces and tasks |
