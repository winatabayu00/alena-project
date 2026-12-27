# 07 — Native macOS UX
Maintain approved dark teal/mint design system: panels #13292D, raised #1D333C, accent #ABE9C9, text #E3ECEB, muted #A5B9BB. No new main navigation card; embed voice controls in Personal Assistant and Settings. SwiftUI/AppKit native only, accessible system controls. Exact layout reconcile Blueprint v1.1 and real widget constraints.

## Personal Assistant composer and transcript
- Existing text input and send remain.
- Mic icon next to composer (capability & permission), hold/tap mode, tooltip and keyboard Shortcut only when user enables.
- On final transcript: editable text, language, optional confidence flag where available, Submit/Discard. During listening show visible timer, mic indicator and Stop.
- Each eligible final message: speaker action, stop while playing, retry on failure. Only selected message/current conversation; avoid speaking private other workspace.
- Status region: Preparing voice, Listening, Transcribing, Ready to send, Thinking, Speaking, Paused/Stopped, Offline assistant, Model unavailable. Truthful labels based on actual events. No simulated waveform as signal; animate actual RMS with reduced motion fallback.
- Conversation mode uses compact expanded panel within native workspace, explicit start/end, no always-on overlay by default. Route change does not invoke business action, prompt user/use config to stop conversation; no hidden mic while panel disappears.
- A sensitive action proposed by assistant always links to existing trusted Owner UI; voice state has no Approve or Review bypass; "OK" spoken is not owner confirmation.

## Voice Setup / Voice Studio in Settings
Sections:
1. Voice feature enabled, local-only indicator, no mandatory external API; show that AI provider network may still be required.
2. Model library: current profile/model version, locale, size, runtime compatibility, install/import/remove, download progress, checksum result, license/provenance. Never imply model ready on metadata alone.
3. Voice preview: sample text (safe default), optional bounded editable sample, Play/Stop, no provider call. Model absent action Install. Test result actual playback.
4. Personality: Friendly / Professional / Calm / explicit playful option; rate, pause level and expressiveness only if engine supports. Disable unavailable controls with explanation (e.g. single voice cannot change emotion); no fake warmth slider. Reset defaults, unsaved/commit errors, version conflict handling.
5. Interaction: manual read, auto-read opt-in, push-to-talk, hands-free optional, barge-in only if supported. Speaker/mic device select via native system, permission settings link, test microphone only on user action.
6. Privacy and diagnostics: clear ephemeral audio (if any), no save raw audio default, transcript retention existing assistant controls, download consent, export diagnostics redacted, model storage cleanup.
7. Troubleshoot: no model, permission denied, inference overload, provider disconnected, network unavailable for AI, retry text reading.

## State table
| State | Controls / message |
|---|---|
| Disabled | Enable voice, text fully usable |
| Loading model | Progress or indeterminate real state, cancel |
| Mic denied | Explain permission; open System Settings; text usable |
| Listening | live indicator, elapsed, stop/discard |
| Transcribing | cancel, no editable fake partial result |
| Awaiting submit | review transcript and send |
| Thinking/tool running | stop voice vs actual assistant cancel clearly distinct |
| Speaking | stop, actual read indicator |
| Interrupted | old audio stopped; ready new request |
| Unsupported expressive | disable style parameter, plain explanation |
| Engine crashed | preserve reply and offer retry/restart on explicit intent |

Accessibility: VoiceOver labels and live region announcements not overlapping TTS, visual status for hearing impairment, keyboard focus, sufficient hit targets, contrast, reduced animation, accessibility font sizing; audio not necessary for any core operation. Keep existing six menus and widget persistence/route semantics. Test actual Mac window sizes, screen changes, minimized/hidden workspace, lock, sleep, headphones, Bluetooth. Auto-read and capture disabled on fresh install.
