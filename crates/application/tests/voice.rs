//! Voice service: who may call it, what may be read aloud, and settings revisions.

mod common;

use alena_application::voice::VoiceEngine;
use alena_application::{Actor, ActorKind};
use alena_domain::{Code, Result};
use async_trait::async_trait;
use common::*;

async fn ui(h: &Harness, method: &str, params: Value) -> Result<Value> {
    h.call(&Actor::owner(ActorKind::OwnerUi), method, params)
        .await
}
use serde_json::{json, Value};
use std::sync::Arc;

struct Engine;

#[async_trait]
impl VoiceEngine for Engine {
    async fn models(&self) -> Vec<Value> {
        vec![json!({ "id": "nina-v3", "installed": true })]
    }
    async fn prepare(&self, _: &str, _: Option<&str>) -> Result<()> {
        Ok(())
    }
    async fn remove(&self, _: &str) -> Result<()> {
        Ok(())
    }
    async fn synthesize(&self, _: &str, _: &str, _: f32) -> Result<(u32, Vec<u8>)> {
        Ok((22050, vec![0, 0]))
    }
}

async fn config(h: &Harness) -> (Value, i64) {
    let v = h.ok("voice.settings.get", json!({})).await;
    (v["config"].clone(), v["revision"].as_i64().unwrap())
}

#[tokio::test]
async fn off_by_default_and_saved_with_a_revision() {
    let h = Harness::new().await;
    h.app.set_voice_engine(Arc::new(Engine));
    let (mut c, revision) = config(&h).await;
    assert_eq!((c["enabled"].as_bool(), revision), (Some(false), 0));
    let e = ui(&h, "voice.synthesize", json!({ "text": "Halo" })).await;
    assert_eq!(e.unwrap_err().code, Code::RequiresUserAction);
    c["enabled"] = json!(true);
    c["profile"]["tts_model_id"] = json!("nina-v3");
    let update = |c: &Value, r: i64| json!({ "expected_revision": r, "config": c });
    ui(&h, "voice.settings.update", update(&c, 0))
        .await
        .unwrap();
    let e = ui(&h, "voice.settings.update", update(&c, 0)).await;
    assert_eq!(e.unwrap_err().code, Code::VersionConflict);
    for (path, bad) in [("/local_only", json!(false)), ("/profile/rate", json!(9))] {
        let mut wrong = c.clone();
        *wrong.pointer_mut(path).unwrap() = bad;
        assert!(
            ui(&h, "voice.settings.update", update(&wrong, 1))
                .await
                .is_err(),
            "{path}"
        );
    }
    let out = ui(&h, "voice.synthesize", json!({ "text": "Halo" }))
        .await
        .unwrap();
    assert_eq!(out["sample_rate"], 22050);
    let long = "a".repeat(401);
    assert!(ui(&h, "voice.synthesize", json!({ "text": long }))
        .await
        .is_err());
    // The voice in use cannot be removed.
    let e = ui(&h, "voice.models.remove", json!({ "model_id": "nina-v3" })).await;
    assert_eq!(e.unwrap_err().code, Code::RequiresUserAction);
    let e = ui(
        &h,
        "voice.models.prepare",
        json!({ "model_id": "nina-v3", "consent": false }),
    )
    .await;
    assert_eq!(e.unwrap_err().code, Code::RequiresUserAction);
}

#[tokio::test]
async fn only_the_owner_app_may_use_voice() {
    let h = Harness::new().await;
    h.app.set_voice_engine(Arc::new(Engine));
    for kind in [
        ActorKind::OwnerCli,
        ActorKind::InternalAssistant,
        ActorKind::ExternalPmBridge,
        ActorKind::AgentBridge,
    ] {
        for method in [
            "voice.settings.update",
            "voice.models.prepare",
            "voice.speak",
            "voice.synthesize",
        ] {
            let e = h.app.execute(&Actor::owner(kind), method, json!({})).await;
            assert_eq!(e.unwrap_err().code, Code::Forbidden, "{kind:?} {method}");
        }
    }
    // Only a committed reply of that conversation can be read.
    let e = ui(
        &h,
        "voice.speak",
        json!({ "conversation_id": "x", "message_id": "y" }),
    )
    .await;
    assert_eq!(e.unwrap_err().code, Code::NotFound);
}
