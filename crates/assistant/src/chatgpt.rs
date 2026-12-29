//! ChatGPT-subscription provider: signs in and calls the model the way the Codex CLI does.
//! Unofficial (owner decision, 27 December 2026): OpenAI may change it or restrict the account.
//! Tokens live in the Keychain only. No retry and no fallback to another provider.

use alena_application::auth::new_secret;
use alena_application::provider::*;
use alena_domain::{AppError, Code, Result};
use async_trait::async_trait;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const ORIGINATOR: &str = "codex_cli_rs";
const USER_AGENT: &str = "codex_cli_rs/0.136.0";
const REDIRECT: &str = "http://localhost:1455/auth/callback";
const SCOPE: &str = "openid profile email offline_access";
pub const DEFAULT_MODEL: &str = "gpt-6-luna";
const LOGIN_WINDOW: Duration = Duration::from_secs(300);

#[derive(Clone, Serialize, Deserialize)]
pub struct Tokens {
    access: String,
    refresh: String,
    account_id: String,
    email: String,
    /// Unix seconds.
    expires_at: u64,
}

pub trait TokenStore: Send + Sync {
    fn load(&self) -> Option<Tokens>;
    fn save(&self, tokens: Option<&Tokens>) -> Result<()>;
}

pub struct Keychain;

