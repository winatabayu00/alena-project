//! Pure domain rules: stable errors, enums, state machines and validation (docs/04).

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub type Result<T> = std::result::Result<T, AppError>;

/// Stable error codes (docs/05 §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Code {
    BadInput,
    AuthRequired,
    Forbidden,
    NotFound,
    VersionConflict,
    IdempotencyConflict,
    InvalidTransition,
    AdapterUnavailable,
    UnsupportedCapability,
    TargetStale,
    ApprovalExpired,
    RequiresUserAction,
    DeliveryUnknown,
    RateLimit,
    DbUnavailable,
    ResyncRequired,
    InternalError,
}

impl Code {
    pub fn as_str(self) -> &'static str {
        use Code::*;
        match self {
            BadInput => "BAD_INPUT",
            AuthRequired => "AUTH_REQUIRED",
            Forbidden => "FORBIDDEN",
            NotFound => "NOT_FOUND",
            VersionConflict => "VERSION_CONFLICT",
            IdempotencyConflict => "IDEMPOTENCY_CONFLICT",
            InvalidTransition => "INVALID_TRANSITION",
            AdapterUnavailable => "ADAPTER_UNAVAILABLE",
            UnsupportedCapability => "UNSUPPORTED_CAPABILITY",
            TargetStale => "TARGET_STALE",
            ApprovalExpired => "APPROVAL_EXPIRED",
            RequiresUserAction => "REQUIRES_USER_ACTION",
            DeliveryUnknown => "DELIVERY_UNKNOWN",
            RateLimit => "RATE_LIMIT",
            DbUnavailable => "DB_UNAVAILABLE",
            ResyncRequired => "RESYNC_REQUIRED",
            InternalError => "INTERNAL_ERROR",
        }
    }
    /// JSON-RPC numeric code.
    pub fn rpc(self) -> i64 {
        match self {
            Code::BadInput => -32602,
            Code::InternalError => -32603,
            other => -32000 - other as i64,
        }
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    pub code: Code,
    pub message: String,
    pub current_version: Option<i64>,
}

impl AppError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            current_version: None,
        }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::new(Code::BadInput, message)
    }
    pub fn not_found(what: &str) -> Self {
        Self::new(Code::NotFound, format!("{what} not found"))
    }
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(Code::Forbidden, message)
    }
    pub fn transition(message: impl Into<String>) -> Self {
        Self::new(Code::InvalidTransition, message)
    }
    pub fn conflict(current: i64) -> Self {
        Self {
            code: Code::VersionConflict,
            message: "Record has changed; reload and retry".into(),
            current_version: Some(current),
        }
    }
}

macro_rules! str_enum {
    ($name:ident { $($variant:ident => $s:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $s)] $variant),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            pub fn as_str(self) -> &'static str { match self { $($name::$variant => $s),+ } }
            pub fn parse(s: &str) -> $crate::Result<Self> {
                match s {
                    $($s => Ok($name::$variant),)+
                    _ => Err($crate::AppError::bad(format!(concat!("invalid ", stringify!($name), ": {}"), s))),
                }
            }
        }
    };
}

str_enum!(WorkspaceMode { Personal => "personal", Project => "project", Inbox => "inbox" });
str_enum!(TaskKind { Manual => "manual", Delegated => "delegated" });
str_enum!(Priority { Low => "low", Normal => "normal", High => "high", Urgent => "urgent" });
str_enum!(TaskStatus {
    Todo => "todo", InProgress => "in_progress", Waiting => "waiting",
    AwaitingReview => "awaiting_review", Completed => "completed", Cancelled => "cancelled",
});
str_enum!(WaitingReason {
    Paused => "paused", AgentBlocked => "agent_blocked", Approval => "approval",
    Dispatch => "dispatch", Dependency => "dependency", Other => "other",
});
str_enum!(RunState {
    Assigned => "assigned", Running => "running", Blocked => "blocked", Reported => "reported",
    Failed => "failed", Cancelled => "cancelled", Lost => "lost",
});
str_enum!(ReportKind { Progress => "progress", Block => "block", Completion => "completion", Failure => "failure" });
str_enum!(Outcome { Success => "success", Failure => "failure", Partial => "partial", Unknown => "unknown" });
str_enum!(Decision { Approve => "approve", Reject => "reject", Select => "select" });
str_enum!(RuntimeState {
    Working => "working", Idle => "idle", Done => "done", Blocked => "blocked",
    Unknown => "unknown", Offline => "offline", Stale => "stale",
});

