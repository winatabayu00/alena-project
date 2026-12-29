//! A paired phone reaches a short list of things, and nothing without a fresh signature.

mod common;

use alena_application::phone::tailnet;
use alena_application::provider::{ProviderError, Step};
use alena_domain::Code;
use common::*;
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use serde_json::{json, Value};

fn hexed(key: &SigningKey, message: &str) -> String {
    let sig: Signature = key.sign(message.as_bytes());
    hex::encode(sig.to_der().as_bytes())
}

fn public(key: &SigningKey) -> String {
    hex::encode(key.verifying_key().to_sec1_point(false).as_bytes())
}

struct Phone {
    key: SigningKey,
    device: String,
}

fn frame(
    key: &SigningKey,
    device: &str,
    ts: i64,
    nonce: &str,
    method: &str,
    params: &Value,
) -> String {
    let params = params.to_string();
    let message = format!("alena-phone-v1\n{device}\n{ts}\n{nonce}\n{method}\n{params}");
    json!({ "device": device, "ts": ts, "nonce": nonce, "method": method, "params": params, "signature": hexed(key, &message) }).to_string()
}

impl Phone {
    fn frame(&self, method: &str, params: &Value) -> String {
        frame(
            &self.key,
            &self.device,
            chrono::Utc::now().timestamp(),
            &key(),
            method,
            params,
        )
    }
    async fn call(&self, h: &Harness, method: &str, params: Value) -> Result<Value, Code> {
        h.app
            .phone_request(&self.frame(method, &params))
            .await
            .map_err(|e| e.code)
    }
}

fn offer(code: &str, key: &SigningKey) -> String {
    let public = public(key);
    let signature = hexed(key, &format!("alena-pair-v1\n{code}\n{public}"));
    json!({ "pair": code, "public_key": public, "name": "My phone", "signature": signature })
        .to_string()
}

async fn paired() -> (Harness, Phone, String) {
    let h = Harness::new().await;
    let w = h.workspace("Phone").await;
    h.ok(
        "settings.update",
        json!({ "key": "phone", "value": { "enabled": true } }),
    )
    .await;
    h.app.phone_pairing("c0de".into()).unwrap();
    let key = SigningKey::from_slice(&[3u8; 32]).unwrap();
    let out = h.app.phone_request(&offer("c0de", &key)).await.unwrap();
    let device = out["device"].as_str().unwrap().to_string();
    (h, Phone { key, device }, w)
}

#[test]
fn only_a_tailscale_interface_is_used() {
    assert!(tailnet("utun4", [100, 101, 1, 2].into()));
    for (name, ip) in [
        ("en0", [100, 101, 1, 2]),
        ("utun4", [192, 168, 1, 2]),
        ("utun4", [100, 128, 0, 1]),
        ("lo0", [127, 0, 0, 1]),
    ] {
        assert!(!tailnet(name, ip.into()), "{name} {ip:?}");
    }
}

#[tokio::test]
async fn pairing_needs_the_code_once_and_the_switch_on() {
    let h = Harness::new().await;
    let key = SigningKey::from_slice(&[3u8; 32]).unwrap();
    h.app.phone_pairing("c0de".into()).unwrap();
    assert!(
        h.app.phone_request(&offer("c0de", &key)).await.is_err(),
        "off by default"
    );
    h.ok(
        "settings.update",
        json!({ "key": "phone", "value": { "enabled": true } }),
    )
    .await;
    assert!(h.app.phone_request(&offer("nope", &key)).await.is_err());
    assert!(h.app.phone_request(&offer("c0de", &key)).await.is_ok());
    assert!(
        h.app.phone_request(&offer("c0de", &key)).await.is_err(),
        "used"
    );
    h.app.phone_pairing("next".into()).unwrap();
    for _ in 0..5 {
        assert!(h.app.phone_request(&offer("guess", &key)).await.is_err());
    }
    assert!(
        h.app.phone_request(&offer("next", &key)).await.is_err(),
        "too many guesses"
    );
}

