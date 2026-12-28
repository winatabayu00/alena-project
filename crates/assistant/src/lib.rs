//! Claude provider on the official Anthropic SDK, and its Keychain-held API key.

mod brainstorm;
mod chat;
mod chatgpt;
pub use brainstorm::ClaudeCli;
pub use chat::ClaudeChat;
use chatgpt::ChatGpt;

use alena_application::provider::*;
use alena_domain::{AppError, Code, Result};
use anthropic::types::beta::messages::{
    BetaContentBlock, BetaContentBlockDelta, BetaMessageParam, BetaMessageStreamEvent,
    BetaStopReason, BetaTool, BetaToolInputSchema, BetaToolResultBlockParam, MessageCreateParams,
};
use anthropic::{CallError, Client, ClientBuilder};
use async_trait::async_trait;
use std::time::Duration;

/// Overridable through the `assistant_provider` setting.
const DEFAULT_MODEL: &str = "claude-opus-5-6";
/// shortcut: a reply longer than this is cut off and says so.
const MAX_TOKENS: i64 = 8000;

#[cfg(target_os = "macos")]
mod keychain {
    use super::*;
    use security_framework::passwords::*;
    const SERVICE: &str = "app.alena.anthropic";
    const ACCOUNT: &str = "api-key";

    pub fn get() -> Option<String> {
        String::from_utf8(get_generic_password(SERVICE, ACCOUNT).ok()?).ok()
    }

    pub fn set(key: Option<&str>) -> Result<()> {
        let failed = |_| AppError::new(Code::InternalError, "Keychain refused the change");
        match key {
            Some(k) => set_generic_password(SERVICE, ACCOUNT, k.as_bytes()).map_err(failed),
            None if get().is_some() => delete_generic_password(SERVICE, ACCOUNT).map_err(failed),
            None => Ok(()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod keychain {
    use super::*;
    pub fn get() -> Option<String> {
        None
    }
    pub fn set(_: Option<&str>) -> Result<()> {
        Err(AppError::new(
            Code::UnsupportedCapability,
            "Keychain needs macOS",
        ))
    }
}

/// Claude through the API, or ChatGPT through the owner's subscription. The model name
/// decides; one never answers for the other.
#[derive(Default)]
pub struct Models {
    claude: Claude,
    chatgpt: ChatGpt,
}

fn is_gpt(model: Option<&str>) -> bool {
    model.is_some_and(|m| m.starts_with("gpt-"))
}

impl AssistantProvider for Models {
    fn start(&self, prompt: Prompt) -> std::result::Result<Box<dyn Session>, ProviderError> {
        if is_gpt(prompt.model.as_deref()) {
            self.chatgpt.start(prompt)
        } else {
            self.claude.start(prompt)
        }
    }
    fn check(&self, model: Option<String>) -> Check<'_> {
        match model {
            Some(m) if is_gpt(Some(&m)) => Box::pin(self.chatgpt.check(m)),
            other => self.claude.check(other),
        }
    }
    fn set_key(&self, key: Option<&str>) -> Result<()> {
        self.claude.set_key(key)
    }
    fn credential_source(&self) -> &'static str {
        self.claude.credential_source()
    }
    fn vendor(&self, model: Option<&str>) -> &'static str {
        if is_gpt(model) {
            "OpenAI"
        } else {
            "Anthropic"
        }
    }
    fn login(&self) -> Result<String> {
        self.chatgpt.login()
    }
    fn logout(&self) -> Result<()> {
        self.chatgpt.logout()
    }
    fn account(&self) -> Option<String> {
        self.chatgpt.account()
    }
}

#[derive(Default)]
pub struct Claude;

impl Claude {
    fn client(&self) -> std::result::Result<Client, ProviderError> {
        let builder = match keychain::get() {
            Some(key) => Client::builder().api_key(key),
            // ANTHROPIC_API_KEY or an `ant auth login` profile.
            None => ClientBuilder::from_env(),
        };
        builder
            // A retry could bill twice for an outcome we did not see.
            .max_retries(0)
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|_| ProviderError::Failed("no usable Anthropic credential".into()))
    }
}

impl AssistantProvider for Claude {
    fn start(&self, prompt: Prompt) -> std::result::Result<Box<dyn Session>, ProviderError> {
        let client = self.client()?;
        let mut messages: Vec<BetaMessageParam> = prompt
            .history
            .iter()
            .skip_while(|(owner, _)| !owner)
            .map(|(owner, text)| {
                if *owner {
                    BetaMessageParam::user(text.as_str())
                } else {
                    BetaMessageParam::assistant(text.as_str())
                }
            })
            .collect();
        messages.push(BetaMessageParam::user(prompt.user.as_str()));
        let model = prompt.model.unwrap_or_else(|| DEFAULT_MODEL.into());
        let mut params = request(model.clone(), messages, prompt.system);
        for tool in prompt.tools {
            let schema = BetaToolInputSchema::try_from(tool.input_schema)
                .map_err(|_| ProviderError::Failed(format!("bad schema for {}", tool.name)))?;
            params =
                params.add_tool(BetaTool::new(tool.name, schema).description(tool.description));
        }
        Ok(Box::new(Chat {
            client,
            params,
            model,
            on_text: None,
        }))
    }

