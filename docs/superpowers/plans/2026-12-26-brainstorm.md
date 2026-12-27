# Brainstorm Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Chat with Claude about a project inside the widget, review the proposed tasks, create the chosen ones.

**Architecture:** `brainstorm.send` (owner UI only, outside any DB transaction) asks a `Brainstormer` port for one turn. The implementation in `crates/assistant` runs headless `claude` in the project folder. Swift shows the chat and creates tasks with the existing `tasks.create`.

**Tech Stack:** Rust, tokio process, SwiftUI, Claude Code CLI 2.1.358.

**Spec:** `docs/superpowers/specs/2026-12-26-brainstorm-design.md`

## Global Constraints
- Claude arguments, verified 2026-12-26: `-p --restricted --tools Read Grep Glob --strict-mcp-config --output-format json --json-schema <schema> [--resume <session_id>]`; message on stdin; env `CLAUDECODE` removed. The reply is in `structured_output` and `session_id`; the JSON is an object or an array whose last item is that object.
- No task is created before the owner presses the create button.
- Owner UI only: add `brainstorm.send` to `CLI_DENIED` and `contracts/tool-exclusions.json`.
- Timeout 180 s. One turn at a time per workspace.
- UI strings through `L("English", "Indonesia")`. Task kinds are `delegated` or `manual`.

## Review Focus
- App launched from Finder has a minimal PATH: `claude` must still be found.
- A second Send while the first is running: refused, nothing lost.
- Failure or timeout: typed text stays, a readable error shows, no task exists.
- Switching project mid-conversation: each project has its own chat.
- `session_id` that looks like an option (`--x`): rejected before it reaches the command line.

---

### Task 1: Service `brainstorm.send`

**Files:** Create `crates/application/src/brainstorm.rs`; modify `crates/application/src/lib.rs`, `policy/mod.rs`, `contracts/tool-exclusions.json`, `tests/common/mod.rs`; test `crates/application/tests/brainstorm.rs`.

**Interfaces (produces):**
```rust
#[async_trait] pub trait Brainstormer: Send + Sync {
    async fn turn(&self, folder: &Path, session: Option<&str>, message: &str) -> Result<BrainstormTurn>;
}
pub struct BrainstormTurn { pub session_id: String, pub reply: String, pub tasks: Vec<ProposedTask> }
pub struct ProposedTask { pub title: String, pub description: String, pub kind: String }
// App::set_brainstormer(Arc<dyn Brainstormer>)
// brainstorm.send {workspace_id, message, session_id?} -> {session_id, reply, tasks[]}
```

- [ ] **Step 1: Failing tests** with a fake brainstormer that records `(folder, session, message)`:
  - `the_owner_gets_a_reply_and_proposals_without_any_task_being_created`: result equals the fake's turn, folder equals `local_path`, `tasks.list` is empty.
  - `only_the_owner_window_can_brainstorm`: CLI and an external_pm grant get `Code::Forbidden`, fake not called.
  - `bad_requests_never_start_claude`: no folder, empty message, message over 8000 chars, `session_id` `"--x"` → `Code::BadInput`, fake not called.
  - `one_turn_at_a_time_per_project`: fake waits on a `Notify`; a second call gets `Code::RateLimit`; after release a third succeeds, also when the first failed.
- [ ] **Step 2:** `cargo test -p alena-application --test brainstorm` → FAIL to compile.
- [ ] **Step 3:** Implement. Dispatch next to `runtimes.open_project` in `lib.rs`; read the folder with `read_as(actor, "workspaces.get", ..)`; accept `session_id` only if it is hex and dashes; drop proposals with an empty title or unknown kind; keep the busy set in `App`, released by a drop guard.
- [ ] **Step 4:** same command → 4 passed.
- [ ] **Step 5:** Commit `feat: brainstorm service`.

### Task 2: Claude process

**Files:** Create `crates/assistant/src/brainstorm.rs`; modify `crates/assistant/src/lib.rs`, `crates/assistant/Cargo.toml`, `apps/daemon/src/main.rs`.

**Interfaces:** consumes Task 1; produces `pub struct ClaudeCli` implementing `Brainstormer`, with `ClaudeCli::default()` looking in `~/.local/bin`, `/opt/homebrew/bin`, `/usr/local/bin`, then `PATH`, and a `program: Option<PathBuf>` override for tests.

- [ ] **Step 1: Failing tests** with a shell script as `program`: `passes_read_only_arguments_and_the_message_on_stdin` (script writes argv and stdin to files; assert the Global Constraints arguments, `--resume abc` only with a session, message absent from argv); `reads_object_and_array_output`; `reports_failure_as_a_readable_error` (exit 1 with stderr, `is_error: true`, non-JSON, missing program → `Code::AdapterUnavailable`).
- [ ] **Step 2:** `cargo test -p alena-assistant brainstorm` → FAIL.
- [ ] **Step 3:** Implement with `tokio::process::Command`, `kill_on_drop(true)`, `tokio::time::timeout`. The system instruction is prepended to the first message only: ask one question at a time, reply in the owner's language, keep `tasks` empty until asked to make tasks. Wire `app.set_brainstormer` in the daemon.
- [ ] **Step 4:** same command → PASS.
- [ ] **Step 5:** Commit `feat: run claude for brainstorm turns`.

### Task 3: Widget screen

**Files:** Create `apps/macos/Sources/Alena/Brainstorm.swift`; modify `Projects.swift` or `Widgets.swift` (button), `DesktopWidgets.swift` (swap content), `AlenaKit/RPC.swift` (`"brainstorm."` in `isSlow`), `docs/user-guide.md`, `docs/test-results.md`; test `apps/macos/UITests/FlowTests.swift`.

**Interfaces:** consumes `brainstorm.send` and `tasks.create`.

- [ ] **Step 1: Failing UI test** `testBrainstormMakesOnlyTheTickedTasks`: the daemon gets `ALENA_CLAUDE_PATH` (debug builds only, read by the daemon) pointing to a script returning two proposals. Create a workspace with a folder over RPC or UI, pick it, press `brainstorm-open`, send a message, see the reply, press "Make tasks", untick one, press "Create 1 task", find exactly that task in the list.
- [ ] **Step 2:** run that UI test → FAIL (button missing).
- [ ] **Step 3:** Implement. One `BrainstormState` (ObservableObject) per workspace held by `WidgetController`, so it survives switching. Chat bubbles in a scroll view, a spinner while waiting, "Make tasks" sends a fixed request, review rows with toggle, editable title, agent/me picker. Created rows are removed, so a partial failure does not create duplicates on retry. Button only when a project is selected.
- [ ] **Step 4:** `scripts/test.sh` → exit 0.
- [ ] **Step 5:** One live check with real `claude` in a throwaway folder. Commit `feat: brainstorm in the widget`.
