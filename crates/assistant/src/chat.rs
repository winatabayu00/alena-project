//! The owner's own Claude Code, driven over its JSON streams instead of a terminal. Permission
//! requests come back to Alena (`--permission-prompt-tool stdio`, as the Agent SDK does).

use alena_application::chat::{ChatEngine, ChatEvent, ChatInput, ChatProcess, ChatStart};
use alena_domain::{AppError, Code, Result};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// Version 1 (owner decision, 2026-12-27): the chat keeps the owner's task list by itself.
const TRACKING: &str = "You keep the owner's task tracker through the alena tools, without being asked. \
This is part of every job, not an optional extra. \
Before you change anything (code, files, configuration, a branch or pull request), make sure it is tracked: \
look at tasks_list, then use the matching task or create one with a short description and checklist steps, and start it. \
This applies to small jobs you finish at once too. Follow-up work you notice gets its own task. \
As you go, tick steps that are really done and comment on findings, results and blockers. \
Complete the task only when the work is verified, and leave it open with a comment when in doubt. \
Do not record questions or small talk. After changing the tracker, say what changed in one line. \
Never put secrets or raw command output in a task or comment.";

#[derive(Default)]
pub struct ClaudeChat {
    /// Overrides the search, for tests.
    pub program: Option<PathBuf>,
}

/// One line per tool call: the name and the part that says what it touches.
fn summary(name: &str, input: &Value) -> String {
    let what = [
        "command",
        "file_path",
        "pattern",
        "url",
        "description",
        "query",
    ]
    .iter()
    .find_map(|key| input[*key].as_str())
    .unwrap_or_default();
    format!("{name} {what}")
        .trim_end()
        .chars()
        .take(200)
        .collect()
}

/// What one output line means. `replies` are answers the CLI is waiting for that need no owner.
fn read(line: &Value) -> (Vec<ChatEvent>, Option<Value>) {
    let mut events = Vec::new();
    let mut reply = None;
    // Subagent chatter is not part of the conversation; its tool calls are.
    let nested = !line["parent_tool_use_id"].is_null();
    match line["type"].as_str().unwrap_or_default() {
        "system" if line["subtype"] == "init" => {
            if let Some(id) = line["session_id"].as_str() {
                events.push(ChatEvent::Session(id.into()));
            }
        }
        "stream_event" if !nested => {
            let delta = &line["event"]["delta"];
            if let Some(text) = delta["text"]
                .as_str()
                .filter(|_| delta["type"] == "text_delta")
            {
                events.push(ChatEvent::Delta(text.into()));
            }
        }
        "assistant" => {
            for block in line["message"]["content"].as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    Some("text") if !nested => {
                        if let Some(text) = block["text"].as_str() {
                            events.push(ChatEvent::Text(text.into()));
                        }
                    }
                    Some("tool_use") => events.push(ChatEvent::Tool(summary(
                        block["name"].as_str().unwrap_or("tool"),
                        &block["input"],
                    ))),
                    _ => {}
                }
            }
        }
        "control_request" => {
            let request = &line["request"];
            let id = line["request_id"].as_str().unwrap_or_default().to_string();
            if request["subtype"] == "can_use_tool" {
                events.push(ChatEvent::Ask {
                    request_id: id,
                    tool: request["tool_name"].as_str().unwrap_or("tool").into(),
                    input: request["input"].clone(),
                });
            } else {
                reply = Some(json!({ "type": "control_response", "response": {
                    "subtype": "error", "request_id": id, "error": "not supported by Alena",
                } }));
            }
        }
        "control_cancel_request" => {
            if let Some(id) = line["request_id"].as_str() {
                events.push(ChatEvent::AskCancelled(id.into()));
            }
        }
        "result" => {
            let failed = line["subtype"] != "success" || line["is_error"] == true;
            let why = line["result"]
                .as_str()
                .or_else(|| line["errors"][0].as_str())
                .or_else(|| line["subtype"].as_str())
                .unwrap_or("the run ended with an error");
            events.push(ChatEvent::Done {
                error: failed.then(|| why.chars().take(300).collect()),
            });
        }
        _ => {}
    }
    (events, reply)
}

