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
            vec![Model::nina(), Model::supertonic(), Model::smart_turn()],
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
        if !self.store.find(id)?.voice() {
            return Err(fail("VOICE_MODEL_MISSING", "that model is not a voice"));
        }
        // Hashing the voice takes a moment, so it stays off the async threads.
        let (store, name) = (self.store.clone(), id.to_string());
        let ready = tokio::task::spawn_blocking(move || store.ready(&name))
            .await
            .map_err(|_| fail("VOICE_ENGINE_CRASHED", "the check was interrupted"))??;
        let mut child = Command::new(&self.program)
            .args(&ready)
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

    /// The loaded worker for this voice, or a new one.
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
                    "kind": if m.voice() { "voice" } else { "turn" },
                    "capabilities": m.capabilities,
                    "installed": installed,
                });
                if downloading.as_deref() == Some(m.id.as_str()) {
                    item["received"] = received.into();
                }
                // The app loads the turn model itself; only a verified file is handed over.
                if installed && !m.voice() {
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
        *worker = None;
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
        // A synthesis in flight holds the lock and is not idle.
        if let Ok(mut slot) = self.worker.try_lock() {
            let idle = Duration::from_secs(self.idle.load(Ordering::Relaxed));
            if slot.as_ref().is_some_and(|w| w.used.elapsed() > idle) {
                *slot = None;
            }
        }
    }
}
