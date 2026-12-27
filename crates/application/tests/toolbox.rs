//! The Tools menu's data and the calendar's task range.

mod common;

use alena_application::{Actor, ActorKind};
use alena_domain::Code;
use common::*;
use serde_json::{json, Value};

fn save(kind: &str, data: Value) -> Value {
    json!({ "kind": kind, "data": data })
}

#[tokio::test]
async fn items_are_checked_versioned_and_closed_to_ai_and_cli() {
    let h = Harness::new().await;
    let w = h.workspace("Tools").await;
    let link = json!({ "title": "Docs", "target": "https://example.com" });
    let id = h.ok("tools_data.save", save("link", link.clone())).await["id"].clone();
    for (kind, data) in [
        (
            "link",
            json!({ "title": "x", "target": "javascript:alert(1)" }),
        ),
        ("link", json!({ "title": "x", "target": "https://" })),
        ("link", json!({ "title": "x", "target": "relative/file" })),
        ("kpi", json!({ "name": "x", "goal": 0, "actual": 1 })),
        ("kpi", json!({ "name": "x", "goal": 10, "actual": -1 })),
        ("palette", json!({ "name": "x", "colors": ["red"] })),
        ("note", json!({})),
    ] {
        assert_eq!(
            h.err(&h.ui, "tools_data.save", save(kind, data)).await,
            Code::BadInput
        );
    }
    h.ok("tools_data.save", json!({ "kind": "kpi", "workspace_id": w, "data": { "name": "Sales", "goal": 10, "actual": 4 } })).await;
    h.ok(
        "tools_data.save",
        save("palette", json!({ "name": "Brand", "colors": ["#A0B1C2"] })),
    )
    .await;

    let stale = json!({ "id": id, "expected_version": 9, "kind": "link", "data": link });
    assert_eq!(
        h.err(&h.ui, "tools_data.save", stale).await,
        Code::VersionConflict
    );
    let kpi = h
        .ok(
            "tools_data.list",
            json!({ "kind": "kpi", "workspace_id": w }),
        )
        .await;
    assert_eq!(kpi["items"][0]["data"]["goal"], json!(10.0));

    assert_eq!(
        h.err(&h.cli, "tools_data.save", save("link", link.clone()))
            .await,
        Code::Forbidden
    );
    let ai = Actor::owner(ActorKind::InternalAssistant);
    assert_eq!(
        h.err(&ai, "tools_data.list", json!({ "kind": "link" }))
            .await,
        Code::Forbidden
    );
    h.ok("tools_data.delete", json!({ "id": id })).await;
    assert_eq!(
        h.ok("tools_data.list", json!({ "kind": "link" })).await["items"],
        json!([])
    );
}

#[tokio::test]
async fn tasks_can_be_listed_for_a_range_of_days() {
    let h = Harness::new().await;
    let w = h.workspace("Calendar").await;
    for (title, field, value) in [
        ("due inside", "due_date", "2026-03-10"),
        ("planned inside", "plan_date", "2026-03-31"),
        ("timed inside", "due_at", "2026-02-28T18:00:00Z"),
        ("outside", "due_date", "2026-04-01"),
    ] {
        h.ok(
            "tasks.create",
            json!({ "workspace_id": w, "title": title, "kind": "manual", field: value }),
        )
        .await;
    }
    let out = h
        .ok(
            "tasks.list",
            json!({ "due_from": "2026-03-01", "due_to": "2026-03-31", "timezone": "Asia/Jakarta" }),
        )
        .await;
    let mut titles: Vec<&str> = out["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, ["due inside", "planned inside", "timed inside"]);
}

#[tokio::test]
async fn profile_and_theme_take_only_known_names() {
    let h = Harness::new().await;
    for (key, good) in [("profile", "design"), ("theme", "comic")] {
        h.ok("settings.update", json!({ "key": key, "value": good }))
            .await;
        assert_eq!(
            h.err(
                &h.ui,
                "settings.update",
                json!({ "key": key, "value": "neon" })
            )
            .await,
            Code::BadInput
        );
    }
}
