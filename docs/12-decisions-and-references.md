# 12 — Architectural decisions and sources
## 12.1 ADR log
| ADR | Decision | Alternatives / consequence |
|---|---|---|
| A01 | Rust core + Swift native UI | Full Swift simpler; Rust+Tauri portable UI but webview; hybrid two languages + typed IPC, macOS-native experience |
| A02 | local-first single daemon/SQLite | no mandatory backend/cloud; one writer and explicit IPC; need lifecycle/recovery |
| A03 | Custom native windows first | WidgetKit system refresh is limited for live monitors; future lightweight WidgetKit extension |
| A04 | Herdr optional adapter | preserve existing workflow, no reimplement multiplexer; version/capability testing required |
| A05 | Distinct task/run/runtime/delivery states | avoid false completion and wrong approval. Extra state machine/UX complexity |
| A06 | Durable events/outbox | reliable replay, version checks and idempotence; unknown external delivery not exactly-once without provider support |
| A07 | Owner-verified approval | fail closed, exact target/options, no auto-approval; unsupported adapters fall back to terminal |
| A08 | External PM then built-in assistant | reuse existing agent/provider; later normalized provider capabilities, no lock-in; explicit scope |
| A09 | Tool registry for functional changes | single application service; registered/excluded tools with tests, not arbitrary shell |
| A10 | Single OS owner, offline-first | simpler than multi-tenant sync; same UID residual threat, authenticated native path for decisions |
| A11 | Minimum macOS 14 proposed, Apple Silicon first | verify actual OS/CPU; Intel optional. No claims before tests |
| A12 | Release manual install then explicit login | no forced OS change, developer-local vs signed/notarized distribution |
| A13 | Design inspired by workflow, independent original UI | MIT reference source may be reused only with notice/attribution, no visual clone |
| A14 | UI displays simulated demo separate from real data | prevents misleading success; real adapter evidence needed |
| A15 | Final product name Alena (daemon alenad, CLI alena) | replaces temporary codename; docs only, no deployed data to migrate |
| A16 | AI governance pack is part of the baseline | AI_RULES.md normative for AI behavior; stricter rule wins on conflict |

Status: A01–A09 conceptual baseline agreed or derived from agreed plan; A10–A14 engineering defaults proposed, confirm/validate as appropriate in Phase 0. Secure owner UI auth transport (XPC/signed identity details) and concrete provider/bridge versions intentionally open until native proof. No production code built by this documentation.

