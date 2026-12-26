//! Encrypted backups, folder sync and signed update checks (docs/14).

use crate::{new_id, App};
use alena_domain::{fmt_instant, AppError, Code, Result};
use alena_storage::{self as storage, io_err};
use argon2::Argon2;
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use chrono::Utc;
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use serde_json::{json, Value};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"ALENAENC1";
const MAX_ENCRYPTED: u64 = 512 * 1024 * 1024;

fn crypto(what: &str) -> AppError {
    AppError::new(Code::BadInput, what.to_string())
}

fn cipher(passphrase: &str, salt: &[u8]) -> Result<XChaCha20Poly1305> {
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|_| crypto("key derivation failed"))?;
    XChaCha20Poly1305::new_from_slice(&key).map_err(|_| crypto("key derivation failed"))
}

/// `magic | salt(16) | nonce(24) | ciphertext`; the header is authenticated too.
pub fn seal(passphrase: &str, plain: &[u8]) -> Result<Vec<u8>> {
    let mut random = [0u8; 40];
    getrandom::fill(&mut random).map_err(|_| crypto("no randomness available"))?;
    let mut out = [MAGIC, &random].concat();
    let body = cipher(passphrase, &random[..16])?
        .encrypt(
            &XNonce::try_from(&random[16..]).map_err(|_| crypto("nonce"))?,
            Payload {
                msg: plain,
                aad: &out,
            },
        )
        .map_err(|_| crypto("encryption failed"))?;
    out.extend(body);
    Ok(out)
}

pub fn open(passphrase: &str, sealed: &[u8]) -> Result<Vec<u8>> {
    let header = MAGIC.len() + 40;
    if sealed.len() < header || !sealed.starts_with(MAGIC) {
        return Err(crypto("not an Alena encrypted backup"));
    }
    let random = &sealed[MAGIC.len()..header];
    cipher(passphrase, &random[..16])?
        .decrypt(
            &XNonce::try_from(&random[16..]).map_err(|_| crypto("nonce"))?,
            Payload {
                msg: &sealed[header..],
                aad: &sealed[..header],
            },
        )
        .map_err(|_| crypto("wrong passphrase or damaged file"))
}

fn passphrase(p: &Value) -> Result<&str> {
    p["passphrase"]
        .as_str()
        .filter(|s| s.chars().count() >= 12)
        .ok_or_else(|| AppError::bad("passphrase needs at least 12 characters"))
}

fn absolute<'a>(p: &'a Value, key: &str) -> Result<&'a Path> {
    p[key]
        .as_str()
        .map(Path::new)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| AppError::bad(format!("{key} must be an absolute path")))
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .map_err(io_err)
}

fn read_sealed(path: &Path) -> Result<Vec<u8>> {
    let meta = std::fs::metadata(path).map_err(io_err)?;
    if !meta.is_file() || meta.len() > MAX_ENCRYPTED {
        return Err(AppError::bad("not a readable backup file"));
    }
    std::fs::read(path).map_err(io_err)
}

impl App {
    async fn sealed_snapshot(&self, pass: &str) -> Result<Vec<u8>> {
        let plain = PathBuf::from(self.create_backup("sealing").await?);
        let bytes = std::fs::read(&plain).map_err(io_err);
        let _ = std::fs::remove_file(&plain);
        let bytes = bytes?;
        // Never write a copy that could not be imported again.
        if bytes.len() as u64 > MAX_ENCRYPTED - 1024 {
            return Err(AppError::new(
                Code::RequiresUserAction,
                "Data and attachments exceed the 512 MiB limit for encrypted copies",
            ));
        }
        seal(pass, &bytes)
    }

    /// Decrypt into the private backup folder; the normal restore flow takes it from there.
    fn unseal(&self, pass: &str, source: &Path) -> Result<PathBuf> {
        let plain = open(pass, &read_sealed(source)?)?;
        let dir = self.data_dir.join("backups");
        std::fs::create_dir_all(&dir).map_err(io_err)?;
        let path = dir.join(format!(
            "alena-imported-{}.db",
            Utc::now().format("%Y%m%dT%H%M%S%3f")
        ));
        write_new(&path, &plain)?;
        Ok(path)
    }

