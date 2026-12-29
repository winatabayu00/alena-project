//! Read-only look into a project folder for the internal assistant's audits.
//! Only files Git would list (never ignored ones), minus files that usually hold credentials.

use crate::productivity::Git;
use crate::provider::ToolSpec;
use alena_domain::{redact, AppError, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MAX_OUTPUT: usize = 30_000;
const MAX_FILE: u64 = 1_000_000;
const MAX_LINES: usize = 400;
const MAX_MATCHES: usize = 100;

pub(crate) fn specs() -> Vec<ToolSpec> {
    let spec = |name: &str, description: &str, properties: Value, required: &[&str]| ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema: json!({ "type": "object", "additionalProperties": false, "properties": properties, "required": required }),
    };
    vec![
        spec(
            "repo_list",
            "List project files, optionally under one folder.",
            json!({ "path": { "type": "string" } }),
            &[],
        ),
        spec(
            "repo_search",
            "Find a text (not a regular expression, case ignored) in project files. Returns file:line: text.",
            json!({ "text": { "type": "string" }, "path": { "type": "string" } }),
            &["text"],
        ),
        spec(
            "repo_read",
            "Read one project file, 400 lines at most, from line `start`.",
            json!({ "path": { "type": "string" }, "start": { "type": "integer", "minimum": 1 } }),
            &["path"],
        ),
        spec(
            "repo_git",
            "Git status, recent commits, or uncommitted changes. Read only.",
            json!({ "what": { "type": "string", "enum": ["status", "log", "diff"] } }),
            &["what"],
        ),
    ]
}

pub(crate) fn is_tool(name: &str) -> bool {
    name.starts_with("repo_")
}

/// Names that usually hold credentials, whether or not Git ignores them.
fn secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let example = [".example", ".sample", ".template"]
        .iter()
        .any(|s| name.ends_with(s));
    (name.starts_with(".env") && !example)
        || [
            ".pem",
            ".key",
            ".p12",
            ".pfx",
            ".keystore",
            ".jks",
            ".token",
            ".tfstate",
        ]
        .iter()
        .any(|s| name.ends_with(s))
        || [
            "id_rsa",
            "id_ed25519",
            "id_ecdsa",
            "id_dsa",
            "credentials",
            ".git-credentials",
            ".pgpass",
            ".pypirc",
            ".npmrc",
            ".netrc",
            ".htpasswd",
        ]
        .iter()
        .any(|s| name.starts_with(s))
        || ["secrets.", "secret."].iter().any(|s| name.starts_with(s))
        || (name.ends_with(".json")
            && ["serviceaccount", "firebaseadminsdk"]
                .iter()
                .any(|s| name.replace(['-', '_'], "").contains(s)))
}

