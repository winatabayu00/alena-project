//! Brainstorm turns through the owner's own Claude Code, limited to reading the project folder.

use alena_application::brainstorm::{BrainstormTurn, Brainstormer};
use alena_domain::{AppError, Code, Result};
use async_trait::async_trait;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const LIMIT: Duration = Duration::from_secs(180);

const SCHEMA: &str = r#"{"type":"object","properties":{"reply":{"type":"string"},"tasks":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"description":{"type":"string"},"kind":{"enum":["delegated","manual"]}},"required":["title","description","kind"],"additionalProperties":false}}},"required":["reply","tasks"],"additionalProperties":false}"#;

/// Sent once, ahead of the owner's first message.
const INSTRUCTION: &str =
    "You are helping the owner of the project in this folder think an idea through. \
You can only read files. Ask one question at a time and reply in the owner's language. \
Keep `tasks` empty until the owner asks you to make tasks. Then list small, concrete tasks: \
kind `delegated` for work a coding agent can do, `manual` for work only the owner can do.\n\n";

#[derive(Default)]
pub struct ClaudeCli {
    /// Overrides the search, for tests.
    pub program: Option<PathBuf>,
}

/// An app opened from Finder has a bare PATH, so look where Claude Code installs itself first.
pub(crate) fn find() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let own = [".local/bin", ".volta/bin", ".bun/bin", ".npm-global/bin"]
        .iter()
        .filter_map(|d| home.as_ref().map(|h| h.join(d)));
    let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    let path = std::env::var_os("PATH").unwrap_or_default();
    own.chain(usual)
        .chain(std::env::split_paths(&path))
        .map(|dir| dir.join("claude"))
        .find(|p| p.is_file())
}

fn failed(why: &str) -> AppError {
    let why: String = why.trim().chars().take(300).collect();
    AppError::new(
        Code::AdapterUnavailable,
        format!("Claude did not answer: {why}"),
    )
}

/// The CLI prints one result object, or an array of events that ends with it.
fn parse(out: &str) -> Result<BrainstormTurn> {
    let mut v: Value = serde_json::from_str(out).map_err(|_| failed(out))?;
    if let Some(events) = v.as_array_mut() {
        v = events.pop().unwrap_or_default();
    }
    if v["is_error"].as_bool() != Some(false) {
        return Err(failed(
            v["result"]
                .as_str()
                .unwrap_or("the run ended with an error"),
        ));
    }
    let mut turn = v["structured_output"].take();
    if let Some(o) = turn.as_object_mut() {
        o.insert("session_id".into(), v["session_id"].take());
    }
    serde_json::from_value(turn).map_err(|_| failed("the reply was not in the expected shape"))
}

#[async_trait]
impl Brainstormer for ClaudeCli {
    async fn turn(
        &self,
        folder: &Path,
        session: Option<&str>,
        message: &str,
    ) -> Result<BrainstormTurn> {
        let program = self.program.clone().or_else(find).ok_or_else(|| {
            AppError::new(Code::AdapterUnavailable, "Claude Code is not installed")
        })?;
        let mut command = tokio::process::Command::new(program);
        command
            .args([
                "-p",
                "--restricted",
                "--tools",
                "Read",
                "Grep",
                "Glob",
                "--strict-mcp-config",
            ])
            .args(["--output-format", "json", "--json-schema", SCHEMA])
            .current_dir(folder)
            .env_remove("CLAUDECODE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let input = match session {
            Some(id) => {
                command.args(["--resume", id]);
                message.to_string()
            }
            None => format!("{INSTRUCTION}{message}"),
        };
        let run = async {
            let mut child = command.spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(input.as_bytes()).await?;
            }
            child.wait_with_output().await
        };
        let out = tokio::time::timeout(LIMIT, run)
            .await
            .map_err(|_| failed("it took longer than 3 minutes"))?
            .map_err(|e| failed(&e.to_string()))?;
        if !out.status.success() && out.stdout.is_empty() {
            return Err(failed(&String::from_utf8_lossy(&out.stderr)));
        }
        parse(&String::from_utf8_lossy(&out.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const OK: &str = r#"{"is_error":false,"session_id":"abc","structured_output":{"reply":"hi","tasks":[{"title":"t","description":"d","kind":"manual"}]}}"#;

    /// A stand-in `claude` that records what it was given and prints `script`'s output.
    fn fake(dir: &Path, body: &str) -> ClaudeCli {
        let path = dir.join("claude");
        let script = format!("#!/bin/sh\necho \"$@\" > argv\ncat > stdin\n{body}\n");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        ClaudeCli {
            program: Some(path),
        }
    }

    #[tokio::test]
    async fn passes_read_only_arguments_and_the_message_on_stdin() {
        let dir = tempfile::tempdir().unwrap();
        let claude = fake(dir.path(), &format!("echo '{OK}'"));
        claude.turn(dir.path(), None, "secret idea").await.unwrap();
        let read = |f: &str| std::fs::read_to_string(dir.path().join(f)).unwrap();
        let argv = read("argv");
        assert!(argv.starts_with("-p --restricted --tools Read Grep Glob --strict-mcp-config --output-format json --json-schema {"), "{argv}");
        assert!(
            !argv.contains("--resume") && !argv.contains("secret idea"),
            "{argv}"
        );
        assert!(read("stdin").ends_with("\n\nsecret idea"));
        claude.turn(dir.path(), Some("abc"), "more").await.unwrap();
        assert!(read("argv").trim_end().ends_with("--resume abc"));
        assert_eq!(read("stdin"), "more");
    }

    #[test]
    fn reads_object_and_array_output() {
        for out in [OK.to_string(), format!(r#"[{{"type":"system"}},{OK}]"#)] {
            let turn = parse(&out).unwrap();
            assert_eq!(
                (turn.session_id.as_str(), turn.reply.as_str()),
                ("abc", "hi")
            );
            assert_eq!(turn.tasks.len(), 1);
        }
    }

    #[tokio::test]
    async fn reports_failure_as_a_readable_error() {
        let dir = tempfile::tempdir().unwrap();
        for (body, expected) in [
            ("echo 'not logged in' >&2; exit 1", "not logged in"),
            (
                r#"echo '{"is_error":true,"result":"out of quota"}'; exit 1"#,
                "out of quota",
            ),
            ("echo nonsense", "nonsense"),
        ] {
            let e = fake(dir.path(), body)
                .turn(dir.path(), None, "x")
                .await
                .unwrap_err();
            assert_eq!(e.code, Code::AdapterUnavailable);
            assert!(e.message.contains(expected), "{}", e.message);
        }
        let missing = ClaudeCli {
            program: Some(dir.path().join("nope")),
        };
        let e = missing.turn(dir.path(), None, "x").await.unwrap_err();
        assert_eq!(e.code, Code::AdapterUnavailable);
    }
}
