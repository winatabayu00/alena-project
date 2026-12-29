# Voice engine status

Latest work, with evidence and open checks: [voice-v2.1-progress.md](voice-v2.1-progress.md). Blueprint: [voice-engine/](voice-engine/). Decisions: [12-decisions-and-references.md](12-decisions-and-references.md). Status words as in [IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md).

| ID | Feature | Status | Evidence, gap and next action |
|---|---|---|---|
| V01 | Speak and stop a final reply | IN_PROGRESS | Speaker button, `voice.speak`; playback not heard by the owner yet |
| V02 | Local engine, verified model, offline | IMPLEMENTED_VERIFIED | `crates/voice` tests; real download and synthesis (`tests/real.rs`) |
| V03 | Indonesian and mixed-language normalization | IMPLEMENTED_VERIFIED | `spoken.rs` golden tests; pronunciation needs a listener |
| V04 | Personality presets | IN_PROGRESS | Presets set speed, pauses and rhythm, and since v2.1 the assistant's wording; not judged by a listener |
| V05 | Voice settings, auto-read, test voice, text fallback | IN_PROGRESS | Settings > Voice, auto-read opt-in; not tried by the owner yet |
| V06 | Helper isolation, restart, bounded buffers | IMPLEMENTED_VERIFIED | `crates/voice/tests/engine.rs` |
| V07 | Streaming text to audio | IN_PROGRESS | Since v2.1 one path for typed and spoken questions, tested with a fake model and speaker; real provider streams and audible playback not checked |
| V08 | Push-to-talk, local STT, editable transcript | IN_PROGRESS | Transcript lands in the message box, 30 s cap; microphone not exercised |
| V09 | Submit through `assistant.message` | IN_PROGRESS | Both modes send through it; not tried on screen |
| V10 | Context consent and conversation binding | IN_PROGRESS | Existing assistant rules apply |
| V11 | Diagnostics, benchmark, model manager | IN_PROGRESS | `voice.capabilities`, model install, repair and remove, 24-sentence benchmark, timings in Settings > Voice |
| V12 | Hands-free, end of turn, barge-in | IN_PROGRESS | Explicit start/end, separate opt-ins for auto-submit and barge-in, 30 s limit per turn, echo and unfinished turns held back (tested with a fake microphone); needs microphone, speakers and Bluetooth tests |
| V13 | Native emotion and prosody | UNSUPPORTED | No Indonesian expressive model found with an open licence and a local CPU ONNX build (one search, 28 December 2026); no emotion or pitch control is shown |
| V14 | Custom voice profile | DEFERRED_P3 | Owner decision |
| V15 | Bundled release, rollback, license list | IN_PROGRESS | Worker, `Cargo.lock` and `THIRD_PARTY.md` in the bundle; one pinned model revision, so rollback is remove and reinstall; no notarization (no Developer ID), public distribution blocked by GPL |

## Differences from the blueprint found while building M1

- Settings live in the existing `settings` table under `voice`; no new migration.
- `voice.cancel` came in v2.1. No `voice.stop`, `voice.preview` or `voice.models.activate`: playback is stopped in the app, the sample uses `voice.synthesize`, and choosing a voice is a settings update.
- Model downloads run inside one call; since v2 they show bytes received and can be cancelled (`voice.models.cancel`).

## Voice engine v2 gaps (design: [voice-engine-v2/](voice-engine-v2/))

"Tested" means automated tests or a measurement. Nothing here was tried with a microphone or speakers.

| Gap | What changed | State |
|---|---|---|
| G01, G16 | One owner of speech output with a generation per utterance; work of an earlier mic session is ignored | Built; not tested on a device |
| G02 | A cancelled or failed synthesis kills the worker; it is reused only after a whole reply | Tested |
| G03 | Stop invalidates first; late audio is dropped. Since v2.1 the daemon cancels too; the model itself cannot stop midway, so its piece is thrown away or its worker killed | Tested with a fake worker |
| G04 | No silent change to the Apple voice; an explicit switch, whole utterances only | Built; settings v2 upgrade tested |
| G05 | Push to talk, Review first, Hands-free; each turn handed over once | Turn rules tested; recogniser behaviour not |
| G06 | Smart Turn v3.2 in the app, off by default | Features and output match the upstream analyzer; Indonesian accuracy not measured |
| G07 | Segments of 60 to 180 characters that stay stable as a reply grows | Tested |
| G08 | Playback queue bounded in seconds and bytes, microphone stream bounded, PCM checked before decoding | Partly tested |
| G09 | Timing-only diagnostics in Settings > Voice | Built |
| G10 | Conversational wording in assistant prompt v2 | Not judged by a listener |
| G11 | Download progress and cancel | Built; cancelling a real download not tried |
| G12 | Talk-over needs sustained sound plus words, and a built-in, USB or Bluetooth output | Route rule tested; echo and false triggers not |
| G13 | Third-party list updated; public distribution still blocked (GPL) | Open |
| G14 | ChatGPT adapter unchanged, recorded in ADR VOICE-V2-08 | Owner decision |
| G15 | VoxCPM2 4-bit and 8-bit measured | NO-GO: too slow and too large for this Mac |
| G17 | Latency and listening on the real app | NOT RUN |

## For the owner to check (BLOCKED until tried)

- [ ] The local voice sounds natural and pronounces Indonesian and English words acceptably.
- [ ] Dictation of your own voice is accurate enough.
- [ ] Microphone permission, then **Talk**, **Done**, edit, **Send**.
- [ ] Hands-free with speakers: the Mac does not interrupt itself; **Interrupt** and talking over work.
- [ ] Bluetooth headset, and unplugging a device while talking.
- [ ] Sleep and screen lock close the microphone.
- [ ] A real ChatGPT or Claude reply starts being read before it is finished.
- [ ] VoiceOver on the new controls.
- [ ] Review first and Hands-free with Indonesian pauses and "eee", Smart Turn off and on.
- [ ] Stop is heard as immediate; the speaker button during voice mode plays one voice only.
- [ ] Cancel a model download halfway, then install again.
- [ ] Notarization and public distribution (needs a Developer ID and a licence review).
