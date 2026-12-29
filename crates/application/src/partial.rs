//! The reply being written right now, in memory only: never stored, gone when the turn ends.

use crate::provider::Sink;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const MAX_BYTES: usize = 16_000;

/// Owner message id to the raw text so far.
#[derive(Default, Clone)]
pub(crate) struct Partials(Arc<Mutex<HashMap<String, String>>>);

impl Partials {
    /// A new model step starts: what the last one said was a preamble, not the reply.
    pub fn restart(&self, id: &str) {
        let mut all = self.0.lock().unwrap();
        all.entry(id.into()).or_default().clear();
    }

    pub fn sink(&self, id: &str) -> Sink {
        let (all, id) = (self.0.clone(), id.to_string());
        Arc::new(move |delta| {
            if let Some(text) = all.lock().unwrap().get_mut(&id) {
                if text.len() + delta.len() <= MAX_BYTES {
                    text.push_str(delta);
                }
            }
        })
    }

    /// Only whole phrases, redacted: half a secret would not be recognised.
    pub fn get(&self, id: &str) -> Option<String> {
        let all = self.0.lock().unwrap();
        let text = finished(all.get(id)?);
        (!text.is_empty()).then(|| alena_domain::redact(text))
    }

    pub fn remove(&self, id: &str) {
        self.0.lock().unwrap().remove(id);
    }
}

/// Up to the last sentence, line or comma that is followed by something.
pub(crate) fn finished(raw: &str) -> &str {
    let mut end = 0;
    let mut chars = raw.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let spaced = chars.peek().is_some_and(|(_, next)| next.is_whitespace());
        if c == '\n' || (matches!(c, '.' | '!' | '?' | ',' | ';') && spaced) {
            end = i + 1;
        }
    }
    &raw[..end]
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_finished_phrases_are_shown() {
        use super::finished;
        assert_eq!(finished("Versi 1.2 sudah"), "");
        assert_eq!(finished("Selesai. Berikut"), "Selesai.");
        assert_eq!(finished("token=abc"), "");
        assert_eq!(finished("- satu\n- du"), "- satu\n");
        assert_eq!(finished("Oke, saya cek"), "Oke,");
        assert_eq!(finished("Rp1,5 juta"), "");
    }
}
