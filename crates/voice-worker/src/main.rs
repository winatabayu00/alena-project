//! `alena-voice-worker`: text in, PCM out. Computation only: no database, no network, no
//! credentials. Started by alenad with the model paths as arguments, never from a request: a Piper
//! voice as MODEL TOKENS ESPEAK_DATA, Supertonic as one folder.
//!
//! stdin: one JSON request per line. stdout: one JSON header line per request, then `bytes`
//! bytes of mono s16le PCM. With `--hear MODEL` it is the other way round, see `hear.rs`.

#[cfg(target_os = "macos")]
mod hear;

use std::io::{BufRead, Read, Write};

const MAX_LINE: u64 = 16 * 1024;

#[derive(serde::Deserialize)]
struct Request {
    /// Echoed, so the daemon knows which request an answer belongs to.
    id: u64,
    text: String,
    speed: f32,
    speaker: i32,
    language: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut model = sherpa_onnx::OfflineTtsModelConfig {
        num_threads: 2,
        ..Default::default()
    };
    match args.as_slice() {
        #[cfg(target_os = "macos")]
        [flag, model, ..] if flag == "--hear" => return hear::run(model),
        [folder] => {
            let file = |name: &str| Some(format!("{folder}/{name}"));
            model.supertonic = sherpa_onnx::OfflineTtsSupertonicModelConfig {
                duration_predictor: file("duration_predictor.int8.onnx"),
                text_encoder: file("text_encoder.int8.onnx"),
                vector_estimator: file("vector_estimator.int8.onnx"),
                vocoder: file("vocoder.int8.onnx"),
                tts_json: file("tts.json"),
                unicode_indexer: file("unicode_indexer.bin"),
                voice_style: file("voice.bin"),
            };
        }
        [onnx, tokens, espeak] => {
            model.vits = sherpa_onnx::OfflineTtsVitsModelConfig {
                model: Some(onnx.clone()),
                tokens: Some(tokens.clone()),
                data_dir: Some(espeak.clone()),
                // Values from the Nina v3 model card.
                noise_scale: 0.45,
                noise_scale_w: 0.65,
                length_scale: 1.0,
                ..Default::default()
            };
        }
        _ => return Err("usage: alena-voice-worker MODEL TOKENS ESPEAK_DATA | FOLDER".into()),
    }
    let config = sherpa_onnx::OfflineTtsConfig {
        model,
        ..Default::default()
    };
    let tts = sherpa_onnx::OfflineTts::create(&config).ok_or("the model could not be loaded")?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    loop {
        let mut line = String::new();
        if (&mut input).take(MAX_LINE).read_line(&mut line)? == 0 {
            return Ok(());
        }
        if !line.ends_with('\n') {
            return Err("request too long".into());
        }
        let request: Request = serde_json::from_str(&line)?;
        let settings = sherpa_onnx::GenerationConfig {
            speed: request.speed.clamp(0.7, 1.3),
            sid: request.speaker,
            // Only Supertonic reads these two. 8 steps took twice as long on an M1.
            num_steps: 5,
            extra: Some([("lang".to_string(), serde_json::json!(request.language))].into()),
            ..Default::default()
        };
        // A NUL would end the program inside the binding.
        let text = request.text.replace('\0', " ");
        let audio = tts.generate_with_config(&text, &settings, None::<fn(&[f32], f32) -> bool>);
        let Some(audio) = audio else {
            writeln!(
                out,
                "{}",
                serde_json::json!({"id": request.id, "error": "synthesis failed"})
            )?;
            out.flush()?;
            continue;
        };
        let pcm: Vec<u8> = audio
            .samples()
            .iter()
            .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
            .collect();
        let header = serde_json::json!({"id": request.id, "sample_rate": audio.sample_rate(), "bytes": pcm.len()});
        writeln!(out, "{header}")?;
        out.write_all(&pcm)?;
        out.flush()?;
    }
}
