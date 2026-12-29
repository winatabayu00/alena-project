# Voice Engine v2.1: progress

Start: `ffd0ed4` on `main`. Branch: `feat/voice-v2.1`, local commits only. Gap IDs are those of [voice-engine-v2/01-source-audit-baseline.md](voice-engine-v2/01-source-audit-baseline.md).

Limits set by the owner for this run: no push, merge, install or global dependency; no large model download without consent; Nina v3 stays; no cloud voice; full QA happens separately.

**IMPLEMENTED** means the code is in place, compiles and has the focused check named here. It does not mean verified on a device. **QA_PENDING** names what only a person or a device can check. Nothing was judged by ear in this run. Nina and Supertonic 3 were run in `.voice-lab/` after the owner allowed the downloads.

## M2: conversation

| Task | Gap | Status | What changed | Files | Check | QA_PENDING |
|---|---|---|---|---|---|---|
| M2.1 One streaming path | G07, G01 | IMPLEMENTED | `ReadAloud.follow` reads every answer, typed or spoken, while it is written. The separate final-answer path of voice mode is gone, so an answer cannot be read twice. `SpeechFeed` reconciles the stream, a restart after a tool, and the final text. Another conversation stops the reading. Failures and steps are announced without technical detail | `LocalVoice.swift`, `Voice.swift`, `Assistant.swift` | `testAnAnswerIsSaidOnceHoweverItArrives`, `a_reply_can_be_read_while_it_is_being_written` | A real ChatGPT and Claude stream |
| M2.2 Speech composer | G07 | IMPLEMENTED | `settled` returns only pieces later text cannot change; first piece from 24 characters, later ones 60 to 180, long sentences cut at clauses; abbreviations, initials, dates, ranges, currency, list numbers, tick boxes | `spoken.rs`, `partial.rs` | 9 tests in `spoken.rs`, one cuts a reply at every character | Pronunciation by ear |
| M2.3 Cancellation | G02, G03 | IMPLEMENTED | `voice.cancel` by request or utterance, also when it overtakes the request. Stop halts playback first, then cancels. The worker finishes a cancelled piece for up to 0.7 s and keeps its model, else it is killed; answers carry the request id | `voice.rs`, `worker.rs`, `voice-worker/main.rs`, `LocalVoice.swift` | `engine.rs`, `speech_is_cancelled_by_request_or_utterance_even_before_it_arrives`, `testStopCancelsTheRequestInWorkAndDropsItsAudio` | Stop heard as immediate. With the real worker and Nina, 10 of 10 cancels were followed by the right audio |
| M2.4 Turn detection | G05, G06 | IMPLEMENTED | The pause that ends a turn follows the analyzer's confidence, the last words and earlier pauses of the speaker; one analysis at a time; unfinished, cut or lossy turns are never sent by themselves; `interaction.turn_tuning`; evaluation harness | `TurnTaking.swift`, `Voice.swift`, `TurnEvaluationTests.swift` | Turn tests; the harness on a synthetic tone | Calibration with consented Indonesian recordings. Defaults are proposals, not measured |
| M2.5 Barge-in | G12 | IMPLEMENTED | Sustained sound, two meaningful words or "stop", and not mostly the reply's own words. Echo is dropped, the first words of an interruption are kept. Rules follow the route, also when it changes | `TurnTaking.swift`, `Voice.swift`, `Microphone.swift` | `testTheReplyIsNotHeardAsTheOwnerButTheOwnerCanInterrupt` | Speakers, USB, headphones, Bluetooth |
| M2.6 Lifecycle | G01, G16 | IMPLEMENTED | Hardware behind `Microphone`, `SpeechOutput` and `SpeechBackend`; injectable clock and route; one heartbeat for limits, silence and permission; bounded finalizing | `Microphone.swift`, `Voice.swift`, `LocalVoice.swift` | `VoiceSessionTests` (10) | Sleep, lock, device change, permission withdrawn |

Faults found and fixed on the way: a stopped turn left its start time behind, so the next session could be cut at once; push to talk threw the words away after 8 seconds of thinking; a question asked again while the assistant was already working could repeat its actions; a spoken message that failed to send was lost; "Rp1,5 juta" was read as "satu koma lima rupiah juta"; `- [ ]` and `- [x]` were read the same.

## M3: natural voice

| Task | Gap | Status | What changed | QA_PENDING |
|---|---|---|---|---|
| M3.1 Nina stays | G10 | IMPLEMENTED | Same pinned model and settings | |
| M3.2 Natural speech | G10 | IMPLEMENTED | Pauses by punctuation (clause, colon, sentence, question, paragraph). Ambiguous dates and figures stay as written. No filler words, no extra model request | Listening |
| M3.3 Personality | G10 | IMPLEMENTED | The preset reaches the assistant as `voice_style` (prompt version 3) and shapes wording and sentence length; it also sets speed, pause and rhythm | Whether wording fits, with a real model |
| M3.4 Lighter expressive TTS | G15 | IMPLEMENTED | Supertonic 3 can be installed in Settings, off until the owner does so and picks it; its 10 speakers and Nina and the Apple voice share one picker (`profile.tts_speaker`). It speaks with 5 steps. Its expression tags are not used | Listening; the picker on screen |
| M3.5 Capabilities | G15 | IMPLEMENTED | Languages, sample rate, speed, pause, emotion, pitch, style, streaming, stopping midway and warm-up per model; readiness and worker counts in `voice.capabilities` | |
| M3.6 Settings | G10 | IMPLEMENTED | Who speaks and whether it is ready, what the voice cannot do, controls only for what it can. The Apple voice now follows speed and pauses. No migration needed: the one new field is optional | Screen and VoiceOver |

