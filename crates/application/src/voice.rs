//! Local voice: owner settings, the model library port and what may be read aloud.
//! Audio devices and the voice session live in the app; no method here changes business state.

use crate::sql::{exec, one, Get};
use crate::{params, Actor, App, Ctx};
use alena_domain::{AppError, Code, Result};
use async_trait::async_trait;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use tokio::sync::oneshot;

const SCHEMA: &str = include_str!("../../../contracts/voice-config.schema.json");
const DEFAULT: &str = include_str!("../../../contracts/voice-config.example.json");
/// One spoken segment, or the sample typed in Settings.
const MAX_TEXT: usize = 400;
/// Synthesis requests running or waiting for the worker. The app sends one at a time.
const MAX_REQUESTS: usize = 8;
/// Cancelled ids remembered, for a request that arrives after its cancellation.
const MAX_CANCELLED: usize = 64;

/// The model library and the synthesis worker.
/// How a piece of text is said.
#[derive(Clone, Debug, PartialEq)]
pub struct Delivery {
    pub speed: f32,
    /// Position in the model's `speakers`; ignored by a model with one.
    pub speaker: u32,
    /// Two letters, for models that must be told.
    pub language: String,
}

impl Default for Delivery {
    fn default() -> Self {
        Self {
            speed: 1.0,
            speaker: 0,
            language: "id".into(),
        }
    }
}

#[async_trait]
pub trait VoiceEngine: Send + Sync {
    /// Every model Alena knows, each with `id`, `installed` and its licence.
    async fn models(&self) -> Vec<Value>;
    /// Download (or copy from `from_dir`) the pinned files and verify them.
    async fn prepare(&self, id: &str, from_dir: Option<&str>) -> Result<()>;
    async fn remove(&self, id: &str) -> Result<()>;
    /// Stop a running download of this model; nothing installed is touched.
    async fn cancel(&self, _id: &str) {}
    /// Mono s16le PCM and its sample rate. Dropping the call abandons the request; the audio it
    /// leaves behind never reaches a later one.
    async fn synthesize(&self, id: &str, text: &str, how: &Delivery) -> Result<(u32, Vec<u8>)>;
    /// Load the voice before it is needed.
    async fn warm(&self, _id: &str) -> Result<()> {
        Ok(())
    }
    /// The words in a 16 kHz mono s16le recording; empty when nobody spoke. Kept in memory only.
    async fn hear(&self, _pcm: &[u8]) -> Result<String> {
        Err(AppError::new(
            Code::UnsupportedCapability,
            "VOICE_PROVIDER_UNAVAILABLE: this Mac cannot recognise speech",
        ))
    }
    /// Load the recogniser before it is needed.
    async fn warm_hearing(&self) -> Result<()> {
        Ok(())
    }
    /// How long an unused worker stays loaded.
    fn idle_after(&self, _seconds: u64) {}
    /// Counts of worker starts, cancelled requests and failures, for diagnosis.
    fn status(&self) -> Value {
        json!({})
    }
    /// Unload an idle worker.
    async fn tick(&self) {}
}

/// Synthesis requests that can still be cancelled. Ids are chosen by the app: one per request, and
/// one per utterance shared by all its requests.
#[derive(Default)]
pub(crate) struct Requests(Mutex<Open>);

#[derive(Default)]
struct Open {
    next: u64,
    running: HashMap<u64, (Vec<String>, oneshot::Sender<()>)>,
    cancelled: VecDeque<String>,
}

/// Takes the request off the list however it ends.
struct Entry<'a>(&'a Requests, u64);

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        self.0.open().running.remove(&self.1);
    }
}

fn cancelled() -> AppError {
    AppError::new(
        Code::AdapterUnavailable,
        "VOICE_CANCELLED: the speech was cancelled",
    )
}

impl Requests {
    fn open(&self) -> std::sync::MutexGuard<'_, Open> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn begin(&self, ids: Vec<String>) -> Result<(Entry<'_>, oneshot::Receiver<()>)> {
        let mut open = self.open();
        if ids.iter().any(|id| open.cancelled.contains(id)) {
            return Err(cancelled());
        }
        if open.running.len() >= MAX_REQUESTS {
            return Err(AppError::new(
                Code::RateLimit,
                "VOICE_BUSY: too much speech is waiting",
            ));
        }
        let (stop, stopped) = oneshot::channel();
        let key = open.next;
        open.next += 1;
        open.running.insert(key, (ids, stop));
        Ok((Entry(self, key), stopped))
    }

    /// Returns how many requests were stopped.
    fn cancel(&self, id: &str) -> usize {
        let mut open = self.open();
        if !open.cancelled.iter().any(|c| c == id) {
            open.cancelled.push_back(id.into());
            if open.cancelled.len() > MAX_CANCELLED {
                open.cancelled.pop_front();
            }
        }
        let keys: Vec<u64> = open
            .running
            .iter()
            .filter(|(_, (ids, _))| ids.iter().any(|i| i == id))
            .map(|(key, _)| *key)
            .collect();
        for key in &keys {
            if let Some((_, stop)) = open.running.remove(key) {
                let _ = stop.send(());
            }
        }
        keys.len()
    }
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
    request_id: Option<String>,
    utterance_id: Option<String>,
}

