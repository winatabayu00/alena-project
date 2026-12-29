//! One worker at a time. A fault or timeout kills it; the next request starts a fresh one. A
//! cancelled request is finished and thrown away if that is quick, which keeps the loaded model;
//! otherwise its worker is killed.

use crate::fail;
use crate::store::{Model, Store};
use alena_application::voice::{Delivery, VoiceEngine};
use alena_domain::Result;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{oneshot, Mutex};

/// Longer than any 400-character segment needs, model load included.
const TIMEOUT: Duration = Duration::from_secs(30);
/// About 90 seconds of 22 kHz audio; also keeps a base64 reply under the 8 MiB frame.
const MAX_PCM: u64 = 4 * 1024 * 1024;
const IDLE_SECONDS: u64 = 120;
/// 30 seconds of 16 kHz speech, as much as the recogniser takes at once.
const MAX_SPEECH: usize = 30 * 16_000 * 2;
/// How long a cancelled segment may run on. Nina needs about 0.2 s for one and 0.9 s to load again.
const DRAIN: Duration = Duration::from_millis(700);

struct Worker {
    model: String,
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    used: Instant,
    asked: u64,
}

/// Counts since the daemon started. No text and no paths.
#[derive(Default)]
struct Counts {
    starts: AtomicU64,
    cancelled: AtomicU64,
    /// Cancelled requests whose worker had to be killed.
    killed: AtomicU64,
    failures: AtomicU64,
}

fn count(n: &AtomicU64) {
    n.fetch_add(1, Ordering::Relaxed);
}

enum Answer {
    Audio(u32, Vec<u8>),
    /// The worker said it cannot; its stream is still in step.
    Refused,
    /// The stream can no longer be trusted.
    Broken,
}