## 12.2 Reference project and facts checked
- [DeskWidgets repository (MIT)](https://github.com/achfairuz/desk-widgets) — project metadata and code inspected previously. Has native SwiftUI/AppKit version plus Tauri cross-platform shell using Python backend. It tracks tasks, reports, PM dialog and Herdr attention. Its read-only other-agent alert differs from direct PM response. Alena is independent, not fork requirement or exact UI copy.
- [DeskWidgets App.swift](https://github.com/achfairuz/desk-widgets/blob/main/Sources/App.swift) — borderless native desktop window approach, verify locally before adapting.
- [DeskWidgets PMDialog.swift](https://github.com/achfairuz/desk-widgets/blob/main/Sources/PMDialog.swift) — provider-specific dialog parsing and origin binding.
- [DeskWidgets AgentAttention.swift](https://github.com/achfairuz/desk-widgets/blob/main/Sources/AgentAttention.swift) — blocked/reported attention; read-only other-agent paths.
- [DeskWidgets CLI skill](https://github.com/achfairuz/desk-widgets/blob/main/skills/deskwidgets/SKILL.md) — structured task reporting pattern, not Alena contract.
- [MIT license](https://github.com/achfairuz/desk-widgets/blob/main/LICENSE) — if reusing source code preserve copyright and permission notice; do not assume ownership of upstream or third-party assets.

## ADR A17 — Owner authentication and direct approval (26 Dec 2026)
- Socket: `alenad.sock` mode 0600 inside a 0700 directory, peer UID checked, token per actor kind. Single instance through an advisory lock.
- Owner tokens are files readable by the owner's own processes, so a token alone cannot prove a human acted. A coding agent running as the same user could read it.
- Therefore approve/select additionally require a P-256 signature from a Secure Enclave key created with `.userPresence` (Touch ID or password). Direct approval is off by default. Reject needs no signature because it only narrows.
- Residual risk: enrollment trusts the first key offered through the owner token; an agent that enrolls before the owner does would hold that trust. Settings shows when direct approval is enabled. Binding enrollment to a code-signature check needs a Developer ID and is not implemented.
- The owner key lives in the database. Restore and erase keep this Mac's key and `direct_approval`; a backup file never supplies them. A process running as the owner can still edit `alena.db` directly: nothing in the database can defend against that, and only a key pinned outside it (which needs a signed app) would.
- Login item: `SMAppService.mainApp`, opt-in. The app starts the daemon; nothing is installed globally.

## ADR A19 — Contract changes found while testing (26 Dec 2026)
- `runs.dispatch` requires `target_fingerprint`: the daemon compares it with the live session, so a confirmation cannot be applied to a different occupant than the one previewed.
- `approvals.decide` takes `confirmation_id` and `signature` (a P-256 signature over the request id, fingerprint, version, decision, option and confirmation id) instead of an opaque `owner_confirmation_token`, so the daemon verifies the owner itself.
- `runs.propose_dispatch` now declares `idempotency_key`. Its schema rejected the key the service requires, so no AI actor could propose.

## ADR A20 — iPhone access over Tailscale (27 Dec 2026)
Owner decision: a paired iPhone may reach the daemon over the owner's Tailscale network. This is the only exception to "no Internet listener".

- **Off by default.** The setting `phone` turns it on; only the owner window can change it.
- **Bound only to this Mac's Tailscale addresses** (100.64.0.0/10 on `utun*`), port 47821; never `0.0.0.0` or a LAN address, and peers outside that range are dropped. No TLS of our own: WireGuard (Tailscale) encrypts and authenticates the network.
- **Pairing** by a QR code holding a one-time code (5 minutes, 5 tries). The phone's P-256 key stays in its Secure Enclave; the Mac keeps the public half and can revoke it.
- **Every request is signed** over device, time, nonce, method and parameters; old, repeated and altered requests are refused.
- **Actor `phone_remote`** gets a fixed list of methods and parameters: tasks (list, read, add manual, complete manual, tick steps of manual tasks), calendar, daily report, and messages to the built-in assistant. No approvals, Claude chats, settings, secrets, MCP, export or deletion. A message from the phone gets the read-only repository tools only with the switch `phone.repo` (owner decision, 29 Dec 2026; off by default) and only for projects allowed on the Mac; the phone reads only conversations it started. If the Mac continues such a conversation, the model answering the phone sees only what that phone wrote and the replies to it (28 Dec 2026), because the Mac part may quote repository files.
- Restoring a backup revokes every paired phone and keeps this Mac's setting.
- **Hands-free talk (29 Dec 2026, owner request):** the app compiles the Mac's voice session (`Voice.swift`, `Microphone.swift`, `TurnTaking.swift`, `LocalVoice.swift`) instead of a second one, so it needs iOS 26. Speech becomes text on the phone, and the phone's Apple voice reads the answer; `voice.*` stays closed to it. `phone.reply` also returns the answer so far (already redacted) and the pieces to read, only for messages of that phone. No background audio: the signing key works only while the phone is unlocked, so locking ends the talk. To feel like a conversation, the phone ends a turn after 0.8 s of quiet (1.8 s after "dan" or "eee"), sends unfinished sentences and allows talking over the answer; the Mac keeps its stricter rules. Prompt version 4 tells the assistant the words were spoken (`channel: phone_talk`).
- **Calls (29 Dec 2026, owner decision):** ChatGPT is the one voice the owner talks to; Claude Code on the Mac does the work.
  - Sound: `phone.hear` takes up to 30 s of 16 kHz sound and returns the words; `phone.say` returns one spoken piece in the voice chosen on the Mac. Both live in memory only. There is no open stream: each piece is one signed request, so a lost network needs no session to repair. Requests may be 2 MiB. Without Whisper on the Mac the phone recognises by itself, and without a local voice the phone's Apple voice reads.
  - The phone decides when somebody speaks, and sends the whole turn so far at the start of each pause. While an answer plays, half a second of voice makes it quieter and is recognised at once; words that are not the answer's own echo stop it.
  - Work: the assistant writes a plan; `phone.work_start` names the question, never the text, and the Mac takes the plan from the stored answer. It needs the switch `phone.work` (off by default), a folder trusted in Chat, and a tap. The same plan never starts twice, also after a crash (`phone_work`, migration 0013). Later plans of the talk go to the same Claude chat.
  - `phone.work` and `phone.work_stop` reach only chats this phone started. The report names the tool Claude asks permission for, not its input; the answer is given on the Mac.
  - The latest report is put into the assistant's runtime context as data (`claude_work`, prompt version 5), so Claude's words, step lines and file names go to the model provider while `phone.work` is on.
- Limits: anyone holding the unlocked phone can use these methods (no extra Face ID step); responses are protected by Tailscale but not separately signed.

## ADR A21 — Findings of the flow audit (28 Dec 2026)
- **Restore keeps this Mac's consents.** Besides the owner key, `direct_approval` and `phone`, a restore keeps the present values of `assistant_repo`, `assistant_allow_writes` and `brainstorm_consent`, and clears `chat_trust`. An old backup must not bring back a permission the owner has withdrawn.
- **`assistant.message` to a named session** (`target_session_id` with `reply_hint: false`, owner window only) goes to that terminal whatever `assistant_mode` is. The app used to switch the mode to `external_pm` to send it, which silently turned the internal assistant off. No other actor gains anything.
- **A chat's `claude` runs in its own process group**, ended with the chat (SIGTERM, then SIGKILL after 3 seconds), so stopping a chat also stops the commands it started.
- **Signing out of ChatGPT wins** over a token refresh that is still on its way.
- **IPC connections have no idle limit** after the handshake; the 10-second handshake limit stays. An idle close made the next write end as "outcome unknown".
- Tool Registry: no tool added or changed; the above alters owner-only paths and process handling.

## 12.3 Technical references (accessed 26 Dec 2026 unless noted)
| Source | What it supports |
|---|---|
| [Herdr Socket API](https://herdr.dev/tui/docs/socket-api/) | NDJSON over local Unix socket, id/result, session.snapshot, events.subscribe, resubscribe+snapshot recovery, no event/snapshot sequence boundary, runtime methods |
| [Herdr CLI reference](https://herdr.dev/tui/docs/cli-reference/) | snapshot/agent/pane commands, runtime status and focus/read operations |
| [Herdr Agent automation](https://herdr.dev/tui/docs/agent-automation/) | agent prompt/wait and blocked/explicit input distinction |
| [Herdr Agents](https://herdr.dev/tui/docs/agents/) | runtime agent recognition not equivalent to business task completion |
| [Apple AppKit](https://developer.apple.com/documentation/appkit) | native windows/panels and SwiftUI hosting |
| [NSWindow.CollectionBehavior](https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct) | Spaces, Mission Control, Stage Manager and fullscreen behavior flags; some flags mutually exclusive |
| [WidgetKit](https://developer.apple.com/documentation/widgetkit) | native system widget extension |
| [WidgetKit refresh policy](https://developer.apple.com/documentation/widgetkit/keeping-a-widget-up-to-date) | system-managed timelines and refresh; cannot guarantee seconds-level update |
| [SMAppService](https://developer.apple.com/documentation/servicemanagement/smappservice) | user-managed login items/agents registration, auth status, macOS 13+ |
| [Keychain](https://developer.apple.com/documentation/security/keychains) | secure local credential storage interfaces |
| [Notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) | Developer ID, hardened runtime, notary workflow, test distribution |
| [MCP tools specification](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) | discoverable schema/tool model and human oversight; pin/verify negotiated version for real implementation |
| [Tauri process model](https://v2.tauri.app/concept/process-model/) | comparison: WKWebView on macOS, not chosen for native UI |

Supplementary implementation references to verify at build time: Rust Cargo workspace docs (https://doc.rust-lang.org/cargo/reference/workspaces.html), Tokio (https://tokio.rs/), SQLx (https://docs.rs/sqlx/), SQLite backup (https://sqlite.org/backup.html), JSON-RPC spec (https://www.jsonrpc.org/specification), Swift concurrency (https://docs.swift.org/swift-book/documentation/the-swift-programming-language/concurrency/).

Web/source docs describe provider capabilities, not proof of installed user Mac release. Record actual versions during Phase 0 and pin dependencies. No specific credentials, device OS revision, provider support, performance metrics or signed installer assumed. Design examples in contracts are authored for Alena and do not copy upstream code.

## Voice engine ADRs (owner approved the plan on 27 December 2026)

The blueprint is in [voice-engine/](voice-engine/). Where it differs from what follows, this wins.

| ADR | Decision | Reason |
|---|---|---|
| AV-ADR02a | Speech-to-text stays Apple on-device `DictationTranscriber` (`id-ID`). Whisper is added only if the owner's Indonesian sentences fail | Local, already working, no download. Superseded for phone calls by AV-ADR02e |
| AV-ADR02b | Microphone audio never reaches the daemon; the voice session state lives in Swift. Rust owns settings, models, the spoken formatter, segmentation and synthesis. No `voice.capture.*`, `voice.session.*` or binary audio channel | Swift owns the audio devices; a second state machine would drift |
| AV-ADR02c | Synthesized PCM returns base64, one segment per `voice.*` read call; never journalled or stored | The existing socket is enough for one segment |
| AV-ADR02e | In phone calls the Mac recognises speech with Whisper large-v3-turbo q5_0 (whisper.cpp through `whisper-rs` 0.16, Metal) in a second `alena-voice-worker` process (`--hear`). Encoder window at least 768 steps, one retry with the full window when the text repeats, and text below 0.58 mean word probability is dropped. Exception to AV-ADR02b: this sound does reach the daemon | Apple got 30 of 223 words wrong on synthetic Indonesian, Whisper 17; shorter windows are faster but repeat sentences; without speech the model invents "Ya." |
| AV-ADR02d | `alena-voice-worker` links sherpa-onnx 1.13.8 with espeak-ng (GPL-3.0). Owner: Alena is for own use; public distribution is BLOCKED until the licenses are reviewed | 2.x dropped espeak-ng, which the model's phonemes need |
| AV-ADR10 | Model: ArboTTS Nina v3 at revision `79ce45d25753e0ab3795199d9b7a9a392e6041ef` (Apache-2.0 per publisher) | CPU real-time factor about 0.05 on the owner's M1 |
| AV-ADR11 | Custom voice (V14) is deferred | Needs consented recordings |

## Voice engine v2 ADRs (owner approved the plan on 28 December 2026)

The design is in [voice-engine-v2/](voice-engine-v2/); progress and evidence in [voice-v2-progress.md](voice-v2-progress.md). Rollback for every row: the switch named there is off by default, and settings of version 1 are upgraded on read with nothing switched on.

| ADR | Decision | Reason and limits |
|---|---|---|
| VOICE-V2-01 | The session stays native Swift and orchestration stays Rust. `ReadAloud` is the only owner of speech output; voice mode lends it its engine | No Pipecat or LiveKit runtime: their event and interruption patterns are enough. One owner means one voice at a time |
| VOICE-V2-02 | Smart Turn v3.2 CPU (`f766f81d3cfdf7737ac64aad813d91bbfd56bf93`, SHA-256 `2bb026316b14a660486a75b1733cd3fbab8c2fd0314dc9af7be49f8cca967e4f`, BSD-2-Clause) runs inside the app, off by default. Features are computed in Swift as the upstream `WhisperFeatureExtractor(chunk_length=8)` does, and checked against it | The microphone never leaves the app. Without the model or with the switch off, 1.5 s of silence ends a turn; Push to talk is unaffected. Speech detection is energy based, not a model |
| VOICE-V2-02b | ONNX Runtime is the `libonnxruntime.a` (1.28.2, MIT) that `sherpa-onnx` 1.13.8 already downloads, with the official C header and a small shim in `apps/macos/Sources/COnnx` | Microsoft's Swift package repository answered 404 on 28 December 2026. Cost: `cargo build` must run before `swift build`, and the path is Apple Silicon only |
| VOICE-V2-03 | Existing per-segment `voice.synthesize` stays; segments are 60 to 180 characters and are rendered one ahead. No new streaming protocol | Nina returns whole segments, so frame events would add nothing |
| VOICE-V2-04 | Nina stays the voice. VoxCPM2 through MLX Audio (4-bit and 8-bit, Apache-2.0) is NO-GO on this Mac | Real-time factor about 1.4, 3 s for a short sentence against 0.11 s, over 6 GB, no streaming in that runtime ([measurements](test-results.md)). Revisit with a faster Mac or runtime |
| VOICE-V2-07 | No experimental Python helper is shipped or built | Follows from VOICE-V2-04; its dependencies stay inside `.voice-lab/` |
| VOICE-V2-05 | The Apple voice replaces a failing local voice only when the owner turned that on, and only for a whole utterance; a failure midway stops with a message | Never two voices in one sentence |
| VOICE-V2-06 | Voice stays local: no cloud speech, no audio stored, diagnostics hold event names and milliseconds only | |
| VOICE-V2-08 | Public distribution stays blocked (GPL espeak-ng, no Developer ID). The ChatGPT adapter is unchanged: the owner decided on 27 December 2026 (AGENTS.md) to use their subscription the way the Codex CLI signs in. It is unofficial and can stop working or get the account restricted; there is no retry and no fallback provider | Voice work does not depend on it and was tested with fake models |

## Voice engine v2.1 ADRs (29 December 2026)

Evidence and open checks: [voice-v2.1-progress.md](voice-v2.1-progress.md).

| ID | Decision | Why |
|---|---|---|
| VOICE-V21-01 | Two owner-only methods are added: `voice.cancel` (by request or utterance) and `voice.warm`. `voice.synthesize` takes optional `request_id` and `utterance_id`; `voice.speak` also returns `pauses`. Older callers are unaffected. Both are denied to the CLI and AI and excluded from the Tool Registry | Closing the connection did not stop synthesis. Cancelling speech never cancels the assistant or anything it did |
| VOICE-V21-02 | A cancelled piece may finish for up to 0.7 s and is thrown away; only then is the worker killed | Nina needs about 0.2 s for a piece and 0.9 s to load again. The answer carries the request id, so the next request cannot read it |
| VOICE-V21-03 | A reply being written is spoken only in pieces that later text cannot change, and all answers are read by one path in the app | Two paths could read an answer twice |
| VOICE-V21-04 | The end of a turn has no single confidence threshold: the needed quiet slides between two pauses with the analyzer's probability, the last words and the speaker's own pauses. Defaults are uncalibrated | One threshold cannot fit both "iya" and a thinking pause; calibration needs consented recordings |
| VOICE-V21-05 | The voice preset goes to the assistant as one word, `voice_style`; what it means stands in the reviewed prompt | No instructions from settings, and no second model request to rewrite speech |
| VOICE-V21-06 | Nina stays. Supertonic 3 is an optional second voice (owner decision, 29 December 2026). The speaker is the optional setting `profile.tts_speaker`, a position in the model's `speakers`; the engine uses the first one when the model has fewer. The worker gets one folder for it and is told speaker and language with each request, so changing speaker loads nothing | Runs in the pinned sherpa-onnx and faster than real time, but takes about 2.7 to 4.5 times as long as Nina per sentence on a busy M1 |