fn write(input: ChatInput) -> Value {
    match input {
        ChatInput::User(text) => {
            json!({ "type": "user", "message": { "role": "user", "content": text } })
        }
        ChatInput::Answer {
            request_id,
            allow,
            input,
        } => {
            let answer = if allow {
                json!({ "behavior": "allow", "updatedInput": input })
            } else {
                json!({ "behavior": "deny", "message": "The owner did not allow this." })
            };
            json!({ "type": "control_response", "response": {
                "subtype": "success", "request_id": request_id, "response": answer,
            } })
        }
        ChatInput::Interrupt => {
            json!({ "type": "control_request", "request_id": "alena-stop", "request": { "subtype": "interrupt" } })
        }
    }
}

#[async_trait]
impl ChatEngine for ClaudeChat {
    async fn start(&self, spec: ChatStart) -> Result<ChatProcess> {
        let program = self
            .program
            .clone()
            .or_else(crate::brainstorm::find)
            .ok_or_else(|| {
                AppError::new(Code::AdapterUnavailable, "Claude Code is not installed")
            })?;
        let mut command = tokio::process::Command::new(&program);
        command.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            // Owner decision: Claude Code judges most commands itself and asks about the rest.
            "--permission-mode",
            "auto",
            "--permission-prompt-tool",
            "stdio",
        ]);
        if spec.mcp_config.is_some() {
            command.args(["--append-system-prompt", TRACKING]);
        }
        command.arg("--add-dir").arg(&spec.files);
        if let Some(config) = &spec.mcp_config {
            command.args(["--mcp-config", config]);
        }
        if let Some(id) = &spec.resume {
            // It goes onto a command line, so it must not look like an option.
            if id.starts_with(|c: char| c.is_ascii_hexdigit()) {
                command.args(["--resume", id]);
            }
        }
        // An app opened from Finder has a bare PATH; Claude's shell tools need the usual one.
        let home = std::env::var("HOME").unwrap_or_default();
        let path = format!(
            "{}:{home}/.local/bin:/opt/homebrew/bin:/usr/local/bin",
            std::env::var("PATH").unwrap_or_default()
        );
        command
            .env("PATH", path)
            .env_remove("CLAUDECODE")
            .current_dir(&spec.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Its own group, so what it started can be stopped with it.
            .process_group(0)
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|e| {
            AppError::new(
                Code::AdapterUnavailable,
                format!("Claude did not start: {e}"),
            )
        })?;
        let group = Group(child.id().and_then(|id| i32::try_from(id).ok()));
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(AppError::new(
                Code::AdapterUnavailable,
                "Claude did not start",
            ));
        };
        let (input, mut from_app) = mpsc::unbounded_channel::<ChatInput>();
        let (to_app, events) = mpsc::unbounded_channel();
        let complaints = tokio::spawn(async move {
            let mut kept = Vec::new();
            let mut chunk = [0u8; 1024];
            let mut stderr = stderr;
            while let Ok(n @ 1..) = stderr.read(&mut chunk).await {
                kept.extend_from_slice(&chunk[..n]);
                let extra = kept.len().saturating_sub(600);
                kept.drain(..extra);
            }
            String::from_utf8_lossy(&kept).trim().to_string()
        });
        tokio::spawn(async move {
            // Dropped last, on every way out.
            let group = group;
            let mut lines = BufReader::new(stdout).lines();
            let mut open = false;
            loop {
                let outgoing = tokio::select! {
                    message = from_app.recv() => match message {
                        Some(message) => {
                            open |= matches!(message, ChatInput::User(_));
                            Some(write(message))
                        }
                        // The app let go of this chat. Claude Code gets a moment to end the
                        // commands it runs in groups of their own; the rest is killed on drop.
                        None => {
                            group.signal(libc::SIGTERM);
                            let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
                            return;
                        }
                    },
                    line = lines.next_line() => match line {
                        Ok(Some(line)) => {
                            let line: Value = serde_json::from_str(&line).unwrap_or_default();
                            let (events, reply) = read(&line);
                            for event in events {
                                open &= !matches!(event, ChatEvent::Done { .. });
                                let _ = to_app.send(event);
                            }
                            reply
                        }
                        _ => break,
                    },
                };
                if let Some(mut value) = outgoing.map(|v| v.to_string()) {
                    value.push('\n');
                    if stdin.write_all(value.as_bytes()).await.is_err() {
                        break;
                    }
                }
            }
            drop(stdin);
            let _ = child.wait().await;
            if open {
                let why = complaints.await.unwrap_or_default();
                let error = if why.is_empty() {
                    "Claude stopped unexpectedly".to_string()
                } else {
                    why
                };
                let _ = to_app.send(ChatEvent::Done { error: Some(error) });
            }
        });
        Ok(ChatProcess { input, events })
    }
}

