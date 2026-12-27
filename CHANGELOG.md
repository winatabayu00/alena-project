# Changelog

## 0.1.0 (unreleased)
- An iPhone app (`apps/ios`) that works with your Mac over Tailscale, off until you turn it on in Settings.
- MCP hub in Tools: the servers of Claude Code and Codex, added or removed after a preview and a backup.
- Profiles (developer, marketing, design), five themes and a wallpaper from your own picture, in Settings.
- A Tools menu in the widget: monthly calendar of tasks and time blocks, quick links, targets, colour palettes and a moodboard.
- A plan the assistant writes can be edited and sent to Claude with one click.
- A Show/Hide widget button in the main window.
- The assistant can audit a project you allow: read-only file, search and git tools, with each step shown and spoken.
- Opening the app shows the widget again if it had been hidden.
- Voice mode for the built-in assistant: speak, get the answer read aloud, talk over it to stop it (macOS 26). The widget header has a Talk button.
- The built-in assistant can use a ChatGPT subscription (unofficial sign-in, like the Codex CLI), next to the Claude API.
- Tasks have comments. Claude chats record tasks by themselves, keep the checklist and comments, and can finish manual tasks. The daily report lists the day's comments.
- Claude chats now run in auto mode, so permission cards appear only when Claude Code asks.
- Attach files to a Claude chat: paperclip, drag and drop, or ⌘V for files and screenshots.
- Claude chat inside Alena (Agents → Claude chat): streaming replies, one-time permission buttons, questions, stop, resume, send a delegated task, see uncommitted changes.
- Brainstorm in the widget: talk a goal through with Claude, review the proposed tasks, create only the ticked ones.
- No fallback to another model; failures say why and can be retried by the owner. Brainstorm asks consent first.
- Approval details, agent access controls, review history, review and blocked notifications, a wide three-column view.
- Local daemon, CLI and macOS app: workspaces, tasks, reviews, reports, backup and restore.
- Desktop widgets, menu bar, optional status island, notifications, English and Indonesian.
- Herdr, file-inbox and tmux adapters; confirmed dispatch; structured agent reports and approval requests.
- Optional assistant (external PM or Anthropic API) with a bounded tool registry and MCP server.
- Notes, templates, search, focus timer, time blocks, analytics, read-only Git.
- Automation rules, encrypted backup, folder sync, signed update check.
- Known gaps: not notarized, no WidgetKit widget, no terminal dialog parsing, no Linux GUI.
