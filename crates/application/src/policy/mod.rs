//! Deny-by-default authorization (docs/13 §13.1–13.3).
//! AI roles get exactly the intersection of the tool registry and `ai-policy.json`.

use crate::Actor;
use alena_domain::{AppError, Code, Result};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

pub const POLICY_JSON: &str = include_str!("../../../../contracts/ai-policy.json");
pub const REGISTRY_JSON: &str = include_str!("../../../../contracts/tool-registry.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActorKind {
    OwnerUi,
    OwnerCli,
    InternalAssistant,
    ExternalPm,
    AgentBridge,
    ExternalPmBridge,
    /// A paired phone. Made only by the phone gateway.
    PhoneRemote,
}

impl ActorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OwnerUi => "owner_ui",
            Self::OwnerCli => "owner_cli",
            Self::InternalAssistant => "internal_assistant",
            Self::ExternalPm => "external_pm",
            Self::AgentBridge => "agent_bridge",
            Self::ExternalPmBridge => "external_pm_bridge",
            Self::PhoneRemote => "phone_remote",
        }
    }
    pub fn is_owner(self) -> bool {
        matches!(self, Self::OwnerUi | Self::OwnerCli)
    }
    /// A model or an agent, which works through registered tools.
    pub fn is_ai(self) -> bool {
        !self.is_owner() && self != Self::PhoneRemote
    }
}

/// (tool name, service method, role) triples allowed for AI actors.
static AI_ALLOWED: LazyLock<HashSet<(ActorKind, String)>> = LazyLock::new(|| {
    let (Ok(policy), Ok(registry)) = (
        serde_json::from_str::<Value>(POLICY_JSON),
        serde_json::from_str::<Value>(REGISTRY_JSON),
    ) else {
        return HashSet::new(); // fail closed
    };
    let mut out = HashSet::new();
    if policy["policy_version"] != registry["schema_version"] {
        return out; // AI24: mismatched versions expose nothing
    }
    let excluded: Vec<&str> = list(&policy["always_excluded_from_AI"]);
    for kind in [
        ActorKind::InternalAssistant,
        ActorKind::ExternalPm,
        ActorKind::AgentBridge,
        ActorKind::ExternalPmBridge,
    ] {
        let allowed = list(&policy["roles"][kind.as_str()]["allowed_tools"]);
        for tool in registry["tools"].as_array().into_iter().flatten() {
            let (Some(name), Some(method)) =
                (tool["name"].as_str(), tool["service_method"].as_str())
            else {
                continue;
            };
            if allowed.contains(&name)
                && list(&tool["allowed_actor_kinds"]).contains(&kind.as_str())
                && !excluded.contains(&method)
            {
                out.insert((kind, method.to_string()));
            }
        }
    }
    out
});

fn list(v: &Value) -> Vec<&str> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// Reads an enrolled agent may make about its own run, beyond registry tools.
const BRIDGE_EXTRA: &[&str] = &[
    "system.health",
    "runs.get",
    "approvals.get",
    "approvals.consume",
];

/// Owner CLI never gets owner-confirmation methods.
const CLI_DENIED: &[&str] = &[
    "approvals.decide",
    "reviews.submit",
    "runs.dispatch",
    "runtimes.connect",
    "runtimes.disconnect",
    "workspaces.link_runtime",
    "settings.update",
    "backup.restore_confirm",
    "data.delete",
    "security.enroll_owner_key",
    "assistant.message",
    "agents.screen",
    "runtimes.open_project",
    "brainstorm.send",
    "chat.list",
    "chat.trust",
    "chat.start",
    "chat.get",
    "chat.send",
    "chat.answer",
    "chat.stop",
    "chat.delete",
    "chat.changes",
    "assistant.check",
    "grants.renew",
    "grants.remove_inactive",
    "automation.enable",
    "sync.configure",
    "mcp.apply",
    "phone.pair_start",
    "phone.revoke",
    "tools_data.save",
    "tools_data.delete",
    "secrets.set",
    "secrets.delete",
    "secrets.login",
    "secrets.logout",
    "automation.save",
    "automation.delete",
    "backup.export_encrypted",
    "backup.import_encrypted",
    "sync.push",
    "sync.pull",
    "update.check",
    "attachments.add",
    "workspaces.unlink_runtime",
    "runs.enroll",
    "runs.reconcile",
    "grants.create",
    "voice.capabilities",
    "voice.settings.get",
    "voice.settings.update",
    "voice.models.list",
    "voice.models.prepare",
    "voice.models.cancel",
    "voice.models.remove",
    "voice.speak",
    "voice.synthesize",
    "voice.cancel",
    "voice.warm",
];

pub fn authorize(actor: &Actor, method: &str) -> Result<()> {
    let ok = match actor.kind {
        // Bridge-only writes are never performed under an owner identity.
        ActorKind::OwnerUi => !matches!(
            method,
            "runs.report" | "approvals.request" | "approvals.consume" | "assistant.reply"
        ),
        ActorKind::OwnerCli => {
            !CLI_DENIED.contains(&method)
                && !matches!(
                    method,
                    "runs.report" | "approvals.request" | "approvals.consume" | "assistant.reply"
                )
        }
        ActorKind::PhoneRemote => !method.starts_with("phone.") && crate::phone::allows(method),
        kind => {
            AI_ALLOWED.contains(&(kind, method.to_string()))
                || (kind == ActorKind::AgentBridge && BRIDGE_EXTRA.contains(&method))
        }
    };
    if ok {
        Ok(())
    } else {
        Err(AppError::new(
            Code::Forbidden,
            format!("{} may not call {method}", actor.kind.as_str()),
        ))
    }
}