pub struct Engine {
    pub store: Arc<Store>,
    program: PathBuf,
    timeout: Duration,
    worker: Arc<Mutex<Option<Worker>>>,
    /// Turns speech into text. Its own process: in a call both models are in use at once.
    ear: Mutex<Option<Worker>>,
    idle: AtomicU64,
    counts: Arc<Counts>,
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
        let store = Store::new(
            data_dir,
            vec![
                Model::nina(),
                Model::supertonic(),
                Model::smart_turn(),
                Model::whisper(),
            ],
        );
        store.sweep();
        Engine::with(store, program, TIMEOUT)
    }

    pub fn with(store: Store, program: PathBuf, timeout: Duration) -> Engine {
        Engine {
            store: Arc::new(store),
            program,
            timeout,
            worker: Arc::default(),
            ear: Mutex::default(),
            idle: AtomicU64::new(IDLE_SECONDS),
            counts: Arc::default(),
            downloading: std::sync::Mutex::new(None),
        }
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Option<(String, oneshot::Sender<()>)>> {
        // Nothing panics while holding it, and the value is whole either way.
        self.downloading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn start(&self, id: &str) -> Result<Worker> {
        let model = self.store.find(id)?;
        if !model.voice() && !model.hears {
            return Err(fail("VOICE_MODEL_MISSING", "that model is not a voice"));
        }
        let hears = model.hears;
        // Hashing the voice takes a moment, so it stays off the async threads.
        let (store, name) = (self.store.clone(), id.to_string());
        let ready = tokio::task::spawn_blocking(move || store.ready(&name))
            .await
            .map_err(|_| fail("VOICE_ENGINE_CRASHED", "the check was interrupted"))??;
        let mut command = Command::new(&self.program);
        if hears {
            command.arg("--hear").arg(&ready[0]);
        } else {
            command.args(&ready);
        }
        let mut child = command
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
        count(&self.counts.starts);
        Ok(Worker {
            model: id.into(),
            child,
            input,
            output,
            used: Instant::now(),
            asked: 0,
        })
    }

    fn hearing(&self) -> Result<&str> {
        let model = self.store.catalog.iter().find(|m| m.hears);
        model
            .map(|m| m.id.as_str())
            .ok_or_else(|| fail("VOICE_MODEL_MISSING", "no model hears"))
    }

    /// The loaded worker for this model, or a new one.
    async fn take(&self, slot: &mut Option<Worker>, id: &str) -> Result<Worker> {
        let alive = slot
            .take()
            .filter(|w| w.model == id)
            .and_then(|mut w| matches!(w.child.try_wait(), Ok(None)).then_some(w));
        match alive {
            Some(w) => Ok(w),
            None => self.start(id).await,
        }
    }
}

/// One recording to the recogniser. None: the stream can no longer be trusted.
async fn listen(w: &mut Worker, pcm: &[u8]) -> Option<String> {
    w.asked += 1;
    let request = serde_json::json!({ "id": w.asked, "bytes": pcm.len() });
    w.input
        .write_all(format!("{request}\n").as_bytes())
        .await
        .ok()?;
    w.input.write_all(pcm).await.ok()?;
    w.input.flush().await.ok()?;
    let mut line = String::new();
    (&mut w.output)
        .take(64 * 1024)
        .read_line(&mut line)
        .await
        .ok()?;
    let answer: serde_json::Value = serde_json::from_str(&line).ok()?;
    if answer["id"].as_u64() != Some(w.asked) {
        return None;
    }
    answer["text"].as_str().map(str::to_string)
}

async fn ask(w: &mut Worker, text: &str, how: &Delivery) -> Answer {
    w.asked += 1;
    exchange(w, text, how).await.unwrap_or(Answer::Broken)
}

async fn exchange(w: &mut Worker, text: &str, how: &Delivery) -> Option<Answer> {
    let request = serde_json::json!({
        "id": w.asked, "text": text, "speed": how.speed, "speaker": how.speaker, "language": how.language,
    });
    w.input
        .write_all(format!("{request}\n").as_bytes())
        .await
        .ok()?;
    w.input.flush().await.ok()?;
    let mut header = String::new();
    (&mut w.output)
        .take(1024)
        .read_line(&mut header)
        .await
        .ok()?;
    let header: serde_json::Value = serde_json::from_str(&header).ok()?;
    // An answer to another request means the two sides are out of step.
    if header["id"].as_u64() != Some(w.asked) {
        return None;
    }
    if header["error"].is_string() {
        return Some(Answer::Refused);
    }
    let rate = u32::try_from(header["sample_rate"].as_u64()?).ok()?;
    let bytes = header["bytes"].as_u64()?;
    if !(8_000..=48_000).contains(&rate) || bytes > MAX_PCM || bytes % 2 != 0 {
        return None;
    }
    if bytes == 0 {
        return Some(Answer::Refused);
    }
    let mut pcm = vec![0; bytes as usize];
    w.output.read_exact(&mut pcm).await.ok()?;
    Some(Answer::Audio(rate, pcm))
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
                    "license": m.license, "bytes": m.bytes(), "hosts": m.hosts(),
                    "kind": if m.voice() { "voice" } else if m.hears { "hearing" } else { "turn" },
                    "capabilities": m.capabilities,
                    "installed": installed,
                });
                if downloading.as_deref() == Some(m.id.as_str()) {
                    item["received"] = received.into();
                }
                // The app loads the turn model itself; only a verified file is handed over.
                if installed && !m.voice() && !m.hears {
                    if let Some(path) = self.store.path(&m.id) {
                        item["path"] = path.to_string_lossy().into_owned().into();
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
        let mut ear = self.ear.lock().await;
        *worker = None;
        *ear = None;
        self.store.remove(id)
    }

    async fn synthesize(&self, id: &str, text: &str, how: &Delivery) -> Result<(u32, Vec<u8>)> {
        let mut how = how.clone();
        // The choice is kept when the owner moves to a voice with fewer speakers.
        if how.speaker as usize >= self.store.find(id)?.capabilities.speakers.len() {
            how.speaker = 0;
        }
        // A caller that gives up while waiting here has started nothing.
        let mut slot = self.worker.clone().lock_owned().await;
        let mut w = self.take(&mut slot, id).await?;
        let (mut answer, answered) = oneshot::channel();
        let (text, timeout, counts) = (text.to_string(), self.timeout, self.counts.clone());
        // Its own task, holding the lock, so a caller that goes away cannot leave half an answer in
        // the pipe: the worker returns to the slot only when its stream is in step.
        tokio::spawn(async move {
            let out = {
                let work = tokio::time::timeout(timeout, ask(&mut w, &text, &how));
                tokio::pin!(work);
                tokio::select! {
                    out = &mut work => Some(out),
                    () = answer.closed() => {
                        count(&counts.cancelled);
                        match tokio::time::timeout(DRAIN, work).await {
                            Ok(Ok(Answer::Audio(..) | Answer::Refused)) => None,
                            _ => {
                                count(&counts.killed);
                                return;
                            }
                        }
                    }
                }
            };
            let keep = matches!(&out, None | Some(Ok(Answer::Audio(..) | Answer::Refused)));
            if keep {
                w.used = Instant::now();
                *slot = Some(w);
            }
            drop(slot);
            let Some(out) = out else { return };
            let _ = answer.send(match out {
                Ok(Answer::Audio(rate, pcm)) => Ok((rate, pcm)),
                Ok(Answer::Refused) => {
                    count(&counts.failures);
                    Err(fail(
                        "VOICE_SYNTHESIS_FAILED",
                        "the voice could not say this",
                    ))
                }
                Ok(Answer::Broken) => {
                    count(&counts.failures);
                    Err(fail(
                        "VOICE_ENGINE_CRASHED",
                        "the voice worker failed; try again",
                    ))
                }
                Err(_) => {
                    count(&counts.failures);
                    Err(fail("VOICE_TIMEOUT", "the voice took too long"))
                }
            });
        });
        answered
            .await
            .unwrap_or_else(|_| Err(fail("VOICE_ENGINE_CRASHED", "the request was lost")))
    }

    async fn warm(&self, id: &str) -> Result<()> {
        // Busy means loaded. The worker loads its model on its own, before the first request.
        if let Ok(mut slot) = self.worker.try_lock() {
            let mut w = self.take(&mut slot, id).await?;
            w.used = Instant::now();
            *slot = Some(w);
        }
        Ok(())
    }

    async fn hear(&self, pcm: &[u8]) -> Result<String> {
        if pcm.is_empty() || pcm.len() > MAX_SPEECH || !pcm.len().is_multiple_of(2) {
            return Err(alena_domain::AppError::bad("up to 30 seconds of speech"));
        }
        let mut slot = self.ear.lock().await;
        // Back in the slot only after a whole answer; dropped anywhere else, it is killed.
        let mut w = self.take(&mut slot, self.hearing()?).await?;
        match tokio::time::timeout(self.timeout, listen(&mut w, pcm)).await {
            Ok(Some(text)) => {
                w.used = Instant::now();
                *slot = Some(w);
                Ok(text)
            }
            Ok(None) => {
                count(&self.counts.failures);
                Err(fail(
                    "VOICE_ENGINE_CRASHED",
                    "speech recognition failed; try again",
                ))
            }
            Err(_) => {
                count(&self.counts.failures);
                Err(fail("VOICE_TIMEOUT", "speech recognition took too long"))
            }
        }
    }

    async fn warm_hearing(&self) -> Result<()> {
        if let Ok(mut slot) = self.ear.try_lock() {
            let mut w = self.take(&mut slot, self.hearing()?).await?;
            w.used = Instant::now();
            *slot = Some(w);
        }
        Ok(())
    }

    fn idle_after(&self, seconds: u64) {
        self.idle.store(seconds, Ordering::Relaxed);
    }

    fn status(&self) -> serde_json::Value {
        let n = |c: &AtomicU64| c.load(Ordering::Relaxed);
        serde_json::json!({
            "loaded": self.worker.try_lock().map_or(true, |slot| slot.is_some()),
            "starts": n(&self.counts.starts), "cancelled": n(&self.counts.cancelled),
            "killed": n(&self.counts.killed), "failures": n(&self.counts.failures),
        })
    }

    async fn tick(&self) {
        let idle = Duration::from_secs(self.idle.load(Ordering::Relaxed));
        // Work in flight holds the lock and is not idle.
        for slot in [&*self.worker, &self.ear] {
            if let Ok(mut slot) = slot.try_lock() {
                if slot.as_ref().is_some_and(|w| w.used.elapsed() > idle) {
                    *slot = None;
                }
            }
        }
    }
}
