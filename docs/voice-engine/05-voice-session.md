# 05 — Voice session, audio and interruption
## Modes
- Manual speak: user taps speaker on a committed response, stop possible. No mic, no provider call.
- Auto-read: owner opt-in, reads only current interactive assistant reply, never background activity/notification.
- Push-to-talk: press/tap to start and finish, permission, local STT; show editable final transcript, submit only with user action by default.
- Hands-free session (P2): explicit Start/End control, microphone indicator while capture active, VAD and turn-taking, low risk conversation auto-submit only under separate opt-in/consent. No hidden always-on microphone. Voice utterances cannot act as privileged confirmation.
- Barge-in mode: supported and calibrated; if acoustic echo cancellation unreliable, default to push-to-interrupt button or half-duplex. Never claim full duplex based on a VAD alone.

## State machine
```mermaid
stateDiagram-v2
 [*] --> Idle
 Idle --> Preparing: start/manual speak
 Preparing --> Listening: mic ready
 Preparing --> Synthesizing: read existing message
 Listening --> Transcribing: stop / speech endpoint
 Transcribing --> AwaitingSubmit: final STT
 AwaitingSubmit --> Thinking: user submit
 Thinking --> Synthesizing: safe visible text
 Synthesizing --> Speaking: first actual audio playback
 Speaking --> Synthesizing: temporary buffer empty
 Speaking --> Listening: playback done + active handsfree
 Speaking --> Idle: drained/manual mode
 Speaking --> Interrupting: speech onset / stop
 Interrupting --> Listening: active barge-in capture
 Interrupting --> Idle: stopped
 Preparing --> Failed: unavailable
 Thinking --> Failed: provider error
 Synthesizing --> Failed: inference error
 Failed --> Idle: acknowledge/reset
```
Orthogonal flags for mic authorization/input active, provider stream active and audio queue; UI uses observed transitions, not speculation. AwaitingSubmit always available for push-to-talk; hands-free auto-submit may only skip this after explicit mode consent, never protected effects. Cancel from any non-idle to interrupting then idle. If user speaks while thinking/synthesizing, cancel old generation before next turn. If provider can't cancel, discard late UI/audio, preserve actual domain side effects and reconcile via existing service. No auto rollback of committed task changes.

## Native audio pipeline
- Swift AVAudioEngine capture, sample device route; use AVAudioConverter to 16kHz mono signed PCM (or float32 normalized). No assumption hardware is 16kHz. Use 20ms frames (320 samples at 16k), bounded ring, sequence and monotonic timestamps. Audio callback only copy to ring; no network/blocking inference/I/O/logging on real-time thread.
- STT/VAD adapter input normalized float32 [-1,1]; validate sample rate, length, amplitude, NaN, endianness. Track clipped/dropped frames metrics, fail explicit on unusable recording, no fabricated transcript.
- TTS returns source PCM with explicit sample rate, mono/stereo, format (P0 canonical PCM s16le mono; convert as needed), playback convert through native audio mixer. Schedule chunks ahead within bounded queue and maintain played frame cursor, smooth boundaries only for waveform continuity. If chunk starts/ends abrupt, introduce model-safe crossfade/pause with tests. No audio output captured by app for permanent storage.
- Permission prompt only after user triggers mic; `NSMicrophoneUsageDescription` explain use; sandbox entitlement if appropriate. Handle denied/restricted/revoked, input device removed, Bluetooth route changes, sleep and screen lock; stop capture and reset VAD when route changes.
- Audio playback started event occurs when actually output scheduled/started; playback completed only after last buffer drained (actual completion callback). TTS EOF is not completion.

## End-of-turn / VAD
P2 initial tunables: model threshold 0.5, onset 100–200ms speech, hangover 500–800ms silence, pre-roll ~200ms, maximum utterance 30s. These are proposed starting values, tune noise and Indonesian pauses on target device. Use endpoint timeout (e.g. 8s no speech) and capacity bounds; do not submit blank or low-confidence segment automatically. On long utterance split safely or prompt user. STT partials carry revision; only final accepted input goes to assistant. Respect explicit submit/correct button. VAD is not identity or authentication.

## Interruption algorithm
1. New speech onset (if genuine, capability verified) or stop button: increment generation under coordinator, notify Swift to stop/flush old ID immediately.
2. Cancel synthesis and pending chunks; mark obsolete generation. Cancel assistant if supported and consistent with current tool state; otherwise suppress output, keep truthful existing operation status.
3. Drop stale frames/deltas on receiving edge, even after cancellation ack. Clear queue and reset playback cursor, VAD pre-roll maintained for new speech only.
4. Hands-free: keep genuine user pre-roll; open new utterance, transcribe, submit policy. Manual stop: return idle and do not listen automatically.
5. Record metadata only: canceled reason, time-to-stop, old generation; don't store audio/transcript by default.

Echo test: headphones and speakers, low/high volume, background conversation, fan, keyboard, TV. Use platform voice processing/echo cancellation only when actual device and mode support it. Avoid assistant's voice triggering itself; if unreliable disable simultaneous mic while speaker active and expose push-to-interrupt. Stop during buffering or tool action must not claim task canceled if already committed.

## Failure policy
Media overflow → drop or pause with honest message and bound memory; no silently incomplete input. TTS fault → stop audio, keep text and offer retry read-only. STT fault → typed composer. Provider timeout → honest unavailable/partial per assistant service; no new provider. Helper crash → revoke generation, stop audio, bounded restart for next explicit action. App close/lock → release mic. Never auto-resume microphone on launch or recovery.
