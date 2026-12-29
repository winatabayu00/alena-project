//! The phone gateway (ADR-016): pairing, signed requests and the short list of things a paired
//! phone may do. This is the only place a `PhoneRemote` actor is made.

use crate::sql::{all, exec, opt, Get};
use crate::{new_id, params, policy::ActorKind, Actor, App};
use alena_domain::{self as domain, fmt_instant, redact, AppError, Code, Result};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

pub const PORT: u16 = 47821;
/// How far a request's clock may differ, and therefore how long a nonce is remembered.
const WINDOW: i64 = 120;
const PAIR_FOR: Duration = Duration::from_secs(300);
const PAIR_TRIES: u32 = 5;

/// What a phone may call, with every parameter it may send.
const ALLOWED: &[(&str, &[&str])] = &[
    ("workspaces.list", &[]),
    (
        "tasks.list",
        &[
            "view",
            "workspace_id",
            "due_from",
            "due_to",
            "timezone",
            "cursor",
            "limit",
        ],
    ),
    ("tasks.get", &["task_id"]),
    (
        "tasks.create",
        &[
            "workspace_id",
            "title",
            "description",
            "plan_date",
            "due_date",
        ],
    ),
    ("tasks.complete", &["task_id", "expected_version"]),
    (
        "subtasks.set_checked",
        &["subtask_id", "checked", "expected_version"],
    ),
    ("schedule.list", &["workspace_id", "from", "to"]),
    ("reports.daily", &["workspace_id", "local_date", "timezone"]),
    (
        "assistant.message",
        &[
            "workspace_id",
            "conversation_id",
            "message",
            "include_today",
        ],
    ),
    ("phone.reply", &["message_id"]),
];

pub fn allows(method: &str) -> bool {
    ALLOWED.iter().any(|(m, _)| *m == method)
}

/// Tailscale gives each machine an address in 100.64.0.0/10 on a `utun` interface.
pub fn tailnet(interface: &str, ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    interface.starts_with("utun") && a == 100 && (64..128).contains(&b)
}

/// The addresses the listener may use. Never `0.0.0.0`, never a LAN address.
pub fn addresses() -> Vec<Ipv4Addr> {
    let mut out = vec![];
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs fills a list that stays valid until freeifaddrs below; every pointer is
    // checked for null and the address is read as IPv4 only when its family says so.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut at = list;
        while let Some(i) = at.as_ref() {
            at = i.ifa_next;
            if i.ifa_addr.is_null() || i32::from((*i.ifa_addr).sa_family) != libc::AF_INET {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy();
            let raw = (*i.ifa_addr.cast::<libc::sockaddr_in>()).sin_addr.s_addr;
            let ip = Ipv4Addr::from(u32::from_be(raw));
            if i.ifa_flags & libc::IFF_UP as u32 != 0 && tailnet(&name, ip) {
                out.push(ip);
            }
        }
        libc::freeifaddrs(list);
    }
    out
}

/// Kept in memory only: a restart ends pairing, and requests older than it are refused.
pub(crate) struct Phone {
    started: i64,
    pairing: Option<(String, Instant, u32)>,
    seen: HashMap<String, i64>,
}