    pub(crate) async fn portable(&self, method: &str, p: Value) -> Result<Value> {
        match method {
            "backup.export_encrypted" => {
                let path = absolute(&p, "path")?;
                write_new(path, &self.sealed_snapshot(passphrase(&p)?).await?)?;
                Ok(json!({ "path": path }))
            }
            "backup.import_encrypted" => {
                let path = self.unseal(passphrase(&p)?, absolute(&p, "path")?)?;
                Ok(json!({ "path": path }))
            }
            // shortcut: whole-database hand-off through a folder, no merging. Add record-level
            // sync only if two devices must edit at the same time.
            "sync.push" => {
                let folder = absolute(&p, "folder")?;
                let sealed = self.sealed_snapshot(passphrase(&p)?).await?;
                let target = folder.join("alena-sync.enc");
                let staged = folder.join(format!(".alena-sync-{}", new_id()));
                write_new(&staged, &sealed)?;
                // Another device may have written the current copy; keep one step back.
                if target.exists() {
                    std::fs::rename(&target, folder.join("alena-sync.previous.enc"))
                        .map_err(io_err)?;
                }
                std::fs::rename(&staged, &target).map_err(io_err)?;
                Ok(json!({ "path": target, "pushed_at": fmt_instant(Utc::now()) }))
            }
            "sync.pull" => {
                let source = absolute(&p, "folder")?.join("alena-sync.enc");
                let path = self.unseal(passphrase(&p)?, &source)?;
                let (ok, _, _, version) = storage::inspect(&path).await?;
                if !ok || version > storage::supported_version() {
                    return Err(AppError::bad(
                        "The synced copy is damaged or from a newer version",
                    ));
                }
                // Nothing is replaced here: the owner confirms with backup.restore_confirm.
                Ok(json!({ "candidate": path, "requires": "backup.restore_confirm" }))
            }
            _ => Err(AppError::new(Code::UnsupportedCapability, "unknown method")),
        }
    }

    /// Fetch a signed manifest and report whether it is newer. Nothing is downloaded or installed.
    pub(crate) async fn check_update(&self) -> Result<Value> {
        let setting = self
            .query("SELECT value_json FROM settings WHERE key='update'", &[])
            .await?;
        let config = setting
            .first()
            .map(|r| r["value"].clone())
            .unwrap_or(Value::Null);
        let (Some(url), Some(key)) = (config["url"].as_str(), config["public_key"].as_str()) else {
            return Err(AppError::new(
                Code::RequiresUserAction,
                "Set an update URL and its public key first",
            ));
        };
        if !url.starts_with("https://") {
            return Err(AppError::bad("the update URL must use https"));
        }
        let unavailable = |_| {
            AppError::new(
                Code::AdapterUnavailable,
                "could not fetch the update manifest",
            )
        };
        let response = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .https_only(true)
            .build()
            .map_err(unavailable)?
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(unavailable)?;
        if response.content_length().is_some_and(|n| n > 64 * 1024) {
            return Err(AppError::bad("manifest is too large"));
        }
        let body = response.text().await.map_err(unavailable)?;
        verify_manifest(&body, key, env!("CARGO_PKG_VERSION"))
    }
}

/// Manifest: `{"payload":"<json string>","signature":"<hex DER P-256>"}`.
pub fn verify_manifest(body: &str, public_key_hex: &str, current: &str) -> Result<Value> {
    let bad = || AppError::new(Code::Forbidden, "update manifest signature is not valid");
    let outer: Value = serde_json::from_str(body).map_err(|_| bad())?;
    let payload = outer["payload"].as_str().ok_or_else(bad)?;
    let key = VerifyingKey::from_sec1_bytes(&hex::decode(public_key_hex).map_err(|_| bad())?)
        .map_err(|_| bad())?;
    let signature = hex::decode(outer["signature"].as_str().ok_or_else(bad)?).map_err(|_| bad())?;
    key.verify(
        payload.as_bytes(),
        &Signature::from_der(&signature).map_err(|_| bad())?,
    )
    .map_err(|_| bad())?;
    let manifest: Value = serde_json::from_str(payload).map_err(|_| bad())?;
    let parts = |v: &str| {
        v.split('.')
            .map(|n| n.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    let version = manifest["version"].as_str().ok_or_else(bad)?;
    Ok(json!({
        "current": current, "latest": version, "newer": parts(version) > parts(current),
        "url": manifest["url"], "sha256": manifest["sha256"],
    }))
}
