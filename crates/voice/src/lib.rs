//! The model library on disk and the supervisor of `alena-voice-worker`.
//! Only pinned files with matching hashes are ever installed or loaded.

mod store;
mod worker;

pub use store::{Asset, Capabilities, Model, Store};
pub use worker::Engine;

use alena_domain::{AppError, Code};

pub(crate) fn fail(reason: &str, message: impl std::fmt::Display) -> AppError {
    let code = match reason {
        "VOICE_MODEL_MISSING" | "VOICE_MODEL_CORRUPT" => Code::RequiresUserAction,
        _ => Code::AdapterUnavailable,
    };
    AppError::new(code, format!("{reason}: {message}"))
}