#[cfg(target_os = "macos")]
impl TokenStore for Keychain {
    fn load(&self) -> Option<Tokens> {
        let raw = security_framework::passwords::get_generic_password("app.alena.chatgpt", "oauth");
        serde_json::from_slice(&raw.ok()?).ok()
    }
    fn save(&self, tokens: Option<&Tokens>) -> Result<()> {
        use security_framework::passwords::*;
        let failed = |_| AppError::new(Code::InternalError, "Keychain refused the change");
        match tokens {
            Some(t) => {
                let raw = serde_json::to_vec(t)
                    .map_err(|_| AppError::new(Code::InternalError, "token encoding"))?;
                set_generic_password("app.alena.chatgpt", "oauth", &raw).map_err(failed)
            }
            None if self.load().is_some() => {
                delete_generic_password("app.alena.chatgpt", "oauth").map_err(failed)
            }
            None => Ok(()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl TokenStore for Keychain {
    fn load(&self) -> Option<Tokens> {
        None
    }
    fn save(&self, _: Option<&Tokens>) -> Result<()> {
        Err(AppError::new(
            Code::UnsupportedCapability,
            "Keychain needs macOS",
        ))
    }
}

#[derive(Clone)]
pub struct ChatGpt {
    store: Arc<dyn TokenStore>,
    auth: String,
    api: String,
    /// Refresh tokens rotate, so only one refresh may run at a time.
    refreshing: Arc<tokio::sync::Mutex<()>>,
    /// Signing out and keeping a refreshed token never interleave.
    storing: Arc<std::sync::Mutex<()>>,
    listener: Arc<std::sync::Mutex<Option<tokio::task::AbortHandle>>>,
}

impl Default for ChatGpt {
    fn default() -> Self {
        Self::new(
            Arc::new(Keychain),
            "https://auth.openai.com".into(),
            "https://chatgpt.com/backend-api/codex".into(),
        )
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn client() -> std::result::Result<reqwest::Client, ProviderError> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|_| ProviderError::Failed("could not start the network client".into()))
}

/// The claims of a JWT. Not verified: it came straight from the issuer over TLS.
fn claims(jwt: &str) -> Value {
    jwt.split('.')
        .nth(1)
        .and_then(|part| URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

impl ChatGpt {
    pub fn new(store: Arc<dyn TokenStore>, auth: String, api: String) -> Self {
        Self {
            store,
            auth,
            api,
            refreshing: Arc::default(),
            storing: Arc::default(),
            listener: Arc::default(),
        }
    }

    pub fn account(&self) -> Option<String> {
        self.store.load().map(|t| t.email)
    }

    pub fn logout(&self) -> Result<()> {
        self.stop_listening();
        let _one = self.storing.lock().unwrap();
        self.store.save(None)
    }

    fn stop_listening(&self) {
        if let Some(old) = self.listener.lock().unwrap().take() {
            old.abort();
        }
    }

    fn authorize_url(&self, verifier: &str, state: &str) -> Result<String> {
        let url = reqwest::Url::parse_with_params(
            &format!("{}/oauth/authorize", self.auth),
            [
                ("response_type", "code"),
                ("client_id", CLIENT_ID),
                ("redirect_uri", REDIRECT),
                ("scope", SCOPE),
                ("code_challenge", &challenge(verifier)),
                ("code_challenge_method", "S256"),
                ("state", state),
                ("id_token_add_organizations", "true"),
                ("codex_cli_simplified_flow", "true"),
                ("originator", ORIGINATOR),
            ],
        )
        .map_err(|_| AppError::new(Code::InternalError, "bad sign-in address"))?;
        Ok(url.into())
    }

    /// Returns the page the owner opens; the answer arrives on a loopback port that is open
    /// only until it does, or five minutes.
    pub fn login(&self) -> Result<String> {
        self.stop_listening();
        let verifier = new_secret()?;
        let state = new_secret()?;
        let url = self.authorize_url(&verifier, &state)?;
        let busy = |_| {
            AppError::new(
                Code::RequiresUserAction,
                "Port 1455 is in use. Finish or close the other ChatGPT sign-in first.",
            )
        };
        let v4 = std::net::TcpListener::bind(("127.0.0.1", 1455)).map_err(busy)?;
        let v6 = std::net::TcpListener::bind(("::1", 1455)).ok();
        let mut listeners = vec![];
        for socket in [Some(v4), v6].into_iter().flatten() {
            socket.set_nonblocking(true).map_err(busy)?;
            listeners.push(TcpListener::from_std(socket).map_err(busy)?);
        }
        let me = self.clone();
        let task = tokio::spawn(async move {
            let _ =
                tokio::time::timeout(LOGIN_WINDOW, me.answer(listeners, &state, &verifier)).await;
        });
        *self.listener.lock().unwrap() = Some(task.abort_handle());
        Ok(url)
    }

    /// Serves the loopback port until the sign-in ends.
    async fn answer(&self, listeners: Vec<TcpListener>, state: &str, verifier: &str) {
        loop {
            let accepted = match listeners.as_slice() {
                [a, b] => tokio::select! { x = a.accept() => x, x = b.accept() => x },
                [a] => a.accept().await,
                _ => return,
            };
            let Ok((mut stream, _)) = accepted else {
                return;
            };
            let mut buffer = vec![0; 8192];
            // Browsers open spare connections and may never use them.
            let wait = Duration::from_secs(2);
            let Ok(Ok(read)) = tokio::time::timeout(wait, stream.read(&mut buffer)).await else {
                continue;
            };
            let head = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let target = head.split_whitespace().nth(1).unwrap_or_default();
            let (status, text, done) = self.callback(target, state, verifier).await;
            let page =
                format!("<!doctype html><meta charset=utf-8><title>Alena</title><p>{text}</p>");
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                page.len()
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
            if done {
                return;
            }
        }
    }

    /// (HTTP status, page text, stop listening).
    async fn callback(
        &self,
        target: &str,
        state: &str,
        verifier: &str,
    ) -> (&'static str, &'static str, bool) {
        let Ok(url) = reqwest::Url::parse(&format!("http://localhost{target}")) else {
            return ("404 Not Found", "Not found.", false);
        };
        if url.path() != "/auth/callback" {
            return ("404 Not Found", "Not found.", false);
        }
        let find = |name: &str| {
            url.query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        // Anyone on this Mac can reach the port: only the state we made may act.
        if find("state").as_deref() != Some(state) {
            return ("400 Bad Request", "This sign-in link is not valid.", false);
        }
        let Some(code) = find("code") else {
            return ("400 Bad Request", "Sign-in was not completed.", true);
        };
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", CLIENT_ID),
            ("code", &code),
            ("code_verifier", verifier),
            ("redirect_uri", REDIRECT),
        ];
        match self.token(&form, None).await {
            Ok(_) => (
                "200 OK",
                "Signed in. You can close this tab and return to Alena.",
                true,
            ),
            Err(_) => ("502 Bad Gateway", "Sign-in failed. Try again.", true),
        }
    }

    async fn token(
        &self,
        form: &[(&str, &str)],
        old: Option<&Tokens>,
    ) -> std::result::Result<Tokens, ProviderError> {
        let failed = |why: &str| ProviderError::Failed(why.to_string());
        let reply = client()?
            .post(format!("{}/oauth/token", self.auth))
            .form(form)
            .send()
            .await
            .map_err(|_| failed("could not reach the ChatGPT sign-in service"))?;
        if !reply.status().is_success() {
            return Err(failed(
                "ChatGPT sign-in was refused. Sign in again in Settings.",
            ));
        }
        let body: Value = reply
            .json()
            .await
            .map_err(|_| failed("unreadable sign-in answer"))?;
        let access = body["access_token"]
            .as_str()
            .ok_or_else(|| failed("sign-in answer has no access token"))?;
        let identity = claims(body["id_token"].as_str().unwrap_or_default());
        let account = identity["https://api.openai.com/auth"]["chatgpt_account_id"]
            .as_str()
            .map(str::to_string)
            .or_else(|| old.map(|o| o.account_id.clone()))
            .ok_or_else(|| failed("this account has no ChatGPT subscription id"))?;
        let tokens = Tokens {
            access: access.to_string(),
            refresh: body["refresh_token"]
                .as_str()
                .map(str::to_string)
                .or_else(|| old.map(|o| o.refresh.clone()))
                .ok_or_else(|| failed("sign-in answer has no refresh token"))?,
            account_id: account,
            email: identity["email"]
                .as_str()
                .map(str::to_string)
                .or_else(|| old.map(|o| o.email.clone()))
                .unwrap_or_else(|| "ChatGPT".into()),
            expires_at: now() + body["expires_in"].as_u64().unwrap_or(3600),
        };
        let _one = self.storing.lock().unwrap();
        // Signed out, or signed in again, while this refresh was on its way: that choice stands.
        if old.is_some_and(|o| self.store.load().is_none_or(|t| t.refresh != o.refresh)) {
            return Err(failed("the sign-in changed meanwhile"));
        }
        self.store
            .save(Some(&tokens))
            .map_err(|e| ProviderError::Failed(e.message))?;
        Ok(tokens)
    }

    async fn tokens(&self) -> std::result::Result<Tokens, ProviderError> {
        let _one = self.refreshing.lock().await;
        let tokens = self
            .store
            .load()
            .ok_or_else(|| ProviderError::Failed("The ChatGPT sign-in could not be read. On the Mac, choose Always Allow when the Keychain asks, or sign in again in Settings.".into()))?;
        if tokens.expires_at > now() + 60 {
            return Ok(tokens);
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT_ID),
            ("refresh_token", tokens.refresh.as_str()),
            ("scope", SCOPE),
        ];
        self.token(&form, Some(&tokens)).await
    }

    /// Proves the sign-in without generating anything.
    pub async fn check(&self, model: String) -> std::result::Result<String, ProviderError> {
        self.tokens().await.map(|_| model)
    }

    pub fn start(&self, prompt: Prompt) -> std::result::Result<Box<dyn Session>, ProviderError> {
        let mut input: Vec<Value> = prompt
            .history
            .iter()
            .map(|(owner, text)| message(*owner, text))
            .collect();
        input.push(message(true, &prompt.user));
        let tools: Vec<Value> = prompt
            .tools
            .into_iter()
            .map(|t| {
                json!({ "type": "function", "name": t.name, "description": t.description,
                        "parameters": t.input_schema, "strict": false })
            })
            .collect();
        let session = new_secret().map_err(|e| ProviderError::Failed(e.message))?;
        let body = json!({
            "model": prompt.model.unwrap_or_else(|| DEFAULT_MODEL.into()),
            "instructions": prompt.system, "input": input, "tools": tools,
            "tool_choice": "auto", "parallel_tool_calls": false, "stream": true, "store": false,
            "reasoning": { "effort": "low", "summary": "auto" },
            "include": ["reasoning.encrypted_content"], "prompt_cache_key": session,
        });
        Ok(Box::new(Turn {
            provider: self.clone(),
            session,
            body,
            on_text: None,
        }))
    }
}

fn message(owner: bool, text: &str) -> Value {
    let (role, kind) = if owner {
        ("user", "input_text")
    } else {
        ("assistant", "output_text")
    };
    json!({ "type": "message", "role": role, "content": [{ "type": kind, "text": text }] })
}

/// The finished output items of one streamed response.
fn items(stream: &str) -> std::result::Result<Vec<Value>, ProviderError> {
    let mut out = vec![];
    for line in stream.lines() {
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let Ok(mut event) = serde_json::from_str::<Value>(data.trim()) else {
            continue;
        };
        match event["type"].as_str() {
            Some("response.output_item.done") => out.push(event["item"].take()),
            Some("response.completed") => return Ok(out),
            Some("response.failed" | "response.incomplete" | "error") => {
                let why = event["response"]["error"]["message"]
                    .as_str()
                    .or(event["message"].as_str())
                    .unwrap_or("the model stopped early");
                return Err(ProviderError::Failed(why.chars().take(300).collect()));
            }
            _ => {}
        }
    }
    Err(ProviderError::Unknown(
        "the reply ended before it was complete".into(),
    ))
}

struct Turn {
    provider: ChatGpt,
    session: String,
    body: Value,
    on_text: Option<Sink>,
}

/// The visible text one line of the event stream adds, if any.
fn delta(line: &[u8]) -> Option<String> {
    let data = line.strip_prefix(b"data:")?;
    let event: Value = serde_json::from_slice(data).ok()?;
    (event["type"] == "response.output_text.delta")
        .then(|| event["delta"].as_str().map(str::to_string))?
}

#[async_trait]
impl Session for Turn {
    fn listen(&mut self, on_text: Sink) {
        self.on_text = Some(on_text);
    }

    async fn step(&mut self, results: Vec<ToolOutput>) -> std::result::Result<Step, ProviderError> {
        let input = self.body["input"]
            .as_array_mut()
            .expect("built as an array");
        for r in results {
            let output = if r.is_error {
                format!("Error: {}", r.content)
            } else {
                r.content
            };
            input
                .push(json!({ "type": "function_call_output", "call_id": r.id, "output": output }));
        }
        let tokens = self.provider.tokens().await?;
        let mut reply = client()?
            .post(format!("{}/responses", self.provider.api))
            .bearer_auth(&tokens.access)
            .header("chatgpt-account-id", &tokens.account_id)
            .header("originator", ORIGINATOR)
            .header("session_id", &self.session)
            .header("accept", "text/event-stream")
            .json(&self.body)
            .send()
            .await
            .map_err(|e| ProviderError::Unknown(format!("no response: {e}")))?;
        let status = reply.status();
        let (mut body, mut read) = (Vec::new(), 0);
        while let Some(chunk) = reply
            .chunk()
            .await
            .map_err(|e| ProviderError::Unknown(format!("no complete response: {e}")))?
        {
            body.extend_from_slice(&chunk);
            while let Some(end) = body[read..].iter().position(|&b| b == b'\n') {
                if let (Some(said), Some(sink)) = (delta(&body[read..read + end]), &self.on_text) {
                    sink(&said);
                }
                read += end + 1;
            }
        }
        let text = String::from_utf8_lossy(&body);
        if !status.is_success() {
            return Err(ProviderError::Failed(refusal(status.as_u16(), &text)));
        }
        let mut output = items(&text)?;
        let mut calls = vec![];
        let mut said = vec![];
        for item in &output {
            match item["type"].as_str() {
                Some("function_call") => calls.push(ToolCall {
                    id: item["call_id"].as_str().unwrap_or_default().into(),
                    name: item["name"].as_str().unwrap_or_default().into(),
                    input: item["arguments"]
                        .as_str()
                        .and_then(|a| serde_json::from_str(a).ok())
                        .unwrap_or_else(|| json!({})),
                }),
                Some("message") => said.extend(
                    item["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|c| c["text"].as_str())
                        .map(str::to_string),
                ),
                _ => {}
            }
        }
        if calls.is_empty() {
            return Ok(Step::Reply(said.join("\n")));
        }
        // Nothing is stored server-side, so server ids must not be sent back.
        for item in &mut output {
            if let Some(o) = item.as_object_mut() {
                o.remove("id");
            }
        }
        self.body["input"]
            .as_array_mut()
            .expect("built as an array")
            .extend(output);
        Ok(Step::Tools(calls))
    }
}

/// What the owner can do about it, then the answer itself in brackets.
fn refusal(status: u16, text: &str) -> String {
    let what = match status {
        401 | 403 => "ChatGPT refused the sign-in. Sign in again in Settings.",
        429 => "Your ChatGPT usage limit is reached. Try again later.",
        // OpenAI retires models of this sign-in without notice.
        _ if text.contains("model_not_found") => {
            "This ChatGPT account cannot use the chosen model. Change the model name in Settings."
        }
        _ => "ChatGPT returned an error.",
    };
    let detail: String = text.chars().take(300).collect();
    format!("{what} ({status} {detail})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Memory(Mutex<Option<Tokens>>);
    impl TokenStore for Memory {
        fn load(&self) -> Option<Tokens> {
            self.0.lock().unwrap().clone()
        }
        fn save(&self, t: Option<&Tokens>) -> Result<()> {
            *self.0.lock().unwrap() = t.cloned();
            Ok(())
        }
    }

    type Seen = Arc<Mutex<Vec<String>>>;

    /// Answers each request with the next reply and keeps what it was asked.
    async fn server(replies: Vec<String>) -> (String, Seen) {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", socket.local_addr().unwrap());
        let seen: Seen = Arc::default();
        let log = seen.clone();
        tokio::spawn(async move {
            for reply in replies {
                let (mut stream, _) = socket.accept().await.unwrap();
                let mut got = Vec::new();
                let mut chunk = [0; 4096];
                loop {
                    let n = stream.read(&mut chunk).await.unwrap();
                    got.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let wanted = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")?
                                .trim()
                                .parse::<usize>()
                                .ok()
                        })
                        .unwrap_or(0);
                    if body.len() >= wanted {
                        break;
                    }
                }
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&got).into_owned());
                let out = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                stream.write_all(out.as_bytes()).await.unwrap();
            }
        });
        (address, seen)
    }

    fn jwt(claims: Value) -> String {
        format!("x.{}.y", URL_SAFE_NO_PAD.encode(claims.to_string()))
    }

    fn signed_in(expires_at: u64) -> Arc<Memory> {
        Arc::new(Memory(Mutex::new(Some(Tokens {
            access: "old-access".into(),
            refresh: "old-refresh".into(),
            account_id: "acc-1".into(),
            email: "o@example.test".into(),
            expires_at,
        }))))
    }

    fn sse(items: &[Value]) -> String {
        let mut out: String = items
            .iter()
            .map(|i| {
                format!(
                    "data: {}\n\n",
                    json!({ "type": "response.output_item.done", "item": i })
                )
            })
            .collect();
        out.push_str("data: {\"type\":\"response.completed\"}\n\n");
        out
    }

    fn prompt() -> Prompt {
        Prompt {
            model: None,
            system: "sys".into(),
            history: vec![],
            user: "hi".into(),
            tools: vec![ToolSpec {
                name: "tasks_list".into(),
                description: "d".into(),
                input_schema: json!({ "type": "object" }),
            }],
        }
    }

    #[tokio::test]
    async fn a_tool_call_goes_back_with_its_result_and_without_server_ids() {
        let call = json!({ "type": "function_call", "id": "fc_1", "call_id": "c1", "name": "tasks_list", "arguments": "{\"view\":\"today\"}" });
        let text =
            json!({ "type": "message", "content": [{ "type": "output_text", "text": "done" }] });
        let (api, seen) = server(vec![sse(&[call]), sse(&[text])]).await;
        let gpt = ChatGpt::new(signed_in(now() + 3600), "http://unused".into(), api);
        let mut turn = gpt.start(prompt()).ok().unwrap();

        let Ok(Step::Tools(calls)) = turn.step(vec![]).await else {
            panic!("expected a tool call")
        };
        assert_eq!(calls[0].input["view"], "today");
        let result = ToolOutput {
            id: "c1".into(),
            content: "[]".into(),
            is_error: false,
        };
        assert!(matches!(turn.step(vec![result]).await, Ok(Step::Reply(t)) if t == "done"));

        let seen = seen.lock().unwrap();
        let first = seen[0].to_ascii_lowercase();
        assert!(
            first.contains("authorization: bearer old-access"),
            "{first}"
        );
        assert!(first.contains("chatgpt-account-id: acc-1"), "{first}");
        assert!(first.contains("originator: codex_cli_rs"), "{first}");
        assert!(seen[1].contains("function_call_output"), "{}", seen[1]);
        assert!(!seen[1].contains("fc_1"), "{}", seen[1]);
    }

    #[tokio::test]
    async fn an_expired_token_is_refreshed_and_kept() {
        let token = json!({ "access_token": "new-access", "expires_in": 3600 }).to_string();
        let (auth, seen) = server(vec![token]).await;
        let store = signed_in(0);
        let gpt = ChatGpt::new(store.clone(), auth, "http://unused".into());
        assert!(gpt.check("m".into()).await.is_ok());
        let kept = store.load().unwrap();
        assert_eq!(kept.access, "new-access");
        assert_eq!(kept.refresh, "old-refresh");
        assert!(seen.lock().unwrap()[0].contains("grant_type=refresh_token"));
    }

    #[tokio::test]
    async fn signing_out_during_a_refresh_stays_signed_out() {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let auth = format!("http://{}", socket.local_addr().unwrap());
        let store = signed_in(0);
        let gpt = ChatGpt::new(store.clone(), auth, "http://unused".into());
        let refresh = tokio::spawn({
            let gpt = gpt.clone();
            async move { gpt.check("m".into()).await }
        });
        let (mut stream, _) = socket.accept().await.unwrap();
        gpt.logout().unwrap();
        let body = json!({ "access_token": "new", "expires_in": 3600 }).to_string();
        let out = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let mut asked = [0; 4096];
        let _ = stream.read(&mut asked).await.unwrap();
        stream.write_all(out.as_bytes()).await.unwrap();
        assert!(refresh.await.unwrap().is_err());
        assert!(store.load().is_none());
    }

    #[tokio::test]
    async fn only_the_callback_with_our_state_signs_in() {
        let id = jwt(json!({ "email": "o@example.test",
            "https://api.openai.com/auth": { "chatgpt_account_id": "acc-9" } }));
        let token =
            json!({ "access_token": "a", "refresh_token": "r", "id_token": id }).to_string();
        let (auth, seen) = server(vec![token]).await;
        let store = Arc::new(Memory::default());
        let gpt = ChatGpt::new(store.clone(), auth, "http://unused".into());

        let forged = gpt
            .callback("/auth/callback?code=x&state=other", "mine", "v")
            .await;
        assert_eq!(forged.0, "400 Bad Request");
        assert!(!forged.2, "a forged callback must not end the sign-in");
        assert!(store.load().is_none());

        let real = gpt
            .callback("/auth/callback?code=x&state=mine", "mine", "v")
            .await;
        assert_eq!(real.0, "200 OK");
        assert_eq!(gpt.account().as_deref(), Some("o@example.test"));
        assert!(seen.lock().unwrap()[0].contains("code_verifier=v"));
    }

    /// Browsers open spare connections and may never use them.
    #[tokio::test]
    async fn a_silent_connection_does_not_block_the_sign_in() {
        let id = jwt(json!({ "email": "o@example.test",
            "https://api.openai.com/auth": { "chatgpt_account_id": "acc-9" } }));
        let token =
            json!({ "access_token": "a", "refresh_token": "r", "id_token": id }).to_string();
        let (auth, _) = server(vec![token]).await;
        let gpt = ChatGpt::new(Arc::<Memory>::default(), auth, "http://unused".into());
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        tokio::spawn(async move { gpt.answer(vec![socket], "mine", "v").await });

        let _silent = tokio::net::TcpStream::connect(address).await.unwrap();
        let mut real = tokio::net::TcpStream::connect(address).await.unwrap();
        real.write_all(b"GET /auth/callback?code=x&state=mine HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut page = String::new();
        tokio::time::timeout(Duration::from_secs(6), real.read_to_string(&mut page))
            .await
            .expect("the silent connection blocked the real one")
            .unwrap();
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    }

    #[test]
    fn a_cut_off_stream_is_unknown_and_the_challenge_is_s256() {
        assert!(matches!(
            items("data: {\"type\":\"response.created\"}\n"),
            Err(ProviderError::Unknown(_))
        ));
        assert_eq!(
            challenge("abc"),
            "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
        );
    }

    #[test]
    fn a_retired_model_is_named_as_the_cause() {
        let body = r#"{"error":{"code":"model_not_found"}}"#;
        assert!(refusal(400, body).starts_with("This ChatGPT account cannot use the chosen model."));
        assert!(refusal(400, "{}").starts_with("ChatGPT returned an error. (400"));
        assert!(refusal(401, "").starts_with("ChatGPT refused the sign-in."));
    }
}
