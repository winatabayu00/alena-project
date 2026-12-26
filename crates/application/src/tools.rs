//! Tool registry (docs/05 §5.4). AI actors go through the same services as the UI,
//! with inputs validated and outputs projected by the registry schemas.

use crate::policy::{self, ActorKind, REGISTRY_JSON};
use crate::{Actor, App};
use alena_domain::{AppError, Code, Result};
use serde_json::{json, Value};
use std::sync::LazyLock;

static REGISTRY: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(REGISTRY_JSON).unwrap_or_default());

pub fn by_method(method: &str) -> Option<&'static Value> {
    REGISTRY["tools"]
        .as_array()?
        .iter()
        .find(|t| t["service_method"] == method)
}

fn by_name(name: &str) -> Option<&'static Value> {
    REGISTRY["tools"]
        .as_array()?
        .iter()
        .find(|t| t["name"] == name)
}

/// Only the tools this actor may actually call.
pub fn list_for(actor: &Actor) -> Vec<Value> {
    REGISTRY["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["service_method"].as_str().is_some_and(|m| policy::authorize(actor, m).is_ok()))
        .map(|t| {
            json!({
                "name": t["name"], "version": t["version"], "description": t["description"],
                "input_schema": t["input_schema"], "output_schema": t["output_schema"], "risk": t["risk"],
            })
        })
        .collect()
}

pub fn validate(method: &str, params: &Value) -> Result<()> {
    let tool = by_method(method)
        .ok_or_else(|| AppError::new(Code::UnsupportedCapability, "not a registered tool"))?;
    let validator = jsonschema::validator_for(&tool["input_schema"])
        .map_err(|_| AppError::new(Code::InternalError, "invalid tool schema"))?;
    validator
        .validate(params)
        .map_err(|e| AppError::bad(format!("tool input rejected at {}", e.instance_path())))
}

/// Drop every field the schema does not declare.
fn project(schema: &Value, value: Value) -> Value {
    match (
        schema.get("properties").and_then(Value::as_object),
        schema.get("items"),
        value,
    ) {
        (Some(props), _, Value::Object(o)) => Value::Object(
            o.into_iter()
                .filter_map(|(k, v)| props.get(&k).map(|s| (k, project(s, v))))
                .collect(),
        ),
        (_, Some(items), Value::Array(a)) => {
            Value::Array(a.into_iter().map(|v| project(items, v)).collect())
        }
        (_, _, v) => v,
    }
}

pub fn shape(method: &str, out: Value) -> Value {
    match by_method(method) {
        Some(tool) => project(&tool["output_schema"], out),
        None => out,
    }
}

impl App {
    /// `tools.call {name, arguments}` used by MCP and the internal assistant.
    pub(crate) async fn call_tool(&self, actor: &Actor, params: Value) -> Result<Value> {
        let name = params["name"].as_str().unwrap_or_default();
        let method = by_name(name)
            .and_then(|t| t["service_method"].as_str())
            .ok_or_else(|| AppError::forbidden("unregistered tool"))?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let out = Box::pin(self.execute(actor, method, args.clone())).await;
        if actor.kind != ActorKind::OwnerUi && actor.kind != ActorKind::OwnerCli {
            self.audit_tool(actor, name, &args, &out).await?;
        }
        out
    }

    async fn audit_tool(
        &self,
        actor: &Actor,
        name: &str,
        args: &Value,
        out: &Result<Value>,
    ) -> Result<()> {
        let (outcome, code, seq) = match out {
            Ok(v) => ("succeeded", None, v["event_seq"].as_i64()),
            Err(e) if e.code == Code::Forbidden => ("denied", Some(e.code.as_str()), None),
            Err(e) if e.code == Code::RequiresUserAction => {
                ("needs_owner", Some(e.code.as_str()), None)
            }
            Err(e) => ("failed", Some(e.code.as_str()), None),
        };
        let scope = crate::digest(&format!("{:?}{:?}", actor.workspaces, actor.run_id));
        let mut tx = self.begin(actor).await?;
        let ctx = tx.ctx();
        crate::sql::exec(
            ctx.tx,
            "INSERT INTO tool_invocations VALUES(?,?,?,?,?,?,?,?,?,?)",
            &[
                json!(crate::new_id()),
                json!(actor.conversation_id),
                json!(name),
                json!(actor.id),
                json!(scope),
                json!(crate::digest(&args.to_string())),
                json!(outcome),
                json!(code),
                json!(seq),
                ctx.stamp(),
            ],
        )
        .await?;
        tx.commit().await
    }
}