/// One request, or everything an utterance still has in work.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    request_id: Option<String>,
    utterance_id: Option<String>,
}

fn ids(request: Option<String>, utterance: Option<String>) -> Result<Vec<String>> {
    // Prefixed, so a request and an utterance with the same id stay apart.
    let all = [("r:", request), ("u:", utterance)];
    all.into_iter()
        .filter_map(|(kind, id)| Some((kind, id?)))
        .map(|(kind, id)| {
            let fits = (1..=64).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            fits.then(|| format!("{kind}{id}"))
                .ok_or_else(|| AppError::bad("invalid speech id"))
        })
        .collect()
}

/// The voice the owner chose, while the local voice is on.
fn chosen(config: &Value) -> Result<String> {
    if config["enabled"] != json!(true) {
        return Err(AppError::new(
            Code::RequiresUserAction,
            "VOICE_DISABLED: turn the voice on in Settings",
        ));
    }
    config["profile"]["tts_model_id"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| {
            AppError::new(
                Code::RequiresUserAction,
                "VOICE_MODEL_MISSING: choose a voice in Settings",
            )
        })
}

/// The pieces of an answer to read aloud. While it is being written, `partial` stands for it.
pub(crate) fn spoken(config: &Value, partial: Option<&str>, content: &str) -> Value {
    let locale = config["locale"].as_str().unwrap_or("id-ID");
    let segments = match partial {
        // Only pieces that later text cannot change.
        Some(text) => crate::spoken::settled(text, locale),
        None => crate::spoken::speech(content, locale),
    };
    let base = config["profile"]["pause_ms"].as_u64().unwrap_or(180);
    let preset = config["profile"]["preset"].as_str().unwrap_or_default();
    let (texts, pauses): (Vec<_>, Vec<_>) = segments
        .into_iter()
        .map(|s| (s.text, s.pause.millis(base, preset)))
        .unzip();
    json!({
        "segments": texts,
        "pauses": pauses,
        "pause_ms": base,
        "final": partial.is_none(),
    })
}

impl App {
    pub fn set_voice_engine(&self, engine: std::sync::Arc<dyn VoiceEngine>) {
        let _ = self.voice_engine.set(engine);
    }

    pub(crate) fn engine(&self) -> Result<&std::sync::Arc<dyn VoiceEngine>> {
        self.voice_engine.get().ok_or_else(|| {
            AppError::new(
                Code::UnsupportedCapability,
                "VOICE_PROVIDER_UNAVAILABLE: no voice engine",
            )
        })
    }

    pub(crate) async fn voice_config(&self, actor: &Actor) -> Result<Value> {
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
                    for (name, value) in model["capabilities"].as_object().into_iter().flatten() {
                        tts[name] = value.clone();
                    }
                }
                Ok(json!({
                    "version": 1, "local_only": true, "tts": tts,
                    "worker": self.engine()?.status(),
                }))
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
                Ok(spoken(&config, partial.as_deref(), content.s("content")))
            }
            "voice.synthesize" => {
                let p: Synthesize = params(p)?;
                if p.text.trim().is_empty() || p.text.chars().count() > MAX_TEXT {
                    return Err(AppError::bad("text must be 1 to 400 characters"));
                }
                let ids = ids(p.request_id, p.utterance_id)?;
                let config = self.voice_config(actor).await?;
                let voice = chosen(&config)?;
                let id = p.model_id.unwrap_or(voice);
                let engine = self.engine()?;
                if let Some(seconds) = config["resources"]["worker_idle_unload_seconds"].as_u64() {
                    engine.idle_after(seconds);
                }
                let locale = config["locale"].as_str().unwrap_or("id-ID");
                let how = Delivery {
                    speed: config["profile"]["rate"].as_f64().unwrap_or(1.0) as f32,
                    speaker: config["profile"]["tts_speaker"].as_u64().unwrap_or(0) as u32,
                    language: locale.split('-').next().unwrap_or("id").into(),
                };
                let (_entry, stopped) = self.voice_requests.begin(ids)?;
                let (sample_rate, pcm) = tokio::select! {
                    biased;
                    Ok(()) = stopped => return Err(cancelled()),
                    out = engine.synthesize(&id, &p.text, &how) => out?,
                };
                Ok(json!({
                    "sample_rate": sample_rate,
                    "pcm": base64::engine::general_purpose::STANDARD.encode(pcm),
                }))
            }
            "voice.cancel" => {
                let p: Cancel = params(p)?;
                let ids = ids(p.request_id, p.utterance_id)?;
                if ids.is_empty() {
                    return Err(AppError::bad("name a request or an utterance"));
                }
                let stopped: usize = ids.iter().map(|id| self.voice_requests.cancel(id)).sum();
                Ok(json!({ "stopped": stopped }))
            }
            "voice.warm" => {
                let config = self.voice_config(actor).await?;
                let id = chosen(&config)?;
                self.engine()?.warm(&id).await?;
                Ok(json!({ "model_id": id }))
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
