//! The reply being written right now, in memory only: never stored, gone when the turn ends.

use crate::provider::Sink;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const MAX_BYTES: usize = 16_000;

/// Owner message id to (model step, raw text so far).
#[derive(Default, Clone)]
pub(crate) struct Partials(Arc<Mutex<HashMap<String, (u32, String)>>>);

impl Partials {
    /// A new model step starts: what the last one said was a preamble, not the reply.
    pub fn restart(&self, id: &str) {
        let mut all = self.0.lock().unwrap();
        let entry = all.entry(id.into()).or_default();
        entry.0 += 1;
        entry.1.clear();
    }

    pub fn sink(&self, id: &str) -> Sink {
        let (all, id) = (self.0.clone(), id.to_string());
        Arc::new(move |delta| {
            if let Some(entry) = all.lock().unwrap().get_mut(&id) {
                if entry.1.len() + delta.len() <= MAX_BYTES {
                    entry.1.push_str(delta);
                }
            }
        })
    }

    /// Only whole sentences, redacted: half a secret would not be recognised.
    pub fn get(&self, id: &str) -> Option<(u32, String)> {
        let all = self.0.lock().unwrap();
        let (step, raw) = all.get(id)?;
        let text = sentences(raw);
        (!text.is_empty()).then(|| (*step, alena_domain::redact(text)))
    }

    pub fn remove(&self, id: &str) {
        self.0.lock().unwrap().remove(id);
    }
}

fn sentences(raw: &str) -> &str {
    let mut end = 0;
    let mut chars = raw.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let spaced = chars.peek().is_some_and(|(_, next)| next.is_whitespace());
        if c == '\n' || (matches!(c, '.' | '!' | '?') && spaced) {
            end = i + 1;
        }
    }
    &raw[..end]
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_finished_sentences_are_shown() {
        use super::sentences;
        assert_eq!(sentences("Versi 1.2 sudah"), "");
        assert_eq!(sentences("Selesai. Berikut"), "Selesai.");
        assert_eq!(sentences("token=abc"), "");
        assert_eq!(sentences("- satu\n- du"), "- satu\n");
    }
}
