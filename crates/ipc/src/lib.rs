//! Framing, private Unix-socket server and client.

mod client;
pub mod phone;
mod server;

pub use client::{Client, ClientError};
pub use server::serve;

use std::path::PathBuf;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

/// `ALENA_HOME` wins; otherwise the per-user application data directory.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ALENA_HOME") {
        return PathBuf::from(dir);
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Alena")
    } else {
        home.join(".local/share/alena")
    }
}

pub fn socket_path(dir: &std::path::Path) -> PathBuf {
    dir.join("alenad.sock")
}

/// Read one newline-terminated frame without ever buffering more than `max` bytes.
/// `Ok(None)` is a clean end of stream.
pub async fn read_frame<R: AsyncBufRead + Unpin>(
    r: &mut R,
    max: usize,
) -> std::io::Result<Option<String>> {
    use std::io::{Error, ErrorKind};
    let mut buf = Vec::new();
    let n = (&mut *r)
        .take(max as u64 + 1)
        .read_until(b'\n', &mut buf)
        .await?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() != Some(&b'\n') {
        let why = if buf.len() > max {
            "frame too large"
        } else {
            "truncated frame"
        };
        return Err(Error::new(ErrorKind::InvalidData, why));
    }
    buf.pop();
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "frame is not UTF-8"))
}