    fn check(&self, model: Option<String>) -> Check<'_> {
        Box::pin(async move {
            let model = model.unwrap_or_else(|| DEFAULT_MODEL.into());
            match self.client()?.models().retrieve(model.as_str()).await {
                Ok(found) => Ok(found.id),
                Err(CallError::Api(e)) => Err(ProviderError::Failed(explain(
                    e.status().as_u16(),
                    &model,
                    &e.to_string(),
                ))),
                Err(e) => Err(ProviderError::Failed(format!(
                    "could not reach Anthropic: {e}"
                ))),
            }
        })
    }

    fn set_key(&self, key: Option<&str>) -> Result<()> {
        keychain::set(key)
    }

    fn credential_source(&self) -> &'static str {
        if keychain::get().is_some() {
            "keychain"
        } else if std::env::var_os("ANTHROPIC_API_KEY").is_some() {
            "environment"
        } else {
            "cli_profile_if_signed_in"
        }
    }
}

/// Only the model the owner chose. No `fallbacks`: another model answering would be a silent
/// substitution (contracts/ai-policy.json `fallback_provider`).
fn request(model: String, messages: Vec<BetaMessageParam>, system: String) -> MessageCreateParams {
    MessageCreateParams::new(model, messages, MAX_TOKENS).system(system)
}

/// What the owner can do about it.
fn explain(status: u16, model: &str, detail: &str) -> String {
    let what = match status {
        401 | 403 => "Anthropic refused the credential. Check the API key in Settings.".into(),
        404 => format!("The model {model} is not available. Choose another in Settings."),
        429 => format!("{model} is rate limited. Try again later or choose another model."),
        529 => format!("{model} is overloaded. Try again later or choose another model."),
        _ => "The provider returned an error.".to_string(),
    };
    let detail: String = detail.chars().take(300).collect();
    format!("{what} ({detail})")
}

struct Chat {
    client: Client,
    params: MessageCreateParams,
    model: String,
    on_text: Option<Sink>,
}

#[async_trait]
impl Session for Chat {
    fn listen(&mut self, on_text: Sink) {
        self.on_text = Some(on_text);
    }

    async fn step(&mut self, results: Vec<ToolOutput>) -> std::result::Result<Step, ProviderError> {
        if !results.is_empty() {
            let blocks: Vec<BetaToolResultBlockParam> = results
                .into_iter()
                .map(|r| {
                    BetaToolResultBlockParam::new(r.id)
                        .content(r.content)
                        .is_error(r.is_error)
                })
                .collect();
            self.params = self
                .params
                .clone()
                .add_message(BetaMessageParam::user(blocks));
        }
        let mut stream = self
            .client
            .beta()
            .messages()
            .create_stream(&self.params)
            .accumulate()
            .await
            .map_err(|e| match e {
                CallError::Api(e) => {
                    ProviderError::Failed(explain(e.status().as_u16(), &self.model, &e.to_string()))
                }
                CallError::Request(e) => ProviderError::Failed(format!("request rejected: {e}")),
                other => ProviderError::Unknown(format!("no complete response: {other}")),
            })?;
        let broken = |e| ProviderError::Unknown(format!("no complete response: {e}"));
        while let Some(event) = stream.try_next().await.map_err(broken)? {
            if let (BetaMessageStreamEvent::ContentBlockDelta(e), Some(sink)) =
                (event, &self.on_text)
            {
                if let BetaContentBlockDelta::Text(t) = e.delta {
                    sink(&t.text);
                }
            }
        }
        let mut reply = stream.final_message().await.map_err(broken)?;
        reply
            .content
            .retain(|b| !matches!(b, BetaContentBlock::Text(t) if t.text.is_empty()));
        let text: String = reply
            .content
            .iter()
            .filter_map(|b| match b {
                BetaContentBlock::Text(t) => Some(t.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        match reply.stop_reason {
            Some(BetaStopReason::ToolUse) => {
                let calls = reply
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        BetaContentBlock::ToolUse(t) => Some(ToolCall {
                            id: t.id.clone(),
                            name: t.name.clone(),
                            input: t.input.clone(),
                        }),
                        _ => None,
                    })
                    .collect();
                self.params = self.params.clone().add_message(reply);
                Ok(Step::Tools(calls))
            }
            Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => Ok(Step::Reply(text)),
            Some(BetaStopReason::Refusal) => Err(ProviderError::Failed(
                "the model declined this request".into(),
            )),
            Some(BetaStopReason::MaxTokens) => {
                Ok(Step::Reply(format!("{text}\n\n[reply cut off]")))
            }
            other => Err(ProviderError::Failed(format!("model stopped: {other:?}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_names_one_model_and_no_fallback() {
        let params = request(
            "claude-opus-5-6".into(),
            vec![BetaMessageParam::user("hi")],
            "s".into(),
        );
        let body = serde_json::to_value(&params).unwrap();
        assert_eq!(body["model"], "claude-opus-5-6", "{body}");
        assert!(body.get("fallbacks").is_none(), "{body}");
        assert!(!format!("{params:?}").contains("server-side-fallback"));
    }

    #[test]
    fn errors_say_what_the_owner_can_do() {
        assert!(explain(404, "m-1", "x").contains("m-1 is not available"));
        assert!(explain(429, "m-1", "x").contains("rate limited"));
        assert!(explain(401, "m-1", "x").contains("API key"));
    }
}