/// Task lifecycle event (docs/04 §4.2). Guards needing data stay with the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskEvent {
    Start,
    Dispatch,
    RunStarted,
    Block(WaitingReason),
    Resume,
    ManualComplete,
    CompletionReported,
    ReviewAccept,
    ReviewRevise,
    Reopen,
    Cancel,
    Restore,
    RunLost,
}

/// Single source of truth for task transitions.
pub fn transition(
    kind: TaskKind,
    from: TaskStatus,
    event: TaskEvent,
) -> Result<(TaskStatus, Option<WaitingReason>)> {
    use TaskEvent as E;
    use TaskStatus as S;
    let manual = kind == TaskKind::Manual;
    let to = match (from, event) {
        (S::Todo, E::Start) if manual => (S::InProgress, None),
        (S::Todo | S::Waiting, E::Dispatch) if !manual => {
            (S::Waiting, Some(WaitingReason::Dispatch))
        }
        (S::Waiting | S::InProgress, E::RunStarted) if !manual => (S::InProgress, None),
        (S::InProgress | S::Waiting, E::Block(r)) => (S::Waiting, Some(r)),
        (S::Waiting, E::Resume) => (S::InProgress, None),
        (S::Todo | S::InProgress | S::Waiting, E::ManualComplete) if manual => (S::Completed, None),
        (S::InProgress | S::Waiting, E::CompletionReported) if !manual => (S::AwaitingReview, None),
        (S::AwaitingReview, E::ReviewAccept) => (S::Completed, None),
        (S::AwaitingReview, E::ReviewRevise) => (S::Todo, None),
        (S::Completed, E::Reopen) => (S::Todo, None),
        (S::Todo | S::InProgress | S::Waiting | S::AwaitingReview, E::Cancel) => {
            (S::Cancelled, None)
        }
        (S::Cancelled, E::Restore) => (S::Todo, None),
        (S::Waiting | S::InProgress, E::RunLost) if !manual => {
            (S::Waiting, Some(WaitingReason::Other))
        }
        _ => {
            return Err(AppError::transition(format!(
                "{event:?} is not allowed for a {} task in {}",
                kind.as_str(),
                from.as_str()
            )))
        }
    };
    Ok(to)
}

/// Trimmed-non-empty text bounded in characters.
pub fn text(field: &str, value: &str, max: usize) -> Result<String> {
    let v = value.trim();
    if v.is_empty() || v.chars().count() > max {
        return Err(AppError::bad(format!(
            "{field} must be 1..{max} characters"
        )));
    }
    if v.contains('\0') {
        return Err(AppError::bad(format!("{field} contains NUL")));
    }
    Ok(v.to_string())
}

pub fn bounded(field: &str, value: &str, max: usize) -> Result<String> {
    if value.chars().count() > max || value.contains('\0') {
        return Err(AppError::bad(format!("{field} exceeds {max} characters")));
    }
    Ok(value.to_string())
}

pub fn date(field: &str, value: &str) -> Result<String> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .filter(|_| value.len() == 10)
        .map(|d| d.to_string())
        .ok_or_else(|| AppError::bad(format!("{field} must be YYYY-MM-DD")))
}

pub fn instant(field: &str, value: &str) -> Result<String> {
    DateTime::parse_from_rfc3339(value)
        .map(|d| fmt_instant(d.with_timezone(&Utc)))
        .map_err(|_| AppError::bad(format!("{field} must be RFC3339")))
}

/// All persisted instants share one fixed-width form so string order is time order.
pub fn fmt_instant(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn timezone(value: &str) -> Result<Tz> {
    value
        .parse::<Tz>()
        .map_err(|_| AppError::bad("timezone must be an IANA name"))
}

pub fn local_date(now: DateTime<Utc>, tz: Tz) -> NaiveDate {
    now.with_timezone(&tz).date_naive()
}

/// UTC half-open interval covering a local calendar day, DST-safe.
pub fn day_bounds(day: NaiveDate, tz: Tz) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = |d: NaiveDate| {
        // Midnight can be skipped by DST; take the first hour that exists.
        (0..4)
            .find_map(|h| {
                d.and_hms_opt(h, 0, 0)
                    .and_then(|n| n.and_local_timezone(tz).earliest())
            })
            .map(|t| t.with_timezone(&Utc))
            .unwrap_or_else(|| d.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc())
    };
    (start(day), start(day.succ_opt().unwrap_or(day)))
}

