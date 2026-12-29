//! `--hear MODEL`: recorded speech in, text out (whisper.cpp on the GPU).
//!
//! stdin: one JSON line `{"id":1,"bytes":n}` and then `n` bytes of 16 kHz mono s16le PCM.
//! stdout: one JSON line `{"id":1,"text":"..."}`; an empty text means nobody spoke.

use std::io::{BufRead, Read, Write};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

const RATE: usize = 16_000;
/// 30 seconds: what the model takes at once.
const MAX_BYTES: usize = 30 * RATE * 2;
/// Sets the register: casual Indonesian with English work terms. The model does not follow it as an
/// instruction.
const STYLE: &str =
    "Halo, kita ngobrol soal kerjaan software ya. Oke, coba cek repo-nya, ada bug nggak?";
/// The encoder window, in 20 ms steps. Shorter windows are faster but make the model repeat itself
/// (measured 29 December 2026, docs/test-results.md).
const WINDOW: usize = 768;
const FULL_WINDOW: usize = 1500;
/// Without speech the model still writes "Ya." or "Terima kasih.", but it is not sure of it: at most
/// 0.50 on noise, at least 0.66 on spoken words (same measurement).
const SURE: f32 = 0.58;
/// The loudest 20 ms must reach this; digital silence makes the model sure of a wrong answer.
const LOUD: f32 = 0.005;

#[derive(serde::Deserialize)]
struct Request {
    id: u64,
    bytes: usize,
}

fn silent(samples: &[f32]) -> bool {
    !samples
        .chunks(RATE / 50)
        .any(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt() >= LOUD)
}

/// The model fell into a loop: the same words again at once, or hardly any different words.
fn repeats(text: &str) -> bool {
    let text = text.to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let again = (3..=12).any(|n| words.windows(2 * n).any(|w| w[..n] == w[n..]));
    let different: std::collections::HashSet<_> = words.iter().collect();
    again || (words.len() > 25 && different.len() * 5 < words.len() * 2)
}

/// Text and how sure the model is of its words, 0 to 1.
fn recognise(
    state: &mut WhisperState,
    samples: &[f32],
    window: usize,
) -> Result<(String, f32), whisper_rs::WhisperError> {
    let mut how = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    how.set_language(Some("id"));
    how.set_initial_prompt(STYLE);
    how.set_audio_ctx(window as i32);
    how.set_no_context(true);
    how.set_no_timestamps(true);
    how.set_single_segment(true);
    how.set_temperature_inc(0.0);
    how.set_print_progress(false);
    how.set_print_realtime(false);
    how.set_print_timestamps(false);
    state.full(how, samples)?;
    let mut text = String::new();
    let (mut sure, mut count) = (0.0, 0.0);
    for segment in state.as_iter() {
        text.push_str(&segment.to_str_lossy()?);
        for token in (0..segment.n_tokens()).filter_map(|i| segment.get_token(i)) {
            sure += token.token_probability();
            count += 1.0;
        }
    }
    Ok((text.trim().to_string(), sure / f32::max(count, 1.0)))
}

pub fn run(model: &str) -> Result<(), Box<dyn std::error::Error>> {
    whisper_rs::install_logging_hooks();
    let context = WhisperContext::new_with_params(model, WhisperContextParameters::default())?;
    let mut state = context.create_state()?;
    // The first run prepares the GPU, which would otherwise delay the first sentence.
    recognise(&mut state, &vec![0.0; RATE], WINDOW)?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    loop {
        let mut line = String::new();
        if (&mut input).take(1024).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let request: Request = serde_json::from_str(&line)?;
        if request.bytes > MAX_BYTES || !request.bytes.is_multiple_of(2) {
            return Err("invalid length".into());
        }
        let mut pcm = vec![0; request.bytes];
        input.read_exact(&mut pcm)?;
        let mut samples: Vec<f32> = pcm
            .as_chunks()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect();
        let text = if silent(&samples) {
            String::new()
        } else {
            // whisper.cpp refuses less than 0.1 s, and short clips need some room.
            samples.resize(samples.len().max(RATE * 5 / 4), 0.0);
            let window = (samples.len() * 50 / RATE + 175).clamp(WINDOW, FULL_WINDOW);
            let mut found = recognise(&mut state, &samples, window)?;
            if repeats(&found.0) {
                found = recognise(&mut state, &samples, FULL_WINDOW)?;
            }
            if found.1 >= SURE {
                found.0
            } else {
                String::new()
            }
        };
        writeln!(
            out,
            "{}",
            serde_json::json!({"id": request.id, "text": text})
        )?;
        out.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::{repeats, silent};

    #[test]
    fn near_silence_is_not_speech() {
        assert!(silent(&[]) && silent(&[0.001; 16_000]));
        assert!(!silent(&[0.05; 16_000]));
    }

    #[test]
    fn a_loop_is_told_from_ordinary_repetition() {
        assert!(repeats(
            "tolong cek repo-nya dulu tolong cek repo-nya dulu tolong cek"
        ));
        assert!(!repeats("Iya, iya, betul. Coba cek lagi."));
        assert!(!repeats(
            "Oke, tolong jalankan tes di repo Alena lalu laporkan hasilnya ke saya"
        ));
    }
}
