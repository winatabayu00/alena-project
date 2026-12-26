//! Claude provider on the official Anthropic SDK, and its Keychain-held API key.

mod brainstorm;
pub use brainstorm::ClaudeCli;

use alena_application::provider::*;
use alena_domain::{AppError, Code, Result};
use anthropic::types::beta::messages::{
    BetaContentBlock, BetaFallbacksParam, BetaMessageParam, BetaStopReason, BetaTool,
    BetaToolInputSchema, BetaToolResultBlockParam, MessageCreateParams,
};
use anthropic::{CallError, Client, ClientBuilder};
use async_trait::async_trait;
use std::time::Duration;

/// Overridable through the `assistant_provider` setting.
const DEFAULT_MODEL: &str = "claude-opus-5-6";
/// shortcut: non-streaming keeps replies well inside the 120 s limit; stream if answers get longer.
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
        let mut params = MessageCreateParams::new(model, messages, MAX_TOKENS)
            .system(prompt.system)
            .add_beta("server-side-fallback-2026-07-01")
            .fallbacks(BetaFallbacksParam::Default);
        for tool in prompt.tools {
            let schema = BetaToolInputSchema::try_from(tool.input_schema)
                .map_err(|_| ProviderError::Failed(format!("bad schema for {}", tool.name)))?;
            params =
                params.add_tool(BetaTool::new(tool.name, schema).description(tool.description));
        }
        Ok(Box::new(Chat { client, params }))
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

struct Chat {
    client: Client,
    params: MessageCreateParams,
}

#[async_trait]
impl Session for Chat {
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
        let mut reply = self
            .client
            .beta()
            .messages()
            .create(&self.params)
            .await
            .map_err(|e| match e {
                CallError::Api(e) => ProviderError::Failed(format!("provider error: {e}")),
                CallError::Request(e) => ProviderError::Failed(format!("request rejected: {e}")),
                other => ProviderError::Unknown(format!("no complete response: {other}")),
            })?;
        // Calls made before a fallback block came from the model that refused: never run them.
        if let Some(at) = reply.content.iter().position(|b| b.kind() == "fallback") {
            let mut index = 0;
            reply.content.retain(|b| {
                let keep = index >= at || !matches!(b.kind(), "thinking" | "tool_use");
                index += 1;
                keep
            });
        }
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
