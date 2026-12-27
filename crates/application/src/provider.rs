//! Model provider port. The adapter owns the wire-level conversation so blocks are replayed unchanged.

use async_trait::async_trait;
use serde_json::Value;

pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

pub struct Prompt {
    pub model: Option<String>,
    pub system: String,
    /// Prior turns, oldest first: (from_owner, text).
    pub history: Vec<(bool, String)>,
    pub user: String,
    pub tools: Vec<ToolSpec>,
}

pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub input: Value,
}

pub struct ToolOutput {
    pub id: String,
    pub content: String,
    pub is_error: bool,
}

pub enum Step {
    Reply(String),
    Tools(Vec<ToolCall>),
}

pub enum ProviderError {
    /// Nothing was sent or the provider refused: safe to report as failed.
    Failed(String),
    /// The request may have been processed (and billed). Never retried automatically.
    Unknown(String),
}

/// Receives the visible text of a reply as it arrives.
pub type Sink = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

#[async_trait]
pub trait Session: Send {
    /// An adapter that cannot stream ignores this; the finished reply is all there is.
    fn listen(&mut self, _on_text: Sink) {}
    async fn step(&mut self, results: Vec<ToolOutput>) -> Result<Step, ProviderError>;
}

/// The model that answered a connectivity check.
pub type Check<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, ProviderError>> + Send + 'a>>;

pub trait AssistantProvider: Send + Sync {
    /// Look the model up: proves the credential and the model name without generating anything.
    fn check(&self, model: Option<String>) -> Check<'_>;
    fn start(&self, prompt: Prompt) -> Result<Box<dyn Session>, ProviderError>;
    /// Store or remove the API key in the OS secret store.
    fn set_key(&self, key: Option<&str>) -> alena_domain::Result<()>;
    fn credential_source(&self) -> &'static str;
    /// The company that receives messages for this model.
    fn vendor(&self, _model: Option<&str>) -> &'static str {
        "Anthropic"
    }
    /// Browser sign-in for a subscription account: returns the page the owner opens.
    fn login(&self) -> alena_domain::Result<String> {
        Err(alena_domain::AppError::new(
            alena_domain::Code::UnsupportedCapability,
            "sign-in is not available",
        ))
    }
    fn logout(&self) -> alena_domain::Result<()> {
        Ok(())
    }
    /// Who is signed in, if anyone.
    fn account(&self) -> Option<String> {
        None
    }
}
