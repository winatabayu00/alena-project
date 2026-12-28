//! Exhaustive state-machine properties and redaction.

use alena_domain::*;

const KINDS: [TaskKind; 2] = [TaskKind::Manual, TaskKind::Delegated];
const STATES: [TaskStatus; 6] = [
    TaskStatus::Todo,
    TaskStatus::InProgress,
    TaskStatus::Waiting,
    TaskStatus::AwaitingReview,
    TaskStatus::Completed,
    TaskStatus::Cancelled,
];

fn events() -> Vec<TaskEvent> {
    use TaskEvent as E;
    vec![
        E::Start,
        E::Dispatch,
        E::RunStarted,
        E::Block(WaitingReason::Other),
        E::Resume,
        E::ManualComplete,
        E::CompletionReported,
        E::ReviewAccept,
        E::ReviewRevise,
        E::Reopen,
        E::Cancel,
        E::Restore,
        E::RunLost,
    ]
}

#[test]
fn a_delegated_task_completes_only_through_review() {
    for kind in KINDS {
        for from in STATES {
            for event in events() {
                let Ok((to, reason)) = transition(kind, from, event) else {
                    continue;
                };
                assert_eq!(
                    reason.is_some(),
                    to == TaskStatus::Waiting,
                    "{kind:?} {from:?} {to:?}"
                );
                if to == TaskStatus::Completed {
                    match kind {
                        TaskKind::Delegated => assert!(matches!(
                            (from, event),
                            (TaskStatus::AwaitingReview, TaskEvent::ReviewAccept)
                        )),
                        TaskKind::Manual => assert!(matches!(
                            event,
                            TaskEvent::ManualComplete | TaskEvent::ReviewAccept
                        )),
                    }
                }
                if from == TaskStatus::Cancelled {
                    assert!(matches!(event, TaskEvent::Restore));
                }
            }
        }
    }
}

#[test]
fn common_credential_shapes_are_redacted() {
    for secret in [
        "sk-ant-api03-abcdefghijklmnop",
        "ghp_abcdefghijklmnopqrstuvwxyz0123",
        "password=hunter2hunter2",
        "Authorization: Bearer abcdefghijklmnop",
        "-----BEGIN PRIVATE KEY-----\nMIIabc\n-----END PRIVATE KEY-----",
    ] {
        let out = redact(secret);
        assert!(out.contains("[REDACTED]"), "{secret} -> {out}");
        for leaked in ["abcdefghijkl", "hunter2", "MIIabc"] {
            assert!(!out.contains(leaked), "{secret} -> {out}");
        }
    }
    assert_eq!(
        redact("ordinary sentence about tasks"),
        "ordinary sentence about tasks"
    );
}

#[test]
fn secrets_in_code_json_and_urls_are_redacted() {
    for (text, secret) in [
        (
            r#"{"user": "a", "db_password": "hunter2 hunter3"}"#,
            "hunter",
        ),
        (r#"{"user":"a","password":"hunter2"}"#, "hunter2"),
        (r#""{\"password\": \"hunter2 hunter3\"}""#, "hunter"),
        (r#"const token = "abc123abc123abc""#, "abc123"),
        (r#"let password: &'static str = "hunter2";"#, "hunter2"),
        (r#"password: hunter2 url="x""#, "hunter2"),
        (r#"const apiKey string = "hunter2""#, "hunter2"),
        ("'password' => 'hunter2',", "hunter2"),
        (r#"if password == "hunter2" {"#, "hunter2"),
        ("db.password.prod=hunter2", "hunter2"),
        (r#"password[0]="hunter2 hunter3""#, "hunter"),
        ("aws_secret_access_key = wJalrXUtnFEMI", "wJalr"),
        ("SECRET_KEY = 'django-insecure-abc'", "django"),
        (r#"PASSWORD = b"hunter2 hunter3""#, "hunter"),
        ("password =p@ss(hunter2)", "hunter2"),
        ("X-API-Key: hunter2", "hunter2"),
        ("kata sandi: hunter2", "hunter2"),
        ("Authorization: Basic dXNlcjpwYXNz", "dXNl"),
        ("postgres://app:hunter2@db.test/shop", "hunter2"),
        ("postgres://app:hun@ter2@db.test/shop", "ter2"),
        ("GET https://x.test/cb?a=1&token=hunter2", "hunter2"),
    ] {
        let out = redact(text);
        assert!(!out.contains(secret), "{text} -> {out}");
        assert_eq!(redact(&out), out, "a second pass changes nothing");
    }
}

#[test]
fn names_and_code_without_a_secret_stay_readable() {
    for text in [
        "apps/web/src/task-list-widget.tsx",
        "disk-usage-report-weekly and risk-assessment-form",
        "src/token.rs:12: fn refresh() {",
        "docs/secret-rotation.md:3: steps",
        "crate::token::refresh(&session)",
        "password reset flow",
        "if token == expected {",
        "const token = Math.random().toString(36);",
        "let token = new_secret(&mut rng, 32)?;",
        "password: \"\"",
        "http://localhost:3000/@fs/app.js",
        "ssh://git@github.com/a/b.git",
    ] {
        assert_eq!(redact(text), text);
    }
    // Only the value goes: the rest of a compact JSON line is still usable.
    assert_eq!(
        redact(r#"{"token":"abc","title":"Buy milk"}"#),
        r#"{"token":[REDACTED],"title":"Buy milk"}"#
    );
    assert_eq!(
        redact("one\npassword=x\nthree").lines().count(),
        3,
        "line numbers do not move"
    );
}
