//! Local voice: owner settings, the model library port and what may be read aloud.
//! Audio devices and the voice session live in the app; no method here changes business state.

use crate::sql::{exec, one, Get};
use crate::{params, Actor, App, Ctx};
use alena_domain::{AppError, Code, Result};
use async_trait::async_trait;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};

const SCHEMA: &str = include_str!("../../../contracts/voice-config.schema.json");
const DEFAULT: &str = include_str!("../../../contracts/voice-config.example.json");
/// One spoken segment, or the sample typed in Settings.
const MAX_TEXT: usize = 400;

/// The model library and the synthesis worker.
#[async_trait]
pub trait VoiceEngine: Send + Sync {
    /// Every model Alena knows, each with `id`, `installed` and its licence.
    async fn models(&self) -> Vec<Value>;
    /// Download (or copy from `from_dir`) the pinned files and verify them.
    async fn prepare(&self, id: &str, from_dir: Option<&str>) -> Result<()>;
    async fn remove(&self, id: &str) -> Result<()>;
    /// Stop a running download of this model; nothing installed is touched.
    async fn cancel(&self, _id: &str) {}
    /// Mono s16le PCM and its sample rate.
    async fn synthesize(&self, id: &str, text: &str, speed: f32) -> Result<(u32, Vec<u8>)>;
    /// Unload an idle worker.
    async fn tick(&self) {}
}

fn check(config: &Value) -> Result<()> {
    let schema: Value = serde_json::from_str(SCHEMA).expect("embedded schema");
    let validator = jsonschema::validator_for(&schema).expect("embedded schema");
    validator
        .validate(config)
        .map_err(|e| AppError::bad(format!("invalid voice setting at {}", e.instance_path())))?;
    Ok(())
}

/// The stored config and its revision; the defaults (everything off) until the owner saves.
async fn stored(ctx: &mut Ctx<'_>) -> Result<(Value, i64)> {
    let row = crate::system::setting(ctx, "voice").await?;
    Ok(match row.is_null() {
        true => (serde_json::from_str(DEFAULT).expect("embedded default"), 0),
        false => (
            upgrade(row["config"].clone()),
            row["revision"].as_i64().unwrap_or(0),
        ),
    })
}

/// Version 1 had no fallback or analyzer switch; both arrive off. It is stored as version 2 by the
/// owner's next save.
fn upgrade(mut config: Value) -> Value {
    if config["schema_version"] == json!(1) {
        config["schema_version"] = json!(2);
        config["profile"]["apple_fallback"] = json!(false);
        config["interaction"]["smart_turn"] = json!(false);
    }
    config
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    expected_revision: i64,
    config: Value,
}

