# Claude chat inside Alena: design

Date: 2026-12-27. Status: approved by the owner on 2026-12-27.

Change on 2026-12-27 after first use: the owner chose `--permission-mode auto` instead of `manual`. Where this document says the mode is always `manual`, read `auto`.

## Intent
The owner works with Claude Code from Alena's own screen, without a terminal. Claude Code stays the engine.

## Goals
- Chat per project: streaming replies, tool activity, stop, resume after restart.
- Answer Claude's permission requests and questions in Alena.
- Send an Alena task to a chat, with the same progress and completion reporting as today.
- See the changes a chat made (Git diff of the project folder).

## Non-goals
No terminal emulator, no agent loop of our own, no parity with every slash command, no bypass-permission mode, no "always allow" button. Herdr stays.

## Approaches
1. **`alenad` runs `claude -p` with JSON streaming (chosen).** Keeps tools, `CLAUDE.md`, MCP and the owner's subscription. Some interactive CLI features are missing.
2. Call the API and build an agent. Full control, but every tool must be rewritten and usage is billed per token.
3. Embed a terminal. Little work, but it is still the CLI view.

## Verified
Claude Code 2.1.358, throwaway folder: with `-p --input-format stream-json --output-format stream-json --permission-mode manual --permission-prompt-tool stdio`, the process sends `control_request`/`can_use_tool` before a Bash command. `allow` ran it, `deny` did not, and partial text arrived as `stream_event`. `stdio` is the value the Agent SDK uses and is not listed in `--help`, so a CLI update could change it: a test against the real CLI is part of acceptance.

Not yet verified: questions (`AskUserQuestion`), plan approval, interrupt, resume. Each is checked before its screen is built; a capability that does not work is left disabled.

## Design
- **Engine.** One process per active chat, owned by `alenad`, in the project folder. Idle for 15 minutes: stopped, and `--resume` on the next message. Daemon restart: running turns are marked interrupted.
- **Permissions.** Each request shows the exact tool input (full command or diff) with **Allow once** and **Deny**. Mode is always `manual`. Unanswered after 10 minutes: denied. Owner UI only: not in the CLI, MCP or tool registry. Rules the owner already allowed in their own Claude settings still run without asking, as in the terminal; they appear in the tool activity.
- **Trust.** `-p` skips Claude's folder trust dialog, so Alena asks once per project before the first chat. Without that, project hooks would run unasked.
- **Storage.** Alena keeps the owner's messages, Claude's replies and a one-line summary per tool call, not tool output. A chat can be deleted. This is a transcript, which `AGENTS.md` does not collect by default: approving this design is the opt-in.
- **Updates.** The screen polls every 300 ms only while a turn runs. Partial text stays in memory.
- **UI.** In the main window under Agents: chat list per project, conversation, changes. The widget's project view gets a button that opens it. Indonesian and English, keyboard and VoiceOver reachable.
- **Tasks and MCP.** A chat gets the same scoped Alena MCP grant that Herdr-started Claude gets today.

## Known limit
The owner UI signs in with a token file that any process of the same user can read. A command the owner allows could therefore read it and answer later requests itself. The chat process is not given that token, and the permission card warns when a command touches Alena's data folder. That warning does not stop a deliberate attempt.

## Rule change in `AGENTS.md` section 5
Add: "Exception: Claude chats that Alena itself runs may be approved in Alena, one request at a time, through the structured permission request, showing the exact input. Terminal and Herdr sessions are unchanged."

## Delivery
1. Chat, streaming, stop, permission cards, trust, resume.
2. Claude's questions, send task to chat, changes view.

## Acceptance
`scripts/test.sh` passes with a stand-in `claude` covering allow, deny, timeout, crash and restart; one run with the real CLI in a throwaway folder; other actors are refused on the new methods.
