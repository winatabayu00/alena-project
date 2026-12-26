//! Minimal MCP stdio server (initialize, ping, tools/list, tools/call).
//! Every call is authorized and validated by the daemon; this only translates framing.
//! stdout carries protocol messages only.

use alena_ipc::{read_frame, Client, ClientError};
use serde_json::{json, Value};
use tokio::io::{AsyncWriteExt, BufReader};

const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

pub async fn serve(token_file: &str) -> Result<(), ClientError> {
    let token = super::read_bounded(token_file, 128)?;
    let mut client = Client::connect(&alena_ipc::data_dir(), token.trim(), "mcp").await?;
    // Set after a lost connection; the next request dials again. Nothing is resent.
    let mut lost = false;
    let mut input = BufReader::new(tokio::io::stdin());
    let mut output = tokio::io::stdout();
    let io = |e: std::io::Error| ClientError::Unavailable(e.to_string());
    while let Some(line) = read_frame(&mut input, 256 * 1024).await.map_err(io)? {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            write(&mut output, &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "parse error" } })).await.map_err(io)?;
            continue;
        };
        // Notifications get no response.
        let Some(id) = message.get("id").cloned() else {
            continue;
        };
        if lost {
            if let Ok(fresh) = Client::connect(&alena_ipc::data_dir(), token.trim(), "mcp").await {
                client = fresh;
                lost = false;
            }
        }
        let reply = match message["method"].as_str().unwrap_or_default() {
            "initialize" => {
                let asked = message["params"]["protocolVersion"].as_str().unwrap_or_default();
                let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "alena", "version": env!("CARGO_PKG_VERSION") },
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => client.call("tools.list", json!({})).await.inspect_err(|e| lost = !matches!(e, ClientError::Rpc(_))).map(|r| {
                let tools: Vec<Value> = r["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| json!({ "name": t["name"], "description": t["description"], "inputSchema": t["input_schema"] }))
                    .collect();
                json!({ "tools": tools })
            }),
            "tools/call" => {
                let params = json!({ "name": message["params"]["name"], "arguments": message["params"]["arguments"] });
                match client.call("tools.call", params).await {
                    Ok(out) => Ok(json!({ "content": [{ "type": "text", "text": out.to_string() }], "isError": false })),
                    // Tool failures are results, so the model sees the real outcome.
                    Err(e) => {
                        lost = !matches!(e, ClientError::Rpc(_));
                        Ok(json!({ "content": [{ "type": "text", "text": e.to_string() }], "isError": true }))
                    }
                }
            }
            other => {
                write(&mut output, &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("unknown method {other}") } })).await.map_err(io)?;
                continue;
            }
        };
        let response = match reply {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(e) => {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": e.to_string() } })
            }
        };
        write(&mut output, &response).await.map_err(io)?;
    }
    Ok(())
}

async fn write(out: &mut tokio::io::Stdout, value: &Value) -> std::io::Result<()> {
    out.write_all(format!("{value}\n").as_bytes()).await?;
    out.flush().await
}