#[tokio::test]
async fn a_phone_works_with_its_own_tasks_only_within_the_list() {
    let (h, phone, w) = paired().await;
    let id = phone
        .call(
            &h,
            "tasks.create",
            json!({ "workspace_id": w, "title": "From the phone" }),
        )
        .await
        .unwrap()["id"]
        .clone();
    let got = phone
        .call(&h, "tasks.get", json!({ "task_id": id }))
        .await
        .unwrap();
    assert!(got.to_string().contains("From the phone"), "{got}");
    phone
        .call(
            &h,
            "tasks.complete",
            json!({ "task_id": id, "expected_version": 1 }),
        )
        .await
        .unwrap();
    for method in ["workspaces.list", "tasks.list", "schedule.list"] {
        phone.call(&h, method, json!({})).await.unwrap();
    }
    phone
        .call(
            &h,
            "reports.daily",
            json!({ "local_date": "2026-01-01", "timezone": "Asia/Jakarta" }),
        )
        .await
        .unwrap();

    for method in [
        "approvals.decide",
        "approvals.list",
        "chat.start",
        "chat.get",
        "settings.update",
        "settings.get",
        "data.delete",
        "data.export",
        "secrets.set",
        "mcp.apply",
        "phone.pair_start",
        "conversations.get",
        "tools.call",
    ] {
        assert_eq!(
            phone.call(&h, method, json!({})).await.unwrap_err(),
            Code::Forbidden,
            "{method}"
        );
    }
    let sneaky = json!({ "task_id": id, "expected_version": 1, "override_reason": "x" });
    assert_eq!(
        phone.call(&h, "tasks.complete", sneaky).await.unwrap_err(),
        Code::Forbidden
    );

    let delegated = h
        .ok(
            "tasks.create",
            json!({ "workspace_id": w, "title": "Agent work", "kind": "delegated" }),
        )
        .await["id"]
        .clone();
    let step = h
        .ok(
            "subtasks.create",
            json!({ "task_id": delegated, "title": "s" }),
        )
        .await["id"]
        .clone();
    let tick = json!({ "subtask_id": step, "checked": true, "expected_version": 1 });
    assert_eq!(
        phone
            .call(&h, "subtasks.set_checked", tick)
            .await
            .unwrap_err(),
        Code::Forbidden
    );
}

#[tokio::test]
async fn replayed_old_altered_unknown_and_revoked_requests_are_refused() {
    let (h, phone, _) = paired().await;
    let once = phone.frame("tasks.list", &json!({}));
    h.app.phone_request(&once).await.unwrap();
    assert!(h.app.phone_request(&once).await.is_err(), "replay");
    let old = frame(
        &phone.key,
        &phone.device,
        chrono::Utc::now().timestamp() - 600,
        &key(),
        "tasks.list",
        &json!({}),
    );
    assert!(h.app.phone_request(&old).await.is_err(), "old");
    let altered = phone
        .frame("tasks.list", &json!({}))
        .replace("tasks.list", "tasks.get");
    assert!(h.app.phone_request(&altered).await.is_err(), "altered");
    let stranger = Phone {
        key: SigningKey::from_slice(&[9u8; 32]).unwrap(),
        device: phone.device.clone(),
    };
    assert_eq!(
        stranger
            .call(&h, "tasks.list", json!({}))
            .await
            .unwrap_err(),
        Code::AuthRequired
    );

    h.ok("phone.revoke", json!({ "id": phone.device })).await;
    assert_eq!(
        phone.call(&h, "tasks.list", json!({})).await.unwrap_err(),
        Code::AuthRequired
    );
    assert_eq!(
        h.err(&h.cli, "phone.pair_start", json!({})).await,
        Code::Forbidden
    );
}