impl Default for Phone {
    fn default() -> Self {
        Phone {
            started: Utc::now().timestamp(),
            pairing: None,
            seen: HashMap::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    pair: String,
    public_key: String,
    name: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    device: String,
    ts: i64,
    nonce: String,
    method: String,
    /// The parameters as the exact text that was signed.
    params: String,
    signature: String,
}

fn refused() -> AppError {
    AppError::new(Code::AuthRequired, "not paired")
}

impl App {
    pub async fn phone_enabled(&self) -> bool {
        self.query("SELECT value_json FROM settings WHERE key='phone'", &[])
            .await
            .ok()
            .and_then(|rows| rows.first().map(|r| r["value"]["enabled"] == json!(true)))
            .unwrap_or(false)
    }

    /// The owner's side: what is paired, a new pairing code, and revoking.
    pub(crate) async fn phone_admin(&self, actor: &Actor, method: &str, p: Value) -> Result<Value> {
        match method {
            "phone.status" => {
                let devices = self
                    .query("SELECT id, name, created_at, last_seen_at FROM phone_devices WHERE revoked_at IS NULL ORDER BY created_at", &[])
                    .await?;
                let repo = self
                    .query("SELECT value_json FROM settings WHERE key='phone'", &[])
                    .await?
                    .first()
                    .is_some_and(|r| r["value"]["repo"] == json!(true));
                Ok(json!({
                    "enabled": self.phone_enabled().await, "repo": repo, "port": PORT,
                    "addresses": addresses(), "devices": devices,
                }))
            }
            "phone.pair_start" => {
                if !self.phone_enabled().await {
                    return Err(AppError::new(
                        Code::RequiresUserAction,
                        "Turn phone access on first",
                    ));
                }
                let host = addresses().first().copied().ok_or_else(|| {
                    AppError::new(
                        Code::RequiresUserAction,
                        "Tailscale is not connected on this Mac",
                    )
                })?;
                let code = crate::auth::new_secret()?;
                self.phone_pairing(code.clone())?;
                Ok(
                    json!({ "code": code, "host": host, "port": PORT, "seconds": PAIR_FOR.as_secs() }),
                )
            }
            "phone.revoke" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Id {
                    id: String,
                }
                let p: Id = params(p)?;
                let mut tx = self.begin(actor).await?;
                let now = json!(fmt_instant(Utc::now()));
                let changed = exec(
                    tx.ctx().tx,
                    "UPDATE phone_devices SET revoked_at=? WHERE id=? AND revoked_at IS NULL",
                    &[now, json!(p.id)],
                )
                .await?;
                if changed == 0 {
                    return Err(AppError::new(Code::NotFound, "no such device"));
                }
                tx.ctx()
                    .emit(
                        "phone.changed",
                        "phone_device",
                        &p.id,
                        0,
                        None,
                        json!({ "revoked": true }),
                    )
                    .await?;
                tx.commit().await?;
                Ok(json!({ "revoked": true }))
            }
            _ => Err(AppError::new(
                Code::UnsupportedCapability,
                format!("unknown method {method}"),
            )),
        }
    }

    /// Opens a pairing window. The code is shown to the owner and works once.
    pub fn phone_pairing(&self, code: String) -> Result<()> {
        let mut phone = self.phone.lock().map_err(|_| refused())?;
        phone.pairing = Some((code, Instant::now() + PAIR_FOR, 0));
        Ok(())
    }

    /// One request from the network. Nothing in it is trusted before its signature.
    pub async fn phone_request(&self, frame: &str) -> Result<Value> {
        if !self.phone_enabled().await {
            return Err(refused());
        }
        let value: Value =
            serde_json::from_str(frame).map_err(|_| AppError::bad("invalid request"))?;
        if value.get("pair").is_some() {
            return self.phone_pair(params(value)?).await;
        }
        let r: Signed = params(value)?;
        let rows = self
            .query(
                "SELECT public_key FROM phone_devices WHERE id=? AND revoked_at IS NULL",
                &[json!(r.device)],
            )
            .await?;
        let key = rows
            .first()
            .ok_or_else(refused)?
            .s("public_key")
            .to_string();
        let message = format!(
            "alena-phone-v1\n{}\n{}\n{}\n{}\n{}",
            r.device, r.ts, r.nonce, r.method, r.params
        );
        if !crate::approvals::verify(&key, &message, &r.signature) {
            return Err(refused());
        }
        {
            let mut phone = self.phone.lock().map_err(|_| refused())?;
            let now = Utc::now().timestamp();
            phone.seen.retain(|_, ts| now - *ts <= WINDOW);
            let fresh = (now - r.ts).abs() <= WINDOW && r.ts >= phone.started - 5;
            if !fresh
                || !(16..=64).contains(&r.nonce.len())
                || phone.seen.insert(r.nonce.clone(), r.ts).is_some()
            {
                return Err(AppError::new(
                    Code::AuthRequired,
                    "request expired or repeated",
                ));
            }
        }
        let out = self
            .phone_call(&r.device, &r.nonce, &r.method, &r.params)
            .await?;
        let _guard = self.write.lock().await;
        let db = self.db.read().await;
        let mut c = db.pool.acquire().await.map_err(alena_storage::db_err)?;
        exec(
            &mut c,
            "UPDATE phone_devices SET last_seen_at=? WHERE id=?",
            &[json!(fmt_instant(Utc::now())), json!(r.device)],
        )
        .await?;
        Ok(out)
    }

    async fn phone_pair(&self, p: Pair) -> Result<Value> {
        {
            let mut phone = self.phone.lock().map_err(|_| refused())?;
            let Some((code, until, tries)) = phone.pairing.as_mut() else {
                return Err(refused());
            };
            if Instant::now() > *until || *tries >= PAIR_TRIES {
                phone.pairing = None;
                return Err(refused());
            }
            *tries += 1;
            // Digests, so that comparing does not reveal how much of a guess was right.
            if crate::digest(code) != crate::digest(&p.pair) {
                return Err(refused());
            }
            // The phone proves it holds the private half of the key it offers.
            if !crate::approvals::verify(
                &p.public_key,
                &format!("alena-pair-v1\n{}\n{}", p.pair, p.public_key),
                &p.signature,
            ) {
                return Err(refused());
            }
            phone.pairing = None;
        }
        let name = domain::text("name", &p.name, 80)?;
        let id = new_id();
        let actor = Actor::owner(ActorKind::OwnerUi);
        let mut tx = self.begin(&actor).await?;
        let now = json!(fmt_instant(Utc::now()));
        exec(
            tx.ctx().tx,
            "INSERT INTO phone_devices(id,name,public_key,created_at) VALUES(?,?,?,?)",
            &[json!(id), json!(name), json!(p.public_key), now],
        )
        .await?;
        tx.ctx()
            .emit(
                "phone.changed",
                "phone_device",
                &id,
                1,
                None,
                json!({ "paired": true }),
            )
            .await?;
        tx.commit().await?;
        Ok(json!({ "device": id }))
    }

    async fn phone_call(
        &self,
        device: &str,
        nonce: &str,
        method: &str,
        text: &str,
    ) -> Result<Value> {
        let allowed = ALLOWED
            .iter()
            .find(|(m, _)| *m == method)
            .ok_or_else(|| AppError::forbidden("not available on the phone"))?;
        let mut p: Value = serde_json::from_str(text).map_err(|_| AppError::bad("params"))?;
        let given = p.as_object_mut().ok_or_else(|| AppError::bad("params"))?;
        if given.keys().any(|k| !allowed.1.contains(&k.as_str())) {
            return Err(AppError::forbidden("parameter not available on the phone"));
        }
        let text_of = |key: &str| p[key].as_str().unwrap_or_default().to_string();
        match method {
            "phone.reply" => return self.phone_reply(device, &text_of("message_id")).await,
            "subtasks.set_checked" => {
                let manual = self
                    .query("SELECT 1 AS n FROM subtasks s JOIN tasks t ON t.id=s.task_id WHERE s.id=? AND t.kind='manual'", &[json!(text_of("subtask_id"))])
                    .await?;
                if manual.is_empty() {
                    return Err(AppError::forbidden(
                        "only steps of your own tasks can be ticked here",
                    ));
                }
            }
            // A phone never reads a conversation it did not start: those may quote repository files.
            "assistant.message" if p.get("conversation_id").is_some() => {
                let mine = self
                    .query("SELECT phone_device FROM messages WHERE conversation_id=? ORDER BY created_at, rowid LIMIT 1", &[json!(text_of("conversation_id"))])
                    .await?;
                if mine.first().and_then(|r| r.so("phone_device")) != Some(device) {
                    return Err(AppError::forbidden(
                        "that conversation was not started on this phone",
                    ));
                }
            }
            _ => {}
        }
        if method == "tasks.create" {
            p["kind"] = json!("manual");
        }
        let mut actor = Actor::owner(ActorKind::PhoneRemote);
        actor.id = format!("phone:{device}");
        if !matches!(
            method,
            "workspaces.list" | "tasks.list" | "tasks.get" | "schedule.list" | "reports.daily"
        ) {
            p["idempotency_key"] = json!(format!("phone-{nonce}"));
        }
        Box::pin(self.execute(&actor, method, p)).await
    }

    /// The answer to a message of this phone, also while it is being written, with the pieces to read
    /// aloud.
    async fn phone_reply(&self, device: &str, message_id: &str) -> Result<Value> {
        let config = self.voice_config(&Actor::owner(ActorKind::OwnerUi)).await?;
        // Taken before the reply is looked up: it is removed only once the reply is stored.
        let partial = self.partials.get(message_id);
        let db = self.db.read().await;
        let mut tx = db.pool.begin().await.map_err(alena_storage::db_err)?;
        let sent = opt(
            &mut tx,
            "SELECT m.status, m.conversation_id, json_extract(m.steps_json,'$[#-1].tool') AS tool, \
             json_extract(m.steps_json,'$[#-1].target') AS target, (SELECT json_extract(j.outcome_json,'$.detail') FROM jobs j \
             WHERE j.message_id=m.id AND j.state IN ('failed','unknown') ORDER BY j.updated_at DESC LIMIT 1) AS error \
             FROM messages m WHERE m.id=? AND m.phone_device=?",
            &[json!(message_id), json!(device)],
        )
        .await?
        .ok_or_else(|| AppError::not_found("message"))?;
        let replies = all(
            &mut tx,
            "SELECT content FROM messages WHERE reply_to_id=? ORDER BY created_at, rowid",
            &[json!(message_id)],
        )
        .await?;
        let reply = replies.first().map(|r| r.s("content"));
        let written = match reply {
            Some(_) => None,
            None => partial.as_deref().or(Some("")),
        };
        let mut out = crate::voice::spoken(&config, written, reply.unwrap_or_default());
        out["status"] = sent["status"].clone();
        out["conversation_id"] = sent["conversation_id"].clone();
        out["reply"] = json!(reply);
        // The sentence for the owner; the raw answer of the provider in brackets stays on the Mac.
        out["error"] = json!(sent
            .so("error")
            .map(|e| redact(e.split(" (").next().unwrap_or_default())));
        // What the assistant is doing now, so that waiting is not silence.
        out["step"] = match sent.so("tool") {
            Some(tool) => json!({ "tool": tool, "target": sent.so("target").unwrap_or_default() }),
            None => Value::Null,
        };
        out["partial"] = json!(partial.filter(|_| reply.is_none()));
        Ok(out)
    }
}
