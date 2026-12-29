# Voice Engine v2.1: progress

Start: `ffd0ed4` on `main`. Branch: `feat/voice-v2.1`. Gap IDs are those of [voice-engine-v2/01-source-audit-baseline.md](voice-engine-v2/01-source-audit-baseline.md).

Limits set by the owner for this run: no push, merge, install or global dependency; no large model download without consent; Nina v3 stays; no cloud voice; full QA happens separately.

Status: `[ ]` open, `[x]` implemented (not the same as verified), `BLOCKED: why`.

- [ ] M2.2 Speech composer (`crates/application/src/spoken.rs`)
- [ ] M2.3 Cancellation, daemon side (`voice.cancel`, `voice.warm`, worker supervisor)
- [ ] M2.1 One streaming speech path (`LocalVoice.swift`, `Voice.swift`, `Assistant.swift`)
- [ ] M2.3 Cancellation, app side
- [ ] M2.4 Adaptive turn detection and evaluation harness
- [ ] M2.5 Barge-in: echo check, routes
- [ ] M2.6 Session lifecycle, injectable microphone, clock, output and synthesis
- [ ] M3.2 Natural speech rules
- [ ] M3.3 Presets change wording, pauses and rhythm
- [ ] M3.4 Lightweight expressive TTS research
- [ ] M3.5 Provider capabilities
- [ ] M3.6 Voice settings
- [ ] M4.1 Performance limits
- [ ] M4.2 Diagnostics
- [ ] M4.3 Model management
- [ ] M4.4 Security review
- [ ] M4.5 Packaging check script
- [ ] Documentation and final gate