pub async fn handle(ctx: &mut Ctx<'_>, method: &str, p: Value) -> Result<Value> {
    match method {
        "voice.settings.get" => {
            let (config, revision) = stored(ctx).await?;
            Ok(json!({ "config": config, "revision": revision }))
        }
        "voice.settings.update" => {
            let p: Update = params(p)?;
            check(&p.config)?;
            let (_, revision) = stored(ctx).await?;
            if revision != p.expected_revision {
                return Err(AppError::new(
                    Code::VersionConflict,
                    "Voice settings changed elsewhere; reload them",
                ));
            }
            let value = json!({ "config": p.config, "revision": revision + 1 });
            exec(
                ctx.tx,
                "INSERT INTO settings(key,value_json,version,updated_at) VALUES('voice',?,1,?) \
                 ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json, version=version+1, updated_at=excluded.updated_at",
                &[json!(value.to_string()), ctx.stamp()],
            )
            .await?;
            ctx.emit(
                "voice.changed",
                "settings",
                "voice",
                revision + 1,
                None,
                json!({}),
            )
            .await?;
            Ok(ctx.ack("voice", revision + 1))
        }
        _ => Err(AppError::new(
            Code::UnsupportedCapability,
            format!("unknown method {method}"),
        )),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prepare {
    model_id: String,
    /// The owner agreed to the download shown on screen.
    consent: bool,
    from_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelId {
    model_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Speak {
    conversation_id: String,
    message_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Synthesize {
    text: String,
    model_id: Option<String>,
}

impl App {
    pub fn set_voice_engine(&self, engine: std::sync::Arc<dyn VoiceEngine>) {
        let _ = self.voice_engine.set(engine);
    }

    fn engine(&self) -> Result<&std::sync::Arc<dyn VoiceEngine>> {
        self.voice_engine.get().ok_or_else(|| {
            AppError::new(
                Code::UnsupportedCapability,
                "VOICE_PROVIDER_UNAVAILABLE: no voice engine",
            )
        })
    }

    async fn voice_config(&self, actor: &Actor) -> Result<Value> {
        Ok(self.read(actor, "voice.settings.get", json!({})).await?["config"].take())
    }

    pub(crate) async fn voice(&self, actor: &Actor, method: &str, p: Value) -> Result<Value> {
        match method {
            "voice.models.list" => Ok(json!({ "items": self.engine()?.models().await })),
            "voice.models.prepare" => {
                let p: Prepare = params(p)?;
                if !p.consent {
                    return Err(AppError::new(
                        Code::RequiresUserAction,
                        "Installing a model needs your agreement",
                    ));
                }
                self.engine()?
                    .prepare(&p.model_id, p.from_dir.as_deref())
                    .await?;
                Ok(json!({ "installed": p.model_id }))
            }
            "voice.models.cancel" => {
                let p: ModelId = params(p)?;
                self.engine()?.cancel(&p.model_id).await;
                Ok(json!({ "cancelled": p.model_id }))
            }
            "voice.models.remove" => {
                let p: ModelId = params(p)?;
                if self.voice_config(actor).await?["profile"]["tts_model_id"] == json!(p.model_id) {
                    return Err(AppError::new(
                        Code::RequiresUserAction,
                        "That voice is in use; pick another first",
                    ));
                }
                self.engine()?.remove(&p.model_id).await?;
                Ok(json!({ "removed": p.model_id }))
            }
            "voice.capabilities" => {
                let config = self.voice_config(actor).await?;
                let models = self.engine()?.models().await;
                let ready = models.iter().any(|m| {
                    m["installed"] == json!(true) && m["id"] == config["profile"]["tts_model_id"]
                });
                let mut tts =
                    json!({ "ready": ready, "model_id": config["profile"]["tts_model_id"] });
                // Only what the chosen voice can really do.
                if let Some(model) = models
                    .iter()
                    .find(|m| m["id"] == config["profile"]["tts_model_id"])
                {
                    for name in ["rate", "emotion", "pitch", "streaming"] {
                        tts[name] = model["capabilities"][name].clone();
                    }
                }
                Ok(json!({ "version": 1, "local_only": true, "tts": tts }))
            }
            // The reply is looked up here, so only a committed, visible answer can be read.
            "voice.speak" => {
                let p: Speak = params(p)?;
                let config = self.voice_config(actor).await?;
                // While a reply is being written, the owner message it answers stands for it.
                let partial = self.partials.get(&p.message_id);
                let senders = match partial {
                    Some(_) => "('owner')",
                    None => "('assistant','agent')",
                };
                let content = {
                    let db = self.db.read().await;
                    let mut c = db.pool.acquire().await.map_err(alena_storage::db_err)?;
                    one(
                        &mut c,
                        "message",
                        &format!(
                            "SELECT content FROM messages WHERE id=? AND conversation_id=? \
                             AND sender_kind IN {senders} AND status IN ('queued','sent','received')"
                        ),
                        &[json!(p.message_id), json!(p.conversation_id)],
                    )
                    .await?
                };
                let locale = config["locale"].as_str().unwrap_or("id-ID");
                let done = partial.is_none();
                let text = partial.unwrap_or_else(|| content.s("content").to_string());
                Ok(json!({
                    "segments": crate::spoken::speech(&text, locale),
                    "pause_ms": config["profile"]["pause_ms"],
                    "final": done,
                }))
            }
            "voice.synthesize" => {
                let p: Synthesize = params(p)?;
                if p.text.trim().is_empty() || p.text.chars().count() > MAX_TEXT {
                    return Err(AppError::bad("text must be 1 to 400 characters"));
                }
                let config = self.voice_config(actor).await?;
                if config["enabled"] != json!(true) {
                    return Err(AppError::new(
                        Code::RequiresUserAction,
                        "VOICE_DISABLED: turn the voice on in Settings",
                    ));
                }
                let id = match p.model_id {
                    Some(id) => id,
                    None => config["profile"]["tts_model_id"]
                        .as_str()
                        .ok_or_else(|| {
                            AppError::new(
                                Code::RequiresUserAction,
                                "VOICE_MODEL_MISSING: choose a voice in Settings",
                            )
                        })?
                        .into(),
                };
                let speed = config["profile"]["rate"].as_f64().unwrap_or(1.0) as f32;
                let (sample_rate, pcm) = self.engine()?.synthesize(&id, &p.text, speed).await?;
                Ok(json!({
                    "sample_rate": sample_rate,
                    "pcm": base64::engine::general_purpose::STANDARD.encode(pcm),
                }))
            }
            _ => Err(AppError::new(
                Code::UnsupportedCapability,
                format!("unknown method {method}"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_1_setting_upgrades_to_a_valid_one_with_nothing_switched_on() {
        let mut old: Value = serde_json::from_str(DEFAULT).unwrap();
        old["schema_version"] = json!(1);
        old["profile"]
            .as_object_mut()
            .unwrap()
            .remove("apple_fallback");
        old["interaction"]
            .as_object_mut()
            .unwrap()
            .remove("smart_turn");
        old["enabled"] = json!(true);
        let new = upgrade(old);
        check(&new).unwrap();
        assert_eq!(new["profile"]["apple_fallback"], json!(false));
        assert_eq!(new["interaction"]["smart_turn"], json!(false));
        assert_eq!(new["enabled"], json!(true));
    }
}