#[tokio::test]
async fn a_phone_message_gets_no_repository_tools_and_reads_only_its_own_replies() {
    let (h, phone, _) = paired().await;
    let folder = tempfile::tempdir().unwrap();
    let w = h
        .ok(
            "workspaces.create",
            json!({ "name": "Repo", "mode": "project", "timezone": "Asia/Jakarta" }),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let path = folder.path().canonicalize().unwrap();
    h.ok(
        "workspaces.update",
        json!({ "workspace_id": w, "expected_version": 1, "patch": { "local_path": path } }),
    )
    .await;
    let mut allowed = serde_json::Map::new();
    allowed.insert(w.clone(), json!(path));
    h.ok(
        "settings.update",
        json!({ "key": "assistant_repo", "value": allowed }),
    )
    .await;
    h.ok(
        "settings.update",
        json!({ "key": "assistant_mode", "value": "internal" }),
    )
    .await;

    h.model
        .lock()
        .unwrap()
        .steps
        .push_back(Ok(Step::Reply("hello phone".into())));
    let sent = phone
        .call(
            &h,
            "assistant.message",
            json!({ "workspace_id": w, "message": "hi" }),
        )
        .await
        .unwrap();
    let mut reply = Value::Null;
    for _ in 0..100 {
        h.app.tick().await.unwrap();
        let params = json!({ "message_id": sent["id"] });
        reply = phone.call(&h, "phone.reply", params).await.unwrap();
        if reply["reply"].is_string() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let tools = h.model.lock().unwrap().prompts.last().unwrap().2.clone();
    assert!(!tools.iter().any(|t| t.starts_with("repo_")), "{tools:?}");
    let system = h.model.lock().unwrap().prompts.last().unwrap().0.clone();
    assert!(system.contains("\n- channel: phone_talk"));
    assert_eq!(reply["reply"], json!("hello phone"), "{reply}");

    // The Mac goes on in the phone's conversation, with the files; the phone gets none of it.
    let steps = |text: &str| {
        h.model
            .lock()
            .unwrap()
            .steps
            .push_back(Ok(Step::Reply(text.into())))
    };
    steps("SECRET-FILE-LINE");
    let shared = sent["conversation_id"].clone();
    h.ok(
        "assistant.message",
        json!({ "workspace_id": w, "message": "read it", "conversation_id": shared }),
    )
    .await;
    h.tick_until(
        "conversations.get",
        json!({ "conversation_id": shared }),
        |v| v.to_string().contains("SECRET-FILE-LINE"),
    )
    .await;
    steps("nothing to add");
    let asked = json!({ "workspace_id": w, "message": "repeat that", "conversation_id": shared });
    phone.call(&h, "assistant.message", asked).await.unwrap();
    h.tick_until(
        "conversations.get",
        json!({ "conversation_id": shared }),
        |v| v.to_string().contains("nothing to add"),
    )
    .await;
    let history = h.model.lock().unwrap().prompts.last().unwrap().1.clone();
    assert!(history.contains("hello phone"), "{history}");
    assert!(!history.contains("SECRET-FILE-LINE"), "{history}");

    // The owner's switch opens the same read-only tools the Mac has, and the phone sees each step.
    h.ok(
        "settings.update",
        json!({ "key": "phone", "value": { "enabled": true, "repo": true } }),
    )
    .await;
    {
        let mut model = h.model.lock().unwrap();
        model.steps.push_back(Ok(Step::Tools(vec![
            alena_application::provider::ToolCall {
                id: "1".into(),
                name: "repo_list".into(),
                input: json!({ "path": "" }),
            },
        ])));
        model.steps.push_back(Ok(Step::Reply("empty".into())));
    }
    let sent = phone
        .call(
            &h,
            "assistant.message",
            json!({ "workspace_id": w, "message": "look" }),
        )
        .await
        .unwrap();
    for _ in 0..200 {
        h.app.tick().await.unwrap();
        reply = phone
            .call(&h, "phone.reply", json!({ "message_id": sent["id"] }))
            .await
            .unwrap();
        if reply["reply"].is_string() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let tools = h.model.lock().unwrap().prompts.last().unwrap().2.clone();
    assert!(tools.iter().any(|t| t == "repo_read"), "{tools:?}");
    assert_eq!(reply["step"]["tool"], "repo_list", "{reply}");
    assert_eq!(
        h.err(
            &h.ui,
            "settings.update",
            json!({ "key": "phone", "value": { "enabled": true, "shell": true } })
        )
        .await,
        Code::BadInput
    );

    let mac = h
        .ok(
            "assistant.message",
            json!({ "workspace_id": w, "message": "audit" }),
        )
        .await;
    let peek =
        json!({ "workspace_id": w, "message": "go on", "conversation_id": mac["conversation_id"] });
    assert_eq!(
        phone.call(&h, "assistant.message", peek).await.unwrap_err(),
        Code::Forbidden
    );
    assert_eq!(
        phone
            .call(&h, "phone.reply", json!({ "message_id": mac["id"] }))
            .await
            .unwrap_err(),
        Code::NotFound
    );
}

#[tokio::test]
async fn a_phone_hears_its_answer_while_it_is_being_written() {
    let (h, phone, w) = paired().await;
    h.ok(
        "settings.update",
        json!({ "key": "assistant_mode", "value": "internal" }),
    )
    .await;
    let go = std::sync::Arc::new(tokio::sync::Notify::new());
    {
        let mut model = h.model.lock().unwrap();
        model.stream = Some((
            "Tugas sudah dicatat. token=ghp_abcdefghijklmnop1234 aman. Sisanya belum".into(),
            go.clone(),
        ));
        model
            .steps
            .push_back(Ok(Step::Reply("Tugas sudah dicatat. Selesai.".into())));
    }
    let sent = phone
        .call(
            &h,
            "assistant.message",
            json!({ "workspace_id": w, "message": "hi" }),
        )
        .await
        .unwrap();
    let ask = json!({ "message_id": sent["id"] });
    let mut early = Value::Null;
    for _ in 0..200 {
        h.app.tick().await.unwrap();
        early = phone.call(&h, "phone.reply", ask.clone()).await.unwrap();
        if early["partial"].is_string() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(early["final"], false);
    assert!(early["reply"].is_null());
    assert!(!early["segments"].as_array().unwrap().is_empty(), "{early}");
    assert!(!early.to_string().contains("ghp_abc"), "{early}");

    go.notify_one();
    let mut late = Value::Null;
    for _ in 0..200 {
        late = phone.call(&h, "phone.reply", ask.clone()).await.unwrap();
        if late["reply"].is_string() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(late["final"], true, "{late}");
    assert!(late["partial"].is_null());
    assert_eq!(
        late["segments"].as_array().unwrap().len(),
        late["pauses"].as_array().unwrap().len()
    );
}

#[tokio::test]
async fn a_phone_is_told_why_there_is_no_answer() {
    let (h, phone, w) = paired().await;
    h.ok(
        "settings.update",
        json!({ "key": "assistant_mode", "value": "internal" }),
    )
    .await;
    h.model
        .lock()
        .unwrap()
        .steps
        .push_back(Err(ProviderError::Failed(
            "Sign in again in Settings. (401 {\"raw\":1})".into(),
        )));
    let sent = phone
        .call(
            &h,
            "assistant.message",
            json!({ "workspace_id": w, "message": "hi" }),
        )
        .await
        .unwrap();
    let mut reply = Value::Null;
    for _ in 0..100 {
        h.app.tick().await.unwrap();
        let ask = json!({ "message_id": sent["id"] });
        reply = phone.call(&h, "phone.reply", ask).await.unwrap();
        if reply["status"] == "failed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(reply["error"], "Sign in again in Settings.", "{reply}");
}
