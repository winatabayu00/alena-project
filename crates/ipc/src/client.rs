use crate::{read_frame, socket_path};
use alena_protocol::*;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;

#[derive(Debug)]
pub enum ClientError {
    /// The daemon could not be reached; nothing was sent.
    Unavailable(String),
    /// The request may or may not have been applied.
    Unknown(String),
    Rpc(RpcError),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "daemon unavailable: {m}"),
            Self::Unknown(m) => write!(f, "outcome unknown, check before retrying: {m}"),
            Self::Rpc(e) => write!(f, "{}: {}", e.data.error_code, e.message),
        }
    }
}

impl std::error::Error for ClientError {}

pub struct Client {
    read: BufReader<OwnedReadHalf>,
    write: OwnedWriteHalf,
    next: u64,
    pub hello: Value,
}

impl Client {
    pub async fn connect(data_dir: &Path, token: &str, kind: &str) -> Result<Client, ClientError> {
        let stream = UnixStream::connect(socket_path(data_dir))
            .await
            .map_err(|e| ClientError::Unavailable(e.to_string()))?;
        let (read, write) = stream.into_split();
        let mut client = Client {
            read: BufReader::new(read),
            write,
            next: 0,
            hello: Value::Null,
        };
        client.hello = client
            .call(
                "session.hello",
                json!({ "protocol_version": PROTOCOL_VERSION, "client_kind": kind, "token": token }),
            )
            .await?;
        Ok(client)
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value, ClientError> {
        self.next += 1;
        let id = json!(format!("r-{}", self.next));
        let request = Request {
            jsonrpc: "2.0".into(),
            id: id.clone(),
            method: method.into(),
            params,
        };
        let mut line =
            serde_json::to_vec(&request).map_err(|e| ClientError::Unavailable(e.to_string()))?;
        line.push(b'\n');
        if line.len() > MAX_FRAME {
            return Err(ClientError::Unavailable(
                "request exceeds frame limit".into(),
            ));
        }
        let unknown = |e: std::io::Error| ClientError::Unknown(e.to_string());
        self.write.write_all(&line).await.map_err(unknown)?;
        let frame = tokio::time::timeout(
            Duration::from_secs(150),
            read_frame(&mut self.read, MAX_RESPONSE),
        )
        .await
        .map_err(|_| ClientError::Unknown("timed out".into()))?
        .map_err(unknown)?
        .ok_or_else(|| ClientError::Unknown("connection closed".into()))?;
        let response: Response =
            serde_json::from_str(&frame).map_err(|e| ClientError::Unknown(e.to_string()))?;
        match response.error {
            Some(e) => Err(ClientError::Rpc(e)),
            None => Ok(response.result.unwrap_or(Value::Null)),
        }
    }

    /// Next pushed notification on a subscribed connection.
    pub async fn notification(&mut self) -> Result<Option<Notification>, ClientError> {
        let line = read_frame(&mut self.read, MAX_RESPONSE)
            .await
            .map_err(|e| ClientError::Unknown(e.to_string()))?;
        Ok(line.and_then(|l| serde_json::from_str(&l).ok()))
    }
}
