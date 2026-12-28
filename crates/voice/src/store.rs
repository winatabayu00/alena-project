//! `<data>/voice/models/<id>/<revision>/`: verified downloads, activated by one rename.

use crate::fail;
use alena_domain::Result;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

/// What a model can really do; Settings offers nothing else.
#[derive(Clone, Copy, Default, serde::Serialize)]
pub struct Capabilities {
    pub rate: bool,
    pub emotion: bool,
    pub pitch: bool,
    /// Sound before the whole segment is rendered.
    pub streaming: bool,
}

#[derive(Clone)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub revision: String,
    pub locale: String,
    pub license: String,
    pub model: Asset,
    /// A voice has a config and phoneme data; a turn analyzer is the model file alone.
    pub config: Option<Asset>,
    /// The espeak-ng phoneme data, as a `.tar.bz2`.
    pub espeak: Option<Asset>,
    pub capabilities: Capabilities,
}

impl Model {
    fn assets(&self) -> impl Iterator<Item = &Asset> {
        [
            Some(&self.model),
            self.config.as_ref(),
            self.espeak.as_ref(),
        ]
        .into_iter()
        .flatten()
    }

    pub fn voice(&self) -> bool {
        self.config.is_some()
    }

    pub fn bytes(&self) -> u64 {
        self.assets().map(|a| a.bytes).sum()
    }

    /// Smart Turn v3.2, CPU. It judges from 8 seconds of audio whether a pause ended the turn;
    /// the app runs it, so the microphone stays there.
    pub fn smart_turn() -> Model {
        const REVISION: &str = "f766f81d3cfdf7737ac64aad813d91bbfd56bf93";
        Model {
            id: "smart-turn-v3.2".into(),
            name: "Smart Turn v3.2 (end of turn, experimental)".into(),
            revision: REVISION.into(),
            locale: "multilingual".into(),
            license: "BSD-2-Clause".into(),
            model: Asset {
                name: "smart-turn-v3.2-cpu.onnx".into(),
                url: format!(
                    "https://huggingface.co/pipecat-ai/smart-turn-v3/resolve/{REVISION}/smart-turn-v3.2-cpu.onnx"
                ),
                sha256: "2bb026316b14a660486a75b1733cd3fbab8c2fd0314dc9af7be49f8cca967e4f".into(),
                bytes: 8_679_182,
            },
            config: None,
            espeak: None,
            capabilities: Capabilities::default(),
        }
    }

    /// ArboTTS Nina v3. Revision and hashes as published on the model card.
    pub fn nina() -> Model {
        const REVISION: &str = "79ce45d25753e0ab3795199d9b7a9a392e6041ef";
        let asset = |name: &str, sha256: &str, bytes| Asset {
            name: name.into(),
            url: format!(
                "https://huggingface.co/arbo-team/arbotts-nina-v3/resolve/{REVISION}/{name}"
            ),
            sha256: sha256.into(),
            bytes,
        };
        Model {
            id: "nina-v3".into(),
            name: "ArboTTS Nina v3 (female, Indonesian and English)".into(),
            revision: REVISION.into(),
            locale: "id-ID".into(),
            license: "Model Apache-2.0 (publisher's claim); espeak-ng data GPL-3.0".into(),
            model: asset(
                "arbotts_v3_nina_fp32.onnx",
                "27c8d32d25c6ac85aad9e924533ba3d2fde307f9ac380ec43b47f2027b312e68",
                63_516_051,
            ),
            config: Some(asset(
                "arbotts_v3_nina_fp32.onnx.json",
                "47c6130b488d67a73d9e3fe07c46f6909f8eb49973b1eb462b46d3a70474e456",
                5_774,
            )),
            espeak: Some(Asset {
                name: "espeak-ng-data.tar.bz2".into(),
                url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/espeak-ng-data.tar.bz2".into(),
                sha256: "4135ccf82e1f40613491c0874d4945ae9e9c7840933d8e25a6f9e003d9ebf533".into(),
                bytes: 7_252_012,
            }),
            capabilities: Capabilities {
                rate: true,
                ..Capabilities::default()
            },
        }
    }
}