async fn files(folder: &str, under: Option<&str>) -> Result<Vec<String>> {
    let listed = Git::open(folder)
        .await?
        .text(&[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .await?;
    let under = under
        .map(|u| u.trim_matches('/'))
        .filter(|u| !u.is_empty() && *u != ".");
    Ok(listed
        .split('\0')
        .filter(|f| !f.is_empty() && !secret(f))
        .filter(|f| {
            under.is_none_or(|u| *f == u || f.strip_prefix(u).is_some_and(|r| r.starts_with('/')))
        })
        .map(str::to_string)
        .collect())
}

/// A listed file that really lives inside the folder: a symlink must not lead out of it.
fn inside(folder: &Path, file: &str) -> Option<PathBuf> {
    let root = folder.canonicalize().ok()?;
    let path = root.join(file).canonicalize().ok()?;
    let meta = path.metadata().ok()?;
    let target = path.strip_prefix(&root).ok()?.to_str()?;
    (meta.is_file() && meta.len() <= MAX_FILE && !secret(target)).then_some(path)
}

fn clip(mut text: String) -> String {
    if text.len() > MAX_OUTPUT {
        let mut end = MAX_OUTPUT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n[cut: ask for a narrower path or a later start line]");
    }
    text
}

pub(crate) async fn call(folder: &str, name: &str, args: &Value) -> Result<String> {
    let arg = |key: &str| args[key].as_str();
    let out = match name {
        "repo_list" => files(folder, arg("path")).await?.join("\n"),
        "repo_search" => {
            let needle = arg("text")
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| AppError::bad("text"))?
                .to_lowercase();
            let list = files(folder, arg("path")).await?;
            let root = PathBuf::from(folder);
            tokio::task::spawn_blocking(move || {
                let mut found = vec![];
                for file in list {
                    let Some(path) = inside(&root, &file) else {
                        continue;
                    };
                    // Binary files are not UTF-8 and are skipped.
                    let Ok(text) = std::fs::read_to_string(path) else {
                        continue;
                    };
                    for (n, line) in redact(&text).lines().enumerate() {
                        if line.to_lowercase().contains(&needle) {
                            let line: String = line.trim().chars().take(200).collect();
                            found.push(format!("{file}:{}: {line}", n + 1));
                            if found.len() == MAX_MATCHES {
                                found.push("[more matches not shown]".into());
                                return found.join("\n");
                            }
                        }
                    }
                }
                found.join("\n")
            })
            .await
            .map_err(|_| AppError::bad("search stopped"))?
        }
        "repo_read" => {
            let path = arg("path").ok_or_else(|| AppError::bad("path"))?;
            if !files(folder, Some(path)).await?.iter().any(|f| f == path) {
                return Err(AppError::not_found("project file"));
            }
            let file = inside(Path::new(folder), path)
                .ok_or_else(|| AppError::bad("not a readable text file of this project"))?;
            let text = std::fs::read_to_string(file)
                .map_err(|_| AppError::bad("not a readable text file of this project"))?;
            let start = args["start"].as_u64().unwrap_or(1).max(1) as usize;
            // Redacted as a whole, so a private key block stays hidden from any start line.
            redact(&text)
                .lines()
                .enumerate()
                .skip(start - 1)
                .take(MAX_LINES)
                .map(|(n, l)| format!("{}\t{l}", n + 1))
                .collect::<Vec<_>>()
                .join("\n")
        }
        "repo_git" => {
            let git = Git::open(folder).await?;
            let text = match arg("what") {
                Some("status") => {
                    git.text(&[
                        "status",
                        "--short",
                        "--branch",
                        "--ignore-submodules=all",
                        "--",
                        ".",
                    ])
                    .await?
                }
                Some("log") => {
                    git.text(&["log", "-n", "30", "--no-decorate", "--format=%h %aI %an %s"])
                        .await?
                }
                Some("diff") => {
                    // `--relative`: the project may be a folder inside a bigger repository.
                    let changed = git
                        .text(&[
                            "diff",
                            "--relative",
                            "--name-only",
                            "-z",
                            "--no-renames",
                            "--ignore-submodules=all",
                            "HEAD",
                        ])
                        .await?;
                    let paths: Vec<String> = changed
                        .split('\0')
                        .filter(|f| !f.is_empty() && !secret(f))
                        // More than `clip` lets through, and less than a command line can hold.
                        .take(1000)
                        .map(|f| format!(":(literal){f}"))
                        .collect();
                    if paths.is_empty() {
                        String::new()
                    } else {
                        let mut args = vec![
                            "diff",
                            "--relative",
                            "--no-ext-diff",
                            "--no-textconv",
                            "--no-renames",
                            "HEAD",
                            "--",
                        ];
                        args.extend(paths.iter().map(String::as_str));
                        git.text(&args).await?
                    }
                }
                _ => return Err(AppError::bad("what")),
            };
            redact(&text)
        }
        _ => return Err(AppError::forbidden("tool is not available")),
    };
    Ok(if out.is_empty() {
        "(nothing)".into()
    } else {
        clip(out)
    })
}
