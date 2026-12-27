# Voice engine status

Blueprint: [voice-engine/](voice-engine/). Decisions: [12-decisions-and-references.md](12-decisions-and-references.md). Status words as in [IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md).

| ID | Feature | Status | Evidence, gap and next action |
|---|---|---|---|
| V01 | Speak and stop a final reply | NOT_STARTED | |
| V02 | Local engine, verified model, offline | IN_PROGRESS | Worker synthesizes from the pinned model; no model store yet |
| V03 | Indonesian and mixed-language normalization | NOT_STARTED | |
| V04 | Personality presets | NOT_STARTED | |
| V05 | Voice settings, auto-read, test voice, text fallback | NOT_STARTED | |
| V06 | Helper isolation, restart, bounded buffers | IN_PROGRESS | Separate process; no supervisor yet |
| V07 | Streaming text to audio | NOT_STARTED | |
| V08 | Push-to-talk, local STT, editable transcript | IN_PROGRESS | Apple STT exists (`Voice.swift`); no editable preview |
| V09 | Submit through `assistant.message` | IN_PROGRESS | Existing Talk sends; not reworked |
| V10 | Context consent and conversation binding | IN_PROGRESS | Existing assistant rules apply |
| V11 | Diagnostics, benchmark, model manager | NOT_STARTED | |
| V12 | Hands-free, end of turn, barge-in | IN_PROGRESS | Existing Talk has barge-in and silence end; no explicit modes |
| V13 | Native emotion and prosody | NOT_STARTED | |
| V14 | Custom voice profile | DEFERRED_P3 | Owner decision |
| V15 | Bundled release, rollback, license list | NOT_STARTED | |
