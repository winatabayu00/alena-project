# 03 — Target architecture

## Architecture diagram
```mermaid
flowchart LR
  M[Microphone] --> S[Swift audio capture and on-device Apple STT]
  S --> V[Local VAD and turn analyzer]
  V --> O[Swift VoiceSession actor]
  S --> O
  O -->|final approved transcript| A[Rust daemon conversation/application]
  A --> L[Authorized existing LLM adapter]
  L -->|supported committed text or deltas| A
  A --> N[Spoken text policy and normalization]
  N -->|segment requests| W[Local voice worker supervisor]
  W --> B[Nina / Sherpa baseline]
  W -. optional .-> E[VoxCPM2 / MLX isolated adapter]
  B --> W
  E --> W
  W -->|bounded PCM frames or segment response| O
  O --> P[AVAudioEngine playback]
  P -. playback status .-> O
  O -. cancel old generation .-> A
```

Existing transport may traverse different call paths; diagram denotes logical ownership, not new endpoints. Audio never sent to LLM and mic must remain within native capture process under existing ADR. Turn analyzer inside Swift address space preferred. No background mic inference in daemon; no WebSocket/server introduced simply to match upstream.

## Ownership
- Swift VoiceSession actor/main-actor-facing facade: owns active session ID, generation, playback/read state, user turn ID, mic permissions, interrupt decision, UI. AVAudioEngine real-time callback only enqueues bounded audio; no blocking network/model inference.
- Rust application: owns conversation canonical text, persisted message identity, tool permissions, eligibility to speak, settings CAS, normalized segment planning. It never consumes mic waveform.
- Rust worker supervisor: single ownership of process, pending request IDs, protocol framing, warmup/idle/timeout/cancel. Never shares handles unsafely; as needed separate process per backend.
- Provider adapter: consumes text/approved style/voice model reference; exposes only proven capabilities, sample format, synthesis, terminal/cancellation, readiness. Does not handle app conversation or tool execution.
- Swift Playback controller: receives frames for exact active generation, enforces format, order, capacity, stop and completion; one owner of audio output; explicit AVAudio session/device change handling.
- Existing auth/provider module: retains supported integration and never receives model install credentials or mic buffers. ChatGPT Plus != official API usage.

## Proposed state machine
Independent axes owned by one session actor (not two competing state machines):
- input: idle → listening → speechDetected → awaitingEndpoint → finalizing → transcriptReady → submitted; listening may coexist with output only in explicit handsfree mode.
- output: idle → awaitingReply → buffering → speaking → completed; any active state can transition to interrupting → cancelled, or failed → idle.
- session lifetime: inactive → active → stopping → inactive; shutdown invalidates generation before cancelling any task.

Invariant: Exactly one active turn and one speaking generation at a time. User chooses whether automatic handsfree submission occurs. Every asynchronous callback checks session ID + generation (turn ID for input, message ID for reply). On user Stop, invalidate first, mute/flush, cancel tasks, then update UI; late callbacks cannot advance state. A typed UI state derives from axes, not independent booleans.

## Interface sketches (logical, not public RPC)
```text
TurnAnalyzer: prepare(config) -> capabilities
              analyze(audioWindow, turnID, generation) -> decision/confidence
              reset(turnID), close()
TtsProvider:  probe(modelRef) -> capabilities
              warm(modelRef) -> readiness
              synthesize(request, cancellation) -> bounded audio stream OR one segment
              cancel(requestID), unload()
VoiceGeneration: immutable sessionID, generation, turnID, messageID, configRevision
AudioEnvelope: requestID, generation, sequence, sampleRate, channels, encoding,
               frameCount, endOfSegment, PCM bytes
```
Use existing per-segment voice.synthesize with capability negotiation until actual streaming transport exists. No consumer assumptions about true streaming: a provider returning full segment is still valid. Audio format must be explicitly validated; convert at playback if required; never interpret bytes based on an assumed common sample rate.

## Public protocol evolution
Keep current method names/response fields compatible. Introduce versioned additive event envelope after auditing actual RPC/transport. Proposed JSON schema in contracts is for semantic events, not permission to implement parallel protocol. For existing clients use safe final-message path. For supported delta adapter emit only assistant text committed or monotonic deltas; if provider can rewrite, buffer stable boundaries or use final-only. Never synthesize tool arguments, hidden reasoning, internal events, credentials, or untrusted action output directly. Final text is canonical; spoken rendering is derivative, no factual rewriting.

## Storage and configuration
Existing settings storage is source of truth; add versioned keys with defaults, CAS and migration. Persist engine selection, voice preset, mode, explicit fallback and mic preferences, approved model registry metadata. No raw mic/audio retained by default, debug content opt-in separate. Session captures immutable config revision at turn start. Engine change applies next turn or requires explicit stop; no mid-sentence switch. Atomic downloads stage then verify and rename. Failed update keeps last good model.

## Failure and rollback
If analyzer unavailable use visible silence-based fallback mode or PTT. If selected TTS unavailable expose repair/retry and optionally approved alternate from next utterance; never silently mix voices. Legacy Nina remains rollback provider; feature flags independently disable smart-turn, incremental speech, expressive provider and barge-in. If transport can't stream, retain canonical-final reply; don't specify unsupported provider endpoint or work around auth. If worker crashes, fail request, ensure cleanup, restart bounded attempts and surface actionable UI. No duplicated actions after interruption; speech stops independently of side effects.