/// What `redact` looks for in one line. The groups of each rule are kept; what is between or after
/// them is the secret. `[REDACTED]` is itself a value, so that redacting twice changes nothing.
static SECRETS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    const NAME: &str = "(?:password|passwd|passphrase|sandi|secret|token|authorization|(?:api|access|private|secret)[_-]?key)";
    // The rest of the word before its sign: `password_prod`, `"password"`, `env['TOKEN']`.
    const REST: &str = r"[^\s=:/?&,;]*";
    const CLOSE: &str = r#"[\\"'`\]]*"#;
    // `b"…"`, `f'…'`: some languages put letters before a string.
    const QUOTED: &str = r#"(?:\[REDACTED\]|[bfru]{0,2}(?:\\"[^"]+"?|"(?:\\.|[^"\\])+"?|'(?:\\.|[^'\\])+'?|`[^`]+`?))"#;
    const SCHEME: &str = r"(?:(?:bearer|basic|digest|token)\s+)?";
    [
        // Typed: `let password: String = "…"`. The type goes too: it may be the value of `password:`.
        format!(r#"(?i)({NAME}{REST}\s*:)[^=,;(){{}}"`]*=+\s*{QUOTED}"#),
        // Typed without a colon, as in Go: `const token string = "…"`.
        format!(r"(?i)({NAME}{REST}\s+[\w.*]+\s+=\s+){QUOTED}"),
        // Quoted, up to its closing quote: `"db_password": "…"`, `token = '…'`.
        format!(r"(?i)({NAME}{REST}\s*(?:[!:]?=+>?|:)\s*){QUOTED}"),
        // Bare, up to the next space. Spaces around the sign only right after the name:
        // `token_count = 5` is no secret. Neither is code: `token = random()` stays readable.
        format!(
            r#"(?i)({NAME}{CLOSE}\s*(?::=|=>|=)\s*){SCHEME}(?:\[REDACTED\]|(?:[^\s"'`=(\w.:&]\S*|[\w.:&]+(?:[^\w.:&(\s]\S*)?)(\s|$))"#
        ),
        format!(r#"(?i)({NAME}{REST}=){SCHEME}(?:\[REDACTED\]|[^\s"'`=]\S*)"#),
        // The same with `:`, but not `token::path` or the `token.rs:12` of a search result.
        format!(
            r#"(?i)({NAME}(?:{CLOSE}\s*:\s*|[^\s=:/?&,;.]*:)){SCHEME}(?:\[REDACTED\]|[^\s"'`:=]\S*)"#
        ),
        r#"(?i)(\bbearer\s+)[^\s"'`]+"#.into(),
        // `scheme://user:password@host`
        r#"(://[^\s/@:"'`]*:)[^\s/"'`]+(@)"#.into(),
        // Keys known by their shape. `\b`: the `sk-` in `task-list-widget` is not one.
        r"()(?:\b|_)(?:sk-|ghp_|gho_|github_pat_|xoxb-|xoxp-|AKIA|AIza|eyJ)[\w.+/=-]{12,}".into(),
    ]
    .iter()
    .map(|rule| Regex::new(rule).expect("a constant rule"))
    .collect()
});

/// Mask credential-shaped strings before text leaves the machine or enters diagnostics.
/// Works line by line, so line numbers do not move.
pub fn redact(text: &str) -> String {
    let mut private_key = false;
    text.split('\n')
        .map(|line| {
            if line.contains("-----BEGIN") && line.contains("PRIVATE KEY") {
                private_key = true;
            }
            if private_key {
                private_key = !(line.contains("-----END") && line.contains("PRIVATE KEY"));
                return "[REDACTED]".to_string();
            }
            SECRETS.iter().fold(line.to_string(), |line, rule| {
                rule.replace_all(&line, "${1}[REDACTED]${2}").into_owned()
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}