/// The process group of one `claude`: it and the commands it started.
struct Group(Option<i32>);

impl Group {
    fn signal(&self, signal: i32) {
        if let Some(id) = self.0 {
            // SAFETY: plain syscall. A group that is already gone answers ESRCH.
            unsafe { libc::kill(-id, signal) };
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.signal(libc::SIGKILL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in `claude`: asks for one Bash command and reports the answer it got.
    const SCRIPT: &str = r#"#!/bin/sh
echo "$@" > argv
read -r first
echo '{"type":"system","subtype":"init","session_id":"abc"}'
echo '{"type":"stream_event","parent_tool_use_id":null,"event":{"delta":{"type":"text_delta","text":"ha"}}}'
echo '{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"halo"},{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}'
echo '{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"}}}'
read -r answer
echo "$answer" > answer
echo '{"type":"result","subtype":"success","is_error":false,"result":"ok"}'
read -r second
echo 'out of quota' >&2
"#;

    async fn next(p: &mut ChatProcess) -> ChatEvent {
        tokio::time::timeout(std::time::Duration::from_secs(10), p.events.recv())
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn letting_go_of_a_chat_ends_the_commands_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(
            &program,
            "#!/bin/sh\n(trap '' TERM; while :; do sleep 0.1; done) &\necho $! > child\nread -r x\nread -r y\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let claude = ClaudeChat {
            program: Some(program),
        };
        let p = claude
            .start(ChatStart {
                folder: dir.path().into(),
                resume: None,
                mcp_config: None,
                files: "/tmp/attached".into(),
            })
            .await
            .unwrap();
        let wait = || tokio::time::sleep(Duration::from_millis(50));
        let mut child = None;
        for _ in 0..100 {
            child = std::fs::read_to_string(dir.path().join("child"))
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok());
            if child.is_some() {
                break;
            }
            wait().await;
        }
        let child = child.expect("the command started");
        // SAFETY: signal 0 only asks whether the process exists.
        let alive = || unsafe { libc::kill(child, 0) } == 0;
        assert!(alive());
        drop(p);
        for _ in 0..100 {
            if !alive() {
                return;
            }
            wait().await;
        }
        panic!("the command outlived its chat");
    }

    #[tokio::test]
    async fn streams_a_turn_asks_the_owner_and_reports_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, SCRIPT).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let claude = ClaudeChat {
            program: Some(program),
        };
        let mut p = claude
            .start(ChatStart {
                folder: dir.path().into(),
                resume: Some("abc".into()),
                mcp_config: Some("cfg.json".into()),
                files: "/tmp/attached".into(),
            })
            .await
            .unwrap();
        p.input.send(ChatInput::User("secret idea".into())).unwrap();
        assert!(matches!(next(&mut p).await, ChatEvent::Session(s) if s == "abc"));
        assert!(matches!(next(&mut p).await, ChatEvent::Delta(s) if s == "ha"));
        assert!(matches!(next(&mut p).await, ChatEvent::Text(s) if s == "halo"));
        assert!(matches!(next(&mut p).await, ChatEvent::Tool(s) if s == "Bash ls"));
        let ChatEvent::Ask {
            request_id, input, ..
        } = next(&mut p).await
        else {
            panic!("no permission request");
        };
        p.input
            .send(ChatInput::Answer {
                request_id,
                allow: false,
                input,
            })
            .unwrap();
        assert!(matches!(
            next(&mut p).await,
            ChatEvent::Done { error: None }
        ));
        let read = |f: &str| std::fs::read_to_string(dir.path().join(f)).unwrap();
        assert!(read("answer").contains(r#""behavior":"deny""#));
        let argv = read("argv");
        assert!(argv.contains("--permission-mode auto --permission-prompt-tool stdio"));
        assert!(argv.contains("--add-dir /tmp/attached --mcp-config cfg.json --resume abc"));
        assert!(
            !argv.contains("secret idea") && !argv.contains("dangerously"),
            "{argv}"
        );
        p.input.send(ChatInput::User("again".into())).unwrap();
        assert!(
            matches!(next(&mut p).await, ChatEvent::Done { error: Some(e) } if e.contains("out of quota"))
        );
    }
}
