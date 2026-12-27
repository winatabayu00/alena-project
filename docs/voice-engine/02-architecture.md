# 02 — Architecture & integration
## Existing baseline
Master implementation menetapkan macOS 14+, Apple Silicon primary, Intel supplementary, native SwiftUI/AppKit, daemon Rust `alenad` sebagai pemilik domain, SQLite/SQLx, private per-user Unix socket JSON-RPC, capability handshake dan authenticated owner channel. Pertahankan seluruhnya. Source aktual belum tersedia pada penyusunan dokumen ini.

## Component diagram
```mermaid
flowchart TD
 U[SwiftUI Personal Assistant and Voice Settings] --> C[Native audio capture and playback]
 U -->|authenticated existing private RPC| D[alenad]
 C <-->|bounded audio frames over private transport| D
 D --> V[Voice orchestration service]
 V --> S[Local STT adapter]
 V --> T[Conversation and speech formatter]
 V --> A[Existing assistant service and policy gate]
 A <-->|authorized text and tools only| P[Configured ChatGPT integration]
 A --> T
 T --> L[Local TTS adapter]
 S --> H[Bundled or dev inference helper]
 L --> H
 H -->|local model files| M[Verified model store]
 V -->|versioned events| U
```

Control plane remains with alenad. Swift does audio IO and UI; helper does computation only and has no application-domain permissions. Use existing authorized assistant adapter and normalize reply/ack events. Never expose tool arguments, internal reasoning, credentials or partial structured tool calls to speaker. Text sent to cloud is already governed by existing consent and registry. Mic audio never sent by this extension to provider.

## Suggested structure (adapt to actual repo)
```text
apps/macos/Sources/
  Voice/{VoiceCoordinator,VoiceCapture,VoicePlayer,VoiceSettingsView,VoiceModelsView}
apps/daemon/                      # single composition root
crates/application/src/voice/     # orchestration, policy port, prefs
crates/protocol/src/voice/        # DTO, events, version
crates/voice/                     # bounded segmentation, adapters, worker supervisor
crates/assistant/                 # existing provider and authorized message stream
helpers/alena-voice/              # standalone inference executable, Python dev spike optional
contracts/voice/
docs/voice/
tests/fixtures/voice/
scripts/voice/
```

Avoid separate domain DB, duplicated roles, mandatory service ports, global install, or direct Swift-to-ChatGPT calls. No public/listening web endpoint; existing socket permissions and identity validation apply. Voice control RPC uses v1 DTO; audio stream can use a separate authenticated, private binary IPC channel bound to the existing session and owner capability. Worker launched by alenad with explicit executable and fixed model root, non-shell spawn, inherited pipes or private authenticated channel. Never accept arbitrary executable/path from untrusted input. No external tool calls from worker.

## Adapter contracts (language-neutral)
- TtsProvider: capabilities(), load(model_ref), warmup(), synthesize(SpeechSegment,cancel) → stream AudioFrame, ensure EOF/error, unload().
- SttProvider: capabilities(), load(), transcribe(PCM,language,cancel) → partial revisions + one final transcript.
- VadProvider: consume(frame,timestamps) → onset/end; reset on cancel/device change.
- AssistantPort: use existing methods; subscribe to user-facing text delta/final, visible error/tool phase, cancel; preserve turn and message IDs, auth, consent, idempotency. No new provider credentials.
- AudioSink: enqueue bounded frames keyed by generation; stop_and_flush(generation) idempotent; playback_cursor; reports actual started/drained/interrupted. Swift owns native AVAudioEngine.
- VoiceOrchestrator: validate session, capability, profile, current generation; schedule work; backpressure, timeout, cancel, snapshots. Per-owner one active playback, one capture; reject or explicitly replace rather than mix voices.
- ModelManager: list installed/ready/unsupported/corrupt, verify integrity, explicit download/import, atomic activation, deletion and fallback text.

## Provider modes
P0 read existing final answer; no second model call to rewrite answer. Add natural spoken formatter as deterministic module. P1 incremental answer adapter only if provider supports reliable monotonic visible deltas; otherwise read final. No assumption ChatGPT plan exposes arbitrary API. For approved sign-in/allowance integration keep existing official support; if no available authorized integration, voice preview/read-aloud still works and UI explicitly shows assistant unavailable. Standard API has separate billing. External PM/Herdr: voice may read only actual scoped final reply; no terminal scraping or alternate execution authority.

## Lifecycle/resource control
Start helper lazy on preview/speak or explicit enable; do not warm on every widget. Keep loaded model configurable idle unload (default proposal 120s), limited worker queue, cancel before unload, graceful shutdown then bounded terminate own child only. Restart with backoff after fault; do not automatically re-send assistant mutations. Model startup/model loading status visible. On system sleep, logout/lock, device removal, app quit or session revoke: stop mic and playback, invalidate session/generation, and avoid surprise resume. UI reconnect fetches snapshot; existing journal handles domain, voice ephemeral events aren't persisted as business state.

## Production transport decision
Use private OS IPC/child pipes. JSON-RPC control stays with alenad; dedicated native binary frames avoid Base64 in journal. Python/CLI/TTS test tools are dev-only; if packaged Python runtime is chosen, pin vendor runtime + built deps per arch and sign nested executables. Prefer a lightweight native ONNX adapter if license and quality gates pass. No decisions about language of worker need to alter Rust/Swift base.
