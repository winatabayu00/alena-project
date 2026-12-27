# Voice engine status

Blueprint: [voice-engine/](voice-engine/). Decisions: [12-decisions-and-references.md](12-decisions-and-references.md). Status words as in [IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md).

| ID | Feature | Status | Evidence, gap and next action |
|---|---|---|---|
| V01 | Speak and stop a final reply | IN_PROGRESS | Speaker button, `voice.speak`; playback not heard by the owner yet |
| V02 | Local engine, verified model, offline | IMPLEMENTED_VERIFIED | `crates/voice` tests; real download and synthesis (`tests/real.rs`) |
| V03 | Indonesian and mixed-language normalization | IMPLEMENTED_VERIFIED | `spoken.rs` golden tests; pronunciation needs a listener |
| V04 | Personality presets | IN_PROGRESS | Presets set speed and pause only; wording is not changed |
| V05 | Voice settings, auto-read, test voice, text fallback | IN_PROGRESS | Settings > Voice, auto-read opt-in; not tried by the owner yet |
| V06 | Helper isolation, restart, bounded buffers | IMPLEMENTED_VERIFIED | `crates/voice/tests/engine.rs` |
| V07 | Streaming text to audio | IN_PROGRESS | Partial reply from both providers (`tests/voice.rs`, fake model); real provider streams and audible playback not checked |
| V08 | Push-to-talk, local STT, editable transcript | IN_PROGRESS | Transcript lands in the message box, 30 s cap; microphone not exercised |
| V09 | Submit through `assistant.message` | IN_PROGRESS | Both modes send through it; not tried on screen |
| V10 | Context consent and conversation binding | IN_PROGRESS | Existing assistant rules apply |
| V11 | Diagnostics, benchmark, model manager | IN_PROGRESS | `voice.capabilities`, model install and remove, 24-sentence benchmark; no diagnostics screen |
| V12 | Hands-free, end of turn, barge-in | IN_PROGRESS | Explicit start/end, separate opt-ins for auto-submit and barge-in, 30 s utterance and silence limits, half duplex without echo cancellation; needs microphone, speakers and Bluetooth tests |
| V13 | Native emotion and prosody | UNSUPPORTED | No Indonesian expressive model found with an open licence and a local CPU ONNX build (one search, 28 December 2026); no emotion or pitch control is shown |
| V14 | Custom voice profile | DEFERRED_P3 | Owner decision |
| V15 | Bundled release, rollback, license list | IN_PROGRESS | Worker, `Cargo.lock` and `THIRD_PARTY.md` in the bundle; one pinned model revision, so rollback is remove and reinstall; no notarization (no Developer ID), public distribution blocked by GPL |

## Differences from the blueprint found while building M1

- Settings live in the existing `settings` table under `voice`; no new migration.
- No `voice.stop`, `voice.preview` or `voice.models.activate`: playback is stopped in the app, the sample uses `voice.synthesize`, and choosing a voice is a settings update.
- Model downloads run inside one call with an indeterminate progress indicator; they cannot be cancelled.

## For the owner to check (BLOCKED until tried)

- [ ] The local voice sounds natural and pronounces Indonesian and English words acceptably.
- [ ] Dictation of your own voice is accurate enough.
- [ ] Microphone permission, then **Talk**, **Done**, edit, **Send**.
- [ ] Hands-free with speakers: the Mac does not interrupt itself; **Interrupt** and talking over work.
- [ ] Bluetooth headset, and unplugging a device while talking.
- [ ] Sleep and screen lock close the microphone.
- [ ] A real ChatGPT or Claude reply starts being read before it is finished.
- [ ] VoiceOver on the new controls.
- [ ] Notarization and public distribution (needs a Developer ID and a licence review).
