//! One worker at a time. A fault or timeout kills it; the next request starts a fresh one.

use crate::fail;
use crate::store::{Model, Store};
use alena_application::voice::VoiceEngine;
use alena_domain::Result;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{oneshot, Mutex};

/// Longer than any 400-character segment needs, model load included.
const TIMEOUT: Duration = Duration::from_secs(30);
/// About 90 seconds of 22 kHz audio; also keeps a base64 reply under the 8 MiB frame.
const MAX_PCM: u64 = 4 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(120);

struct Worker {
    model: String,
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    used: Instant,
}

pub struct Engine {
    pub store: Store,
    program: PathBuf,
    timeout: Duration,
    worker: Mutex<Option<Worker>>,
    /// The one running download and the switch that stops it.
    downloading: std::sync::Mutex<Option<(String, oneshot::Sender<()>)>>,
}

/// Frees the download slot however the download ends.
struct Slot<'a>(&'a Engine);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.slot() = None;
    }
}

impl Engine {
    pub fn new(data_dir: &Path, program: PathBuf) -> Engine {
        Engine::with(
            Store::new(data_dir, vec![Model::nina(), Model::smart_turn()]),
            program,
            TIMEOUT,
        )
    }

    pub fn with(store: Store, program: PathBuf, timeout: Duration) -> Engine {
        Engine {
            store,
            program,
            timeout,
            worker: Mutex::new(None),
            downloading: std::sync::Mutex::new(None),
        }
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<(String, oneshot::Sender<()>)>> {
        // Nothing panics while holding it, and the value is whole either way.
        self.downloading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn start(&self, id: &str) -> Result<Worker> {
        if !self.store.find(id)?.voice() {
            return Err(fail("VOICE_MODEL_MISSING", "that model is not a voice"));
        }
        let ready = self.store.ready(id)?;
        let mut child = Command::new(&self.program)
            .args([&ready.model, &ready.tokens, &ready.espeak])
            // Nothing of the daemon's environment reaches the worker.
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| fail("VOICE_ENGINE_CRASHED", "the voice worker did not start"))?;
        let input = child.stdin.take().expect("piped");
        let output = BufReader::new(child.stdout.take().expect("piped"));
        Ok(Worker {
            model: id.into(),
            child,
            input,
            output,
            used: Instant::now(),
        })
    }
}

async fn ask(w: &mut Worker, text: &str, speed: f32) -> Option<(u32, Vec<u8>)> {
    let line = format!("{}\n", serde_json::json!({ "text": text, "speed": speed }));
    w.input.write_all(line.as_bytes()).await.ok()?;
    w.input.flush().await.ok()?;
    let mut header = String::new();
    (&mut w.output)
        .take(1024)
        .read_line(&mut header)
        .await
        .ok()?;
    let header: serde_json::Value = serde_json::from_str(&header).ok()?;
    let rate = u32::try_from(header["sample_rate"].as_u64()?).ok()?;
    let bytes = header["bytes"].as_u64()?;
    if !(8_000..=48_000).contains(&rate) || bytes > MAX_PCM || bytes % 2 != 0 {
        return None;
    }
    let mut pcm = vec![0; bytes as usize];
    w.output.read_exact(&mut pcm).await.ok()?;
    Some((rate, pcm))
}

#[async_trait]
impl VoiceEngine for Engine {
    async fn models(&self) -> Vec<serde_json::Value> {
        let downloading = self.slot().as_ref().map(|(id, _)| id.clone());
        let received = self.store.received.load(Ordering::Relaxed);
        self.store
            .catalog
            .iter()
            .map(|m| {
                let installed = self.store.installed(m);
                let mut item = serde_json::json!({
                    "id": m.id, "name": m.name, "revision": m.revision, "locale": m.locale,
                    "license": m.license, "bytes": m.bytes(),
                    "kind": if m.voice() { "voice" } else { "turn" },
                    "capabilities": m.capabilities,
                    "installed": installed,
                });
                if downloading.as_deref() == Some(m.id.as_str()) {
                    item["received"] = received.into();
                }
                // The app loads the turn model itself; only a verified file is handed over.
                if installed && !m.voice() {
                    if let Ok(ready) = self.store.ready(&m.id) {
                        item["path"] = ready.model.to_string_lossy().into_owned().into();
                    }
                }
                item
            })
            .collect()
    }

    async fn prepare(&self, id: &str, from_dir: Option<&str>) -> Result<()> {
        let (stop, stopped) = oneshot::channel();
        {
            let mut slot = self.slot();
            if slot.is_some() {
                return Err(fail(
                    "VOICE_PROVIDER_UNAVAILABLE",
                    "another download is running",
                ));
            }
            *slot = Some((id.into(), stop));
        }
        let _slot = Slot(self);
        // The download never holds the worker lock, so speaking goes on. An installed model is
        // never written over: `Store::prepare` returns early for one.
        tokio::select! {
            out = self.store.prepare(id, from_dir) => out,
            Ok(()) = stopped => {
                self.store.discard(id);
                Err(fail("VOICE_DOWNLOAD_CANCELLED", "the download was cancelled"))
            }
        }
    }

    async fn cancel(&self, id: &str) {
        let mut slot = self.slot();
        if slot.as_ref().is_some_and(|(running, _)| running == id) {
            if let Some((running, stop)) = slot.take() {
                let _ = stop.send(());
                // Still occupied until the download has cleaned up, so no second one starts.
                *slot = Some((running, oneshot::channel().0));
            }
        }
    }

    async fn remove(&self, id: &str) -> Result<()> {
        let mut worker = self.worker.lock().await;
        *worker = None;
        self.store.remove(id)
    }

    async fn synthesize(&self, id: &str, text: &str, speed: f32) -> Result<(u32, Vec<u8>)> {
        let mut slot = self.worker.lock().await;
        // The worker leaves the slot while it is asked and returns only after a whole reply. A
        // cancelled or failed request drops it, which kills it, so no later request reads its bytes.
        let alive = slot.take().and_then(|mut w| {
            (w.model == id && matches!(w.child.try_wait(), Ok(None))).then_some(w)
        });
        let mut w = match alive {
            Some(w) => w,
            None => self.start(id)?,
        };
        match tokio::time::timeout(self.timeout, ask(&mut w, text, speed)).await {
            Ok(Some(audio)) => {
                w.used = Instant::now();
                *slot = Some(w);
                Ok(audio)
            }
            Ok(None) => Err(fail(
                "VOICE_ENGINE_CRASHED",
                "the voice worker failed; try again",
            )),
            Err(_) => Err(fail("VOICE_TIMEOUT", "the voice took too long")),
        }
    }

    async fn tick(&self) {
        // A synthesis in flight holds the lock and is not idle.
        if let Ok(mut slot) = self.worker.try_lock() {
            if slot.as_ref().is_some_and(|w| w.used.elapsed() > IDLE) {
                *slot = None;
            }
        }
    }
}
