//! `alena-voice-worker`: text in, PCM out. Computation only: no database, no network, no
//! credentials. Started by alenad with the model paths as arguments, never from a request.
//!
//! stdin: one JSON request per line. stdout: one JSON header line per request, then `bytes`
//! bytes of mono s16le PCM.

use std::io::{BufRead, Read, Write};

const MAX_LINE: u64 = 16 * 1024;

#[derive(serde::Deserialize)]
struct Request {
    /// Echoed, so the daemon knows which request an answer belongs to.
    id: u64,
    text: String,
    speed: f32,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut arg = || {
        args.next()
            .ok_or("usage: alena-voice-worker MODEL TOKENS ESPEAK_DATA")
    };
    let config = sherpa_onnx::OfflineTtsConfig {
        model: sherpa_onnx::OfflineTtsModelConfig {
            vits: sherpa_onnx::OfflineTtsVitsModelConfig {
                model: Some(arg()?),
                tokens: Some(arg()?),
                data_dir: Some(arg()?),
                // Values from the Nina v3 model card.
                noise_scale: 0.45,
                noise_scale_w: 0.65,
                length_scale: 1.0,
                ..Default::default()
            },
            num_threads: 2,
            ..Default::default()
        },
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
