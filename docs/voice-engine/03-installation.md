# 03 — Installation, dependency and model selection
## 0. Inventory first (developer runs locally)
```sh
sw_vers
uname -m
sysctl -n hw.model
sysctl -n hw.memsize
xcodebuild -version
rustc --version
cargo --version
python3 --version
df -h .
```
Record exact device, Apple Silicon vs Intel, OS, RAM, storage, architecture of binaries, repository commit and current assistant integration. Do not assume T470s or a given Mac. Baseline macOS 14+; Intel support conditional on validated wheels/native runtime.

## 1. Developer-only dependency setup (with owner consent)
If installed Homebrew and authorized to install, on Mac:
```sh
brew install python@3.11 ffmpeg git
python3.11 -m venv .venv-voice
source .venv-voice/bin/activate
python -m pip install --upgrade pip
python -m pip install onnxruntime numpy soundfile huggingface_hub
python -m pip install piper-tts
```
Python 3.11 is starting baseline; verify wheel availability, OS and architecture. FFmpeg optional for conversion/testing; native AVAudioEngine can avoid runtime FFmpeg. For Python capture diagnostic only, optional sounddevice/PortAudio; native Swift owns production mic. No sudo or global installation by agent without approval.

P1 STT spike:
```sh
python -m pip install faster-whisper "silero-vad[onnx-cpu]"
```
Silero package may still require torch; inspect actual dependency lock and use explicit ONNX-only adapter if avoiding PyTorch. Use faster-whisper CPU/int8 tiny/base/small multilingual; no `.en` variant for Indonesian. Compare actual Indonesian accuracy vs memory/latency. Apple Silicon GPU acceleration not assumed; CTranslate2 macOS build/device support must be verified. CUDA not required for CPU. Intel/Apple Silicon native wheel availability separate release gates. FFmpeg can be used as external diagnostic, not necessarily bundled; faster-whisper uses PyAV in supported configurations.

Optional FastAPI spike only for isolated local experiments: `pip install fastapi "uvicorn[standard]"`; not a production requirement, no network listener in release. Prefer CLI/file/pipe tests.

Freeze verified packages in platform-specific requirements lock with hashes and exact model revision. `python -m pip check`, import smoke, package license scan and SBOM; don't ship unpinned git dependencies. For reproducibility use offline wheelhouse once validated; record actual lock, not guessed versions.

## 2. Model candidates
| Candidate | Use | Notes |
|---|---|---|
| ArboTTS Nina v3 | CPU P0 candidate | ID/EN bilingual, female single speaker, ONNX ~60.57 MiB, Apache-2.0 per publisher, not verified by us. No assumed emotion/voice clone. |
| Meta MMS-TTS-ind | Personal benchmark baseline | Indonesian VITS; CC-BY-NC-4.0, not default for commercial distribution. |
| Qwen3-TTS Indonesian fine-tune e.g. SWARAI | P2 candidate | 0.6B fine-tune claims Indonesia narration; verify actual speaker/language, dependency, license & performance. |
| F5-TTS Indonesian checkpoints | P2 exploration | Model card, weights, audio provenance, quality and Mac perf not established. |
| Fish Speech / Chatterbox | Optional experiments | Fish model-specific licensing; official Chatterbox Multilingual list inspected earlier does not include ID; no default adoption. |

ArboTTS benchmark is publisher-reported on a small dataset; not Alena performance. Listen to native audio test samples and test code-switching. Choose model based on evaluation in docs/10. Weight license and runtime/dependency license differ: Piper GPL-3.0-or-later requires review for redistribution, not automatically cleared by Apache model. Arbo/espeak licensing also review. Candidate adapter may be replaced with compliant runtime without altering interface.

## 3. Offline model download spike (explicit network action)
Official model repo: https://huggingface.co/arbo-team/arbotts-nina-v3
Resolve exact immutable commit revision via model files page or Hugging Face API. Review files/model card/license. Then manually run:
```sh
export MODEL_REV='REPLACE_WITH_VERIFIED_COMMIT_SHA'
mkdir -p models/nina-v3
hf download arbo-team/arbotts-nina-v3 \
  arbotts_v3_nina_fp32.onnx arbotts_v3_nina_fp32.onnx.json \
  --revision "$MODEL_REV" --local-dir models/nina-v3
shasum -a 256 models/nina-v3/arbotts_v3_nina_fp32.onnx \
  models/nina-v3/arbotts_v3_nina_fp32.onnx.json
```
Hashes published on model card at review time (recheck against pinned revision):
- model: 27c8d32d25c6ac85aad9e924533ba3d2fde307f9ac380ec43b47f2027b312e68
- config: 47c6130b488d67a73d9e3fe07c46f6909f8eb49973b1eb462b46d3a70474e456

If mismatched, stop and quarantine; never run a model or package with unverified code. No auto-download during inference. Model files are data only, disable dynamic remote code where applicable.

Piper CLI version documented by upstream supports `python -m piper_tts`; earlier versions used `piper`. Check installed --help and model phonemizer compatibility:
```sh
python -m piper_tts --help
python -m piper_tts -m models/nina-v3/arbotts_v3_nina_fp32.onnx \
  -f nina-test.wav -- 'Hei, hari ini kamu punya tiga agenda. Mau mulai dari mana?'
afplay nina-test.wav
```
The CLI/model pairing is proposed and must actually be smoke-tested. The model publisher also provides an ArboTTS-specific runtime; if Piper fails, inspect publisher runtime at pinned source and license, test `ArboTTS(tier="nina-v3")` with offline assets. Do not silently download fallback weights. Check phonemizer ID-EN and abbreviations. For initial experiments no microphone permission required.

## 4. Production requirements
Normal user should install Alena.app and approved model pack; no system Python, pip, Homebrew, Docker, API key for voice or GPU driver mandated. Bundled helper per architecture, signed, reproducible; model store private, optional download/import explicit. Use no-network regression with all weights installed and `speak stored response`. ChatGPT live response still needs configured provider/network; offline TTS cannot make cloud reasoning offline. Model removal leaves text functional.

## 5. Troubleshooting
| Symptom | Action |
|---|---|
| Unknown module piper_tts | Verify pinned installed version; use its documented entrypoint |
| Bad architecture / dylib | Verify `file` binaries/wheels, deployment target; rebuild correct arch |
| Voice robotic | Evaluate source model; normalize spoken text; don't label as expressive until listening benchmark |
| Inference slow / memory | Reduce model, threads, concurrency; unload idle; measure real-time factor |
| Missing model / hash mismatch | Block selected engine, show install/repair; no automatic cloud failover |
| STT English gibberish | Use multilingual checkpoint, specify id or validated auto, ensure sample rate |
| Mic denied | Show system permission path and text composer; never request repeated hidden permission |
