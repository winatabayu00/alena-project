//! tmux parsing and the file-inbox adapter.

use alena_application::runtime::*;
use alena_domain::RuntimeState;
use alena_runtime_extra::*;
use std::sync::Arc;

struct Nothing;

impl AdapterFactory for Nothing {
    fn discover(&self) -> Vec<Endpoint> {
        vec![]
    }
    fn create(&self, _: &Endpoint) -> alena_domain::Result<Arc<dyn RuntimeAdapter>> {
        Err(alena_domain::AppError::bad("unknown kind"))
    }
}

fn endpoint(kind: &str, path: &str) -> Endpoint {
    Endpoint {
        kind: kind.into(),
        name: kind.into(),
        endpoint: path.into(),
    }
}

#[test]
fn tmux_lists_only_known_agents_and_never_claims_a_state() {
    let snapshot = parse_panes(include_str!("../../../tests/fixtures/tmux/list_panes.tsv"));
    assert_eq!(snapshot.workspaces.len(), 2);
    let agents: Vec<_> = snapshot
        .agents
        .iter()
        .map(|a| (a.pane_id.as_str(), a.agent.as_str()))
        .collect();
    assert_eq!(agents, [("%1", "claude"), ("%4", "codex")]);
    assert!(snapshot
        .agents
        .iter()
        .all(|a| a.state == RuntimeState::Unknown));
}

#[tokio::test]
async fn inbox_writes_private_files_and_tmux_refuses_to_type() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let factory = Adapters {
        fallback: Box::new(Nothing),
    };
    assert!(factory.create(&endpoint("standalone", "relative")).is_err());
    assert!(factory.create(&endpoint("other", "/x")).is_err());
    let inbox = dir.path().join("inbox");
    let adapter = factory
        .create(&endpoint("standalone", inbox.to_str().unwrap()))
        .unwrap();
    assert_eq!(adapter.prompt("inbox", "do it").await, Delivery::Sent);
    let file = std::fs::read_dir(&inbox)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "do it");
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o077,
        0
    );
    let tmux = factory.create(&endpoint("tmux", "/nonexistent")).unwrap();
    assert!(matches!(tmux.prompt("%1", "x").await, Delivery::NotSent(_)));
    assert!(tmux.probe().await.is_err());
}
