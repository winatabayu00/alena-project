//! Voice service: who may call it, what may be read aloud, and settings revisions.

mod common;

use alena_application::voice::{Delivery, VoiceEngine};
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

/// Never answers, so only a cancellation ends a request.
struct Silent;

#[async_trait]
impl VoiceEngine for Silent {
    async fn models(&self) -> Vec<Value> {
        vec![]
    }
    async fn prepare(&self, _: &str, _: Option<&str>) -> Result<()> {
        Ok(())
    }
    async fn remove(&self, _: &str) -> Result<()> {
        Ok(())
    }
    async fn synthesize(&self, _: &str, _: &str, _: &Delivery) -> Result<(u32, Vec<u8>)> {
        std::future::pending().await
    }
}

#[tokio::test]
async fn speech_is_cancelled_by_request_or_utterance_even_before_it_arrives() {
    let h = Harness::new().await;
    h.app.set_voice_engine(Arc::new(Silent));
    let (mut c, _) = config(&h).await;
    c["enabled"] = json!(true);
    c["profile"]["tts_model_id"] = json!("nina-v3");
    ui(
        &h,
        "voice.settings.update",
        json!({ "expected_revision": 0, "config": c }),
    )
    .await
    .unwrap();
    let say = |request: &str, utterance: &str| json!({ "text": "Halo", "request_id": request, "utterance_id": utterance });
    let stop = |params: Value| {
        let h = &h;
        async move {
            loop {
                let out = ui(h, "voice.cancel", params.clone()).await.unwrap();
                if out["stopped"] == 1 {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
    };
    // `stop` runs only once the request is waiting, which `join` guarantees by polling it first.
    let (out, ()) = tokio::join!(ui(&h, "voice.synthesize", say("r1", "u1")), async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        stop(json!({ "request_id": "r1" })).await;
    });
    assert!(out.unwrap_err().message.contains("VOICE_CANCELLED"));
    let (out, ()) = tokio::join!(ui(&h, "voice.synthesize", say("r2", "u1")), async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        stop(json!({ "utterance_id": "u1" })).await;
    });
    assert!(out.unwrap_err().message.contains("VOICE_CANCELLED"));
    // The cancellation overtook the request.
    let late = ui(&h, "voice.synthesize", say("r3", "u1")).await;
    assert!(late.unwrap_err().message.contains("VOICE_CANCELLED"));
    for bad in [
        json!({}),
        json!({ "request_id": "" }),
        json!({ "request_id": "a/b" }),
    ] {
        assert!(ui(&h, "voice.cancel", bad).await.is_err());
    }
}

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
    async fn synthesize(&self, _: &str, _: &str, how: &Delivery) -> Result<(u32, Vec<u8>)> {
        assert_eq!(how.language, "id");
        Ok((22050, vec![how.speaker as u8, 0]))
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
    assert_eq!(
        (&out["sample_rate"], &out["pcm"]),
        (&json!(22050), &json!("AAA="))
    );
    c["profile"]["tts_speaker"] = json!(6);
    ui(&h, "voice.settings.update", update(&c, 1))
        .await
        .unwrap();
    let out = ui(&h, "voice.synthesize", json!({ "text": "Halo" }))
        .await
        .unwrap();
    assert_eq!(out["pcm"], "BgA=", "the seventh speaker");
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
            "voice.models.cancel",
            "voice.speak",
            "voice.synthesize",
            "voice.cancel",
            "voice.warm",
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

#[tokio::test]
async fn a_reply_can_be_read_while_it_is_being_written() {
    let h = Harness::new().await;
    let w = h.workspace("Stream").await;
    h.ok(
        "settings.update",
        json!({ "key": "assistant_mode", "value": "internal" }),
    )
    .await;
    let go = std::sync::Arc::new(tokio::sync::Notify::new());
    h.model.lock().unwrap().stream = Some((
        "Tugas sudah dicatat. token=ghp_abcdefghijklmnop1234 aman. Sisanya belum".into(),
        go.clone(),
    ));
    let sent = h
        .ok(
            "assistant.message",
            json!({ "workspace_id": w, "message": "hi" }),
        )
        .await;
    let ask = json!({ "conversation_id": sent["conversation_id"] });
    let running = h
        .tick_until("conversations.get", ask.clone(), |v| {
            v["messages"][0]["partial"].is_string()
        })
        .await;
    let partial = running["messages"][0]["partial"].as_str().unwrap();
    assert!(partial.starts_with("Tugas sudah dicatat."), "{partial}");
    assert!(!partial.contains("ghp_abc"), "{partial}");
    assert!(!partial.contains("Sisanya"), "{partial}");
    let speak = json!({ "conversation_id": sent["conversation_id"], "message_id": sent["id"] });
    let early = h.ok("voice.speak", speak.clone()).await;
    assert_eq!(early["final"], false);
    let segments = early["segments"].as_array().unwrap();
    assert!(!segments.is_empty() && segments.len() == early["pauses"].as_array().unwrap().len());
    // The owner's style reaches the model as a word, never as instructions.
    let system = h.model.lock().unwrap().prompts[0].0.clone();
    assert!(system.contains("\n- voice_style: friendly"));

    go.notify_one();
    h.tick_until("conversations.get", ask, |v| {
        v["messages"].as_array().unwrap().len() == 2 && v["messages"][0]["partial"].is_null()
    })
    .await;
    let late = h.err(&h.ui, "voice.speak", speak).await;
    assert_eq!(late, alena_domain::Code::NotFound);
}