### Candidates for M3.4 (read on 29 December 2026 from model cards and repositories)

| Candidate | Licence (code / weights) | Size and runtime | For | Against |
|---|---|---|---|---|
| [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) | MIT / BigScience Open RAIL-M | about 99M parameters; int8 archive 129 MB; ONNX, sherpa-onnx since 1.13.2 | Lists Indonesian; runs in the sherpa-onnx we have; tags such as laugh and breath | Development ended, repository archived; no true streaming; vendor chart shows 2.0 GiB peak memory; tags in Indonesian not verified |
| [Libra-TTS](https://huggingface.co/Ekam/Libra-TTS) | Apache-2.0 / Apache-2.0 | 307M plus a 114M codec; MLX and ONNX | Lists Indonesian; 12 styles | No sherpa-onnx support found; about 2 GB on an M5 Max; streaming not documented |
| [ZONOS3-Mini](https://huggingface.co/Zyphra/ZONOS3-Mini) | MIT / Apache-2.0 | 897M (100M active); MLX, ggml | Lists Indonesian; emotion, pace, streaming | A new runtime for Alena; no Apple Silicon figure found |

Failed on language: Supertonic 1 and 2, Kokoro, KittenTTS 0.8, Kyutai Pocket TTS, Chatterbox Multilingual, Qwen3-TTS, NeuTTS. Failed on licence, weight or quality: Piper `id_ID` (non-commercial data, same kind of model as Nina), MMS `ind` and F5-TTS Indonesian (non-commercial), Chatterbox Indonesian (about 3.2 GB).

No candidate has published figures for an M1, and none is known to sound better than Nina.

#### Supertonic 3 measured on this Mac (29 December 2026)

Apple M1, 2 threads, sherpa-onnx 1.13.8, int8 archive (SHA-256 as published by the release), Indonesian, 12 sentences twice after a warm round. Other programs kept the Mac busy (load average about 30 to 60 on 8 cores), so the figures are ranges over the runs and worse than on a quiet Mac.

| Voice | p50 per sentence | p95 | Synthesis time / audio time | Peak resident memory |
|---|---|---|---|---|
| Nina v3 | 0.20 to 0.39 s | 0.43 to 1.11 s | 0.06 to 0.14 | 297 to 374 MB |
| Supertonic 3, 5 steps | 0.89 to 1.16 s | 1.52 to 3.08 s | 0.20 to 0.31 | 279 to 418 MB |
| Supertonic 3, 8 steps | 1.67 to 2.07 s | 2.48 to 5.68 s | 0.39 to 0.52 | 343 to 400 MB |

Supertonic is faster than real time but takes about 2.7 to 4.5 times as long as Nina at 5 steps (p50), so the first sound of an answer would come later. The 2.0 GiB of the vendor chart was not seen with the int8 files. Voices 0 to 4 have the higher pitch and 5 to 9 the lower. Tags, long texts and mixed Indonesian and English were not judged.

On 29 December 2026 the owner asked for these voices too, and for a way to change voice. Nina is not replaced.

## M4: production

| Task | Gap | Status | What changed | QA_PENDING |
|---|---|---|---|---|
| M4.1 Performance | G08 | IMPLEMENTED | Sound is queued in half-second slices checked in seconds and bytes before each one; decoding and hashing left the main and async threads; `voice.warm`; `worker_idle_unload_seconds` now works; at most 8 requests wait; the turn model is hashed again only when its file changed | Timings on the real app |
| M4.2 Diagnostics | G09 | IMPLEMENTED | 200 events on one clock from microphone to playback, worker counts; the screen says that neither playback time is what the ear hears. Names and numbers only | Compare with a recording of the speaker |
| M4.3 Models | G11 | IMPLEMENTED | **Check and repair**, phoneme data hashed, activation undone if the installed copy does not check out, leftovers of a killed download removed | Cancel and repair a real download |
| M4.4 Security | | IMPLEMENTED | Links instead of model files refused; sample rate, size and half samples checked on both sides; answers to other requests refused; new methods denied to CLI and AI | |
| M4.5 Packaging | G13 | IMPLEMENTED (script) | `scripts/check-package.py`: files, architecture, signature, no model in the bundle, clean start, upgrade of version 1 settings | The signed bundle: only `target/debug` was checked |

Two limits on queued sound are exceptions on purpose: one decoded piece (at most 4 MiB of samples) waits outside the queue, and with the Apple voice one whole piece may be queued at once, because macOS renders it faster than it is spoken.

Older model revisions are not kept for rollback. Recovery is **Check and repair**, or remove and install again: the build pins the revision and its hashes, so an older build installs its own.

## Blocked or for the owner

- Consented, labelled Indonesian recordings for `TurnEvaluationTests`.
- Public distribution: GPL espeak-ng, no Developer ID, no notarization.
- Push, merge and installing the new build.

## Rollback

Nothing is installed and `main` is unchanged: leave or delete the branch. Settings saved by this version stay readable by an older build, but it refuses to save them again while `tts_speaker` (set by picking a voice) or `turn_tuning` (set by hand) is there. An older daemon ignores the extra `espeak` entry in a model manifest.