fn hash(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut sha = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let n = std::io::Read::read(&mut file, &mut buffer)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    Ok(sha.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn io(e: std::io::Error) -> alena_domain::AppError {
    fail(
        "VOICE_PROVIDER_UNAVAILABLE",
        format!("model files: {}", e.kind()),
    )
}

/// Protobuf `ModelProto.metadata_props` entries. Appending fields to a message is valid
/// protobuf, so the verified weights are not rewritten.
fn metadata(pairs: &[(&str, &str)]) -> Vec<u8> {
    fn field(out: &mut Vec<u8>, tag: u8, body: &[u8]) {
        out.push(tag);
        let mut n = body.len();
        while n > 127 {
            out.push((n & 127) as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
        out.extend_from_slice(body);
    }
    let mut out = Vec::new();
    for (key, value) in pairs {
        let mut entry = Vec::new();
        field(&mut entry, 0x0a, key.as_bytes());
        field(&mut entry, 0x12, value.as_bytes());
        field(&mut out, 0x72, &entry);
    }
    out
}

/// What sherpa-onnx needs beside a Piper model: a token table and a few metadata entries.
fn adapt(dir: &Path, m: &Model) -> Result<()> {
    let bad = || {
        fail(
            "VOICE_MODEL_CORRUPT",
            "the model config is not a Piper voice",
        )
    };
    let Some(config) = &m.config else {
        return std::fs::rename(dir.join(&m.model.name), dir.join("model.onnx")).map_err(io);
    };
    let config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join(&config.name)).map_err(io)?)
            .map_err(|_| bad())?;
    let voice = config["espeak"]["voice"].as_str().ok_or_else(bad)?;
    let rate = config["audio"]["sample_rate"].as_u64().ok_or_else(bad)?;
    let tokens: String = config["phoneme_id_map"]
        .as_object()
        .ok_or_else(bad)?
        .iter()
        // The runtime reads one code point per token.
        .filter(|(k, _)| k.chars().count() == 1)
        .filter_map(|(k, v)| Some(format!("{k} {}\n", v[0].as_u64()?)))
        .collect();
    std::fs::write(dir.join("tokens.txt"), tokens).map_err(io)?;
    let mut onnx = std::fs::read(dir.join(&m.model.name)).map_err(io)?;
    onnx.extend(metadata(&[
        ("model_type", "vits"),
        ("comment", "piper"),
        ("language", &m.locale),
        ("voice", voice),
        ("has_espeak", "1"),
        ("n_speakers", "1"),
        ("sample_rate", &rate.to_string()),
    ]));
    std::fs::write(dir.join("model.onnx"), onnx).map_err(io)?;
    std::fs::remove_file(dir.join(&m.model.name)).map_err(io)
}

pub struct Store {
    root: PathBuf,
    pub(crate) catalog: Vec<Model>,
    /// Bytes received by the running download.
    pub(crate) received: AtomicU64,
}

/// The files the worker is started with.
pub(crate) struct Ready {
    pub model: PathBuf,
    pub tokens: PathBuf,
    pub espeak: PathBuf,
}

impl Store {
    pub fn new(data_dir: &Path, catalog: Vec<Model>) -> Store {
        Store {
            root: data_dir.join("voice"),
            catalog,
            received: AtomicU64::new(0),
        }
    }

    pub(crate) fn find(&self, id: &str) -> Result<&Model> {
        self.catalog
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| fail("VOICE_MODEL_MISSING", "unknown model"))
    }

    fn dir(&self, m: &Model) -> PathBuf {
        self.root.join("models").join(&m.id).join(&m.revision)
    }

    pub fn installed(&self, m: &Model) -> bool {
        self.dir(m).join("manifest.json").is_file()
    }

    /// The paths to load, after checking the model against the hash recorded at install.
    /// A file that no longer matches moves the model aside.
    pub(crate) fn ready(&self, id: &str) -> Result<Ready> {
        let m = self.find(id)?;
        let dir = self.dir(m);
        let manifest: serde_json::Value = std::fs::read(dir.join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or_else(|| fail("VOICE_MODEL_MISSING", "install the voice first"))?;
        let ready = Ready {
            model: dir.join("model.onnx"),
            tokens: dir.join("tokens.txt"),
            espeak: dir.join("espeak-ng-data"),
        };
        let files = [("model", &ready.model), ("tokens", &ready.tokens)];
        let intact = files
            .iter()
            .take(if m.voice() { 2 } else { 1 })
            .all(|(key, path)| hash(path).ok().as_deref() == manifest[*key].as_str());
        if !intact {
            let aside = self.root.join("quarantine");
            std::fs::create_dir_all(&aside).map_err(io)?;
            let _ = std::fs::remove_dir_all(aside.join(&m.id));
            std::fs::rename(&dir, aside.join(&m.id)).map_err(io)?;
            return Err(fail("VOICE_MODEL_CORRUPT", "reinstall the voice"));
        }
        Ok(ready)
    }

    /// Fetch every asset into a temporary folder, verify, adapt, then rename into place.
    pub async fn prepare(&self, id: &str, from_dir: Option<&str>) -> Result<()> {
        let m = self.find(id)?.clone();
        if self.installed(&m) {
            return Ok(());
        }
        let staging = self.root.join("downloads").join(&m.id);
        self.discard(&m.id);
        self.received.store(0, Ordering::Relaxed);
        std::fs::create_dir_all(&staging).map_err(io)?;
        let out = self.stage(&m, &staging, from_dir).await;
        if out.is_err() {
            self.discard(&m.id);
        }
        out
    }

    /// Removes a partial download. An installed model is elsewhere and stays.
    pub(crate) fn discard(&self, id: &str) {
        let _ = std::fs::remove_dir_all(self.root.join("downloads").join(id));
    }

    async fn stage(&self, m: &Model, staging: &Path, from_dir: Option<&str>) -> Result<()> {
        for asset in m.assets() {
            let target = staging.join(&asset.name);
            match from_dir {
                Some(from) => {
                    let source = Path::new(from).join(&asset.name);
                    let size = std::fs::metadata(&source).map_err(io)?.len();
                    if size != asset.bytes {
                        return Err(fail("VOICE_MODEL_CORRUPT", format!("{} size", asset.name)));
                    }
                    std::fs::copy(source, &target).map_err(io)?;
                    self.received.fetch_add(asset.bytes, Ordering::Relaxed);
                }
                None => download(asset, &target, &self.received).await?,
            }
            if hash(&target).map_err(io)? != asset.sha256 {
                return Err(fail("VOICE_MODEL_CORRUPT", format!("{} hash", asset.name)));
            }
        }
        if let Some(espeak) = &m.espeak {
            // The archive's hash was just checked against the pinned value.
            let unpacked = tokio::process::Command::new("/usr/bin/tar")
                .arg("-xjf")
                .arg(staging.join(&espeak.name))
                .arg("-C")
                .arg(staging)
                .kill_on_drop(true)
                .status()
                .await
                .map_err(io)?;
            if !unpacked.success() {
                return Err(fail("VOICE_MODEL_CORRUPT", "phoneme data did not unpack"));
            }
            std::fs::remove_file(staging.join(&espeak.name)).map_err(io)?;
        }
        adapt(staging, m)?;
        let manifest = serde_json::json!({
            "id": m.id, "revision": m.revision, "license": m.license, "locale": m.locale,
            "files": m.assets().map(|a| serde_json::json!({"name": a.name, "sha256": a.sha256, "bytes": a.bytes})).collect::<Vec<_>>(),
            "model": hash(&staging.join("model.onnx")).map_err(io)?,
            "tokens": m.voice().then(|| hash(&staging.join("tokens.txt")).map_err(io)).transpose()?,
        });
        std::fs::write(staging.join("manifest.json"), manifest.to_string()).map_err(io)?;
        let dir = self.dir(m);
        std::fs::create_dir_all(dir.parent().expect("has parent")).map_err(io)?;
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::rename(staging, dir).map_err(io)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let m = self.find(id)?;
        match std::fs::remove_dir_all(self.root.join("models").join(&m.id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
            _ => Ok(()),
        }
    }
}

async fn download(asset: &Asset, target: &Path, received: &AtomicU64) -> Result<()> {
    let failed = |_| {
        fail(
            "VOICE_PROVIDER_UNAVAILABLE",
            "the download failed; try again",
        )
    };
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(failed)?;
    let mut response = client
        .get(&asset.url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(failed)?;
    let mut file = tokio::fs::File::create(target).await.map_err(io)?;
    let mut total = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        total += chunk.len() as u64;
        received.fetch_add(chunk.len() as u64, Ordering::Relaxed);
        if total > asset.bytes {
            return Err(fail(
                "VOICE_MODEL_CORRUPT",
                "the download is larger than pinned",
            ));
        }
        tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
            .await
            .map_err(io)?;
    }
    tokio::io::AsyncWriteExt::flush(&mut file).await.map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pins_are_whole() {
        for m in [Model::nina(), Model::smart_turn()] {
            for a in m.assets() {
                assert_eq!(a.sha256.len(), 64, "{}", a.name);
                assert!(a.url.starts_with("https://") && a.bytes > 0, "{}", a.name);
            }
        }
    }
}
