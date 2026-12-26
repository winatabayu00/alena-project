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
