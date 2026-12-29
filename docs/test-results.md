# Test results

Recorded 26 Dec 2026, branch `feat/close-gaps`. Machine: macOS 27.3 arm64, Rust 1.100.1, Swift 6.4.4, Xcode 27.3, Herdr 0.9.5.

Run `scripts/test.sh` for the functional checks; `ALENA_UI_TESTS=1 scripts/test.sh` adds the UI tests, run only when the owner asks. There is no CI.

| Suite | Result |
|---|---|
| `cargo test --workspace` | 96 passed |
| `swift test` (real `alenad`) | 10 passed |
| XCUITest: add and relaunch, widget checkbox, settings, six menus with a kept draft, brainstorm | 5 passed. Runs sometimes fail to start with "Timed out while enabling automation mode"; a rerun passed |
| `scripts/smoke.py` (real Herdr, stand-in agent process) | passed |
| Real Claude Code brainstorm in a throwaway folder | asked a question, proposed two tasks, created none, wrote no file |
| `ALENA_OUT=<folder> scripts/package.sh` | `.app`, `.dmg`, SHA-256 verified; bundled daemon and CLI ran |

Statuses: **Pass** = an automated test or recorded run shows it. **Partial** = only the named part is shown. **Not tested** and **Blocked** are not passes.

## Acceptance (docs/11 §11.2 and the added QA41–QA45)
| ID | Status | Evidence or gap |
|---|---|---|
| QA01 | Pass | XCUITest first run; `ai18` no model call. The network was not physically cut. |
| QA02–QA03 | Pass | `core::qa01_03`, XCUITest relaunch |
| QA04–QA06 | Pass | `agents::qa04_05`, `qa06` |
| QA07–QA08 | Pass | `core::qa07`, `qa08` |
| QA09 | Partial | `ipc::qa09` replay and future cursor; pruned-history gap not tested |
| QA10 | Partial | offline and unverified protocol; missing Herdr install not tested |
| QA11 | Not tested | two sessions with equal pane labels |
| QA12 | Partial | snapshot refresh; a real `events_lost` not produced |
| QA13–QA16 | Pass | `agents::qa13*`, `qa14_22`, `qa15_16`, `herdr::refusals*`; real Claude Code blocked target refused |
| QA17 | Partial | stored fields tested; wording on screen not reviewed by a person |
| QA18 | Pass | `agents::qa18_38` |
| QA19 | Partial | changed fingerprint and ended run; expiry by time not tested |
| QA20 | Not tested | target change between decision and delivery |
| QA21 | Partial | second decision refused; no true concurrent race |
| QA22–QA23 | Pass | `agents::qa14_22`, `qa23`; smoke consumes a decision once |
| QA24 | Pass | `agents::qa17_24`; dialog parsing not built |
| QA25 | Not tested | answered in the original terminal while shown |
| QA26–QA28 | Pass | `ai::qa26`, `ai01_04_12_19`, `ai14_29` |
| QA29 | Partial | `core::qa29_41`; DST change and reopened counts not tested |
| QA30 | Pass | `core::qa30*` |
| QA31 | Partial | damaged backup and upgrade; crash during migration not tested |
| QA32–QA34 | Not tested | permission dialogs, multiple displays, Spaces, full screen: needs a person |
| QA35 | Partial | controls have labels used by XCUITest; VoiceOver, reduce motion, contrast not checked |
| QA36 | Partial | `.app` and `.dmg` built and launched from `dist`; install and uninstall not done |
| QA37 | Blocked | no Apple Developer ID: not notarized |
| QA38 | Partial | unsigned and wrong-key decisions refused with a software key; Secure Enclave with Touch ID not exercised. **Release blocker.** |
| QA39 | Pass | `ipc::qa39` |
| QA40 | Partial | services tested; Calendar permission, Git view and a real model call not tested |
| QA41 | Partial | timezone change tested; Mac sleep not |
| QA42 | Pass | `apps/daemon/tests/single.rs` |
| QA43 | Partial | SQLite full error keeps data; UI message not checked |
| QA44–QA45 | Pass | `core::qa44`, `ipc::socket_is_private*` |

## AI cases (docs/13 §13.6)
| Status | Cases |
|---|---|
| Pass | AI01, AI02, AI04–AI08, AI10–AI23, AI25–AI27, AI29, AI30 |
| Partial | AI03 (replay deduplicated; ambiguous wording is model behavior), AI09 (AI roles denied; no chat or notification confirmation path exists) |
| Not tested | AI24 policy/registry version mismatch (fails closed in code), AI28 (no progress percentage exists to fabricate) |

All model behavior was scripted by a fake provider. No real model was called.

## Real providers
| Check | Status |
|---|---|
| Claude Code 2.1.358 detected through Herdr, `blocked` state, dispatch refused | Pass |
| Claude Code (Haiku) added the printed `claude mcp add` command and listed the test workspace and task through MCP | Pass; read tools only, task creation and dispatch proposal not exercised |
| Claude Code (Haiku) receives a task, sends progress and completion reports; task stops at `awaiting_review` | Pass, after the owner approved trusting a throwaway folder. Decision requests not exercised |
| Anthropic API assistant | Blocked: needs the owner's API key and incurs cost |

## Performance (docs/11 §11.3), daemon only
`python3 -I scripts/bench.py 60`, release build, 5100 tasks, 100 workspaces, no agents:

| Metric | Measured | Goal |
|---|---|---|
| complete a task and read it back, p95 | 1.5 ms | ≤ 150 ms |
| `snapshot.get`, p95 | 5.6 ms | none |
| restart after kill to first snapshot | 275 ms | ≤ 5 s |
| idle RSS after 60 s | 9.2 MiB | combined ≤ 200 MiB |
| idle CPU after 60 s | 0.0% | combined < 2% |

Not measured: app cold start, UI latency, app memory and CPU, 100k events, 10 agents, 10-minute idle.

## Visual review (UI blueprint)
macOS 27.3, dark, widgets rendered offscreen from the app's own panels and compared with the reference image.

| Item | Status |
|---|---|
| Alena labels, dark teal and mint, three columns | Pass |
| Primary button, status pills, default positions | Pass in the offscreen render |
| Status pill, hover, on-desktop transparency and shadows | Not checked on a real screen |
| Keyboard, VoiceOver, Reduce Motion, contrast, second display | Not checked: needs a person |

Deviations: SF Symbol `bird` stands in for the brand mark; the Today widget keeps a quick-add field; agent pills use Alena's state names.

## Independent review
A separate reviewer examined the branch and reported 2 critical, 15 important and several minor findings. Core findings were reproduced as failing tests (`crates/application/tests/review.rs`) and then fixed. Swift findings are fixed by code and a build; they have no automated test.

Still open:
- Blueprint 1.1 menus: two-row layout on a narrow screen, VoiceOver, Spaces and multi-display were not checked on a device; the Plan to Report views were compared by snapshot for Plan, Delegate and Report only.
- Touch ID, display unplug, notification clicks and layout profiles were not exercised on a real device.
- Reconcile and the Decision sheet's "Open terminal" have no UI test: they need a live agent.

## Voice worker spike (27 December 2026)

Apple M1, 16 GB, macOS 27.3. `alena-voice-worker` release build, sherpa-onnx 1.13.8, two threads, ArboTTS Nina v3 FP32 at `79ce45d`, both SHA-256 values matching the model card. Measured through the worker pipe, not through app playback.

| Measure | Value |
|---|---|
| Cold start to first audio | 0.86 s |
| Warm synthesis, 4.1 s sentence, 20 runs | p50 0.21 s, p95 0.22 s |
| Real-time factor | 0.05 to 0.21 |
| Worker resident memory | 298 MB |

Not measured: naturalness and pronunciation (needs a listener).

## Voice, 24-sentence benchmark (28 December 2026)

Same Mac and model, release worker, through `Engine` (`crates/voice/tests/real.rs`), one warm worker. One run.

| Measure | Value |
|---|---|
| Time to a whole segment | p50 0.143 s, p95 0.185 s, max 0.212 s |
| Real-time factor | 0.064 |

Target p95 ≤ 0.5 s met for synthesis. Not measured: delay until the speaker actually plays, and stop latency (needs the app and a listener).

## Voice v2: Nina against VoxCPM2, and Smart Turn (28 December 2026)

Apple M1, 16 GB, macOS 27.3. The Mac was in ordinary use and swapping (11.7 of 12 GB swap in use after the runs), so figures may be worse than on an idle Mac. One run each.

| Measure | Nina v3 (sherpa-onnx 1.13.8) | VoxCPM2 4-bit | VoxCPM2 8-bit |
|---|---|---|---|
| Load | with first segment | 4.4 s | 1.6 s (files cached) |
| First segment | 1.46 s from cold | 5.7 s after load | 2.4 s after load |
| Short sentence, warm p50 / p95 | 0.11 / 0.15 s (24 sentences) | 2.89 / 4.91 s (20 runs) | 3.04 / 4.16 s |
| Medium sentence, p50 / p95 | not separate | 6.71 / 10.54 s | 7.68 / 8.83 s |
| Real-time factor | 0.049 | 1.36 to 1.41 | 1.41 to 1.48 |
| Peak memory | 298 MB (27 December) | 6.2 GB (MLX) | 6.5 GB (MLX) |
| Sound before the segment is finished | no | no | no |

VoxCPM2: `mlx-audio` 0.6.13, `mlx` 0.33.0, `mlx-community/VoxCPM2-4bit` at `dc9e5c1` (SHA-256 `25bddc99…8acee`) and `-8bit` at `d527258` (`c07c59ac…4a72f`), voice design prompt, 10 steps. Scripts, lock file and 16 audition WAVs are in `.voice-lab/` (not committed). Nobody has listened to them.

Smart Turn v3.2: the Swift features match `WhisperFeatureExtractor(chunk_length=8)` within 0.002 on sampled points, and the probability matches the Python runtime within 0.02 on one synthetic signal. One analysis took 93 ms in a release build (169 ms debug). Not measured: accuracy on Indonesian speech.

## Audit fixes (28 December 2026)

Branch `fix/audit-findings`, Apple M1, macOS 27.3, Rust 1.100.1, Swift 6.4.4, Herdr 0.9.5, Git 2.56.1. The Mac was busy with other builds (load 20 to 30).

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | clean |
| `cargo test --workspace --offline --locked --no-fail-fast` | 163 passed, 1 ignored (`the_pinned_voice_installs_and_speaks`, which downloads 70 MB) |
| `swift test --package-path apps/macos` | 31 passed, none skipped |
| `python3 -I scripts/smoke.py` (real Herdr, stand-in agent process) | passed |
| `agents`, `ai`, `chat`, `review` and `phone` tests, six more runs, because sends now happen in the background | 79 passed each time |
| iPhone app sources against the iOS simulator SDK | type-check only |

Every fix has a test that fails without it, except the iPhone voice, the limit of 1000 files in one `repo_git` diff, the model file that left Git, and the removal of unused types. Redaction compared with the old version on this repository (2.5 MB): about five times faster, 16 lines readable again and 53 more lines hidden, none of the 16 a secret.

Not run: the UI tests (`ALENA_UI_TESTS=1`), the app on an iPhone, a real ChatGPT sign-in, and a real slow Herdr.

## Voice v2.1 (29 December 2026)

Apple M1, macOS 27.3, branch `feat/voice-v2.1`. No microphone, speaker or real assistant account was used.

| Command | Result |
|---|---|
| `scripts/test.sh` | Exit 0: Rust 170 passed, 1 ignored (`the_pinned_voice_installs_and_speaks`, which downloads 70 MB); Swift 49 run, 1 skipped (`testLabelledRecordings`, needs recordings), 0 failed; `SMOKE OK` |
| `python3 -I scripts/check-package.py target/debug` | Clean start and upgrade of version 1 voice settings passed; the signed app was not checked |
| `ALENA_TURN_FIXTURES=… swift test --filter testLabelledRecordings` | Runs on one synthetic tone; says nothing about speech |

Not run: UI tests (`ALENA_UI_TESTS=1`), a release build and package.

With Nina and the release `alena-voice-worker`, by a lab program outside the repository: a 7.4 s sentence was cancelled after 1, 20, 60, 120 and 200 ms, in two rounds. The next request got its own audio 10 of 10 times, with no failures. On the busy Mac one round killed 3 workers and the next audio took up to 4.5 s; the other killed none and took at most 0.83 s.

## iPhone hands-free talk (29 December 2026)

Apple M1, macOS 27.3, Xcode 27.3, branch `feat/iphone-hands-free`. No iPhone, microphone, speaker or real assistant account was used.

| Check | Result |
|---|---|
| `scripts/test.sh` (format, clippy, Rust and Swift tests, iPhone build, smoke test with real Herdr) | passed: 171 Rust tests, 1 ignored (voice model download); 54 Swift tests, 1 skipped (needs labelled recordings or a model) |
| iPhone app compiled and linked for a real device (`iphoneos` 27.3, unsigned) | passed, now part of `scripts/test.sh` |
| New tests: `a_phone_hears_its_answer_while_it_is_being_written`, `PhoneTalkTests` (5: growing answer, lost connection, order, unconfirmed message, refusal, change of project) | passed |

Not run: the app on an iPhone (microphone, echo, Bluetooth, Tailscale, dictation download), the UI tests (`ALENA_UI_TESTS=1`).

## Choice of voice, Supertonic 3 (29 December 2026)

Apple M1, macOS 27.3, branch `feat/voice-choice` (on top of `feat/iphone-hands-free`).

| Check | Result |
|---|---|
| `scripts/test.sh` | Exit 0: 172 Rust tests passed, 2 ignored (they need voice models); 55 Swift tests, 2 skipped (recordings and the Smart Turn model); iPhone build; `SMOKE OK` |
| `supertonic_installs_and_changes_speaker` with the release worker and the pinned archive | Passed: installed, two speakers gave different audio without a new worker start, and a cancelled request left nothing behind. First sentence 2.9 s with loading, the next 0.5 s, on a busy Mac |

Not run: the picker on screen, the UI tests (`ALENA_UI_TESTS=1`), the download from GitHub inside the app, and any judgement of the sound.

## Phone calls: Whisper on the Mac, plans to Claude (29 December 2026)

Apple M1, 16 GB, macOS 27.3, branch `feat/phone-call`, Mac under everyday load. The speech is synthetic (macOS voice Damayanti): 24 clean and noisy telephone-band recordings of 12 sentences and 8 recordings of others, 223 words. It says nothing certain about the owner's own voice.

| Check | Result |
|---|---|
| `cargo fmt --check`, clippy, `cargo test --workspace --locked` | passed: 184 tests, 3 ignored (they need models) |
| `swift test` | passed: 64 tests, 1 skipped (needs labelled recordings) |
| iPhone app for a real device, unsigned | built |
| `scripts/smoke.py` with real Herdr | `SMOKE OK` |
| Pinned Whisper file through the real engine and release worker | installed, loaded in about 9 s, heard a sentence three times, returned nothing for silence |
| Wrong words: Apple dictation / Whisper q5, window 768 | 30 / 17 of 223 |
| Time per sentence, Whisper worker | median 1.03 s, 90 % within 1.05 s, longest 3.71 s; 16.5 s of speech in 1.91 s. The target of 0.7 s is missed |
| Shorter windows (512, or the length of the speech + 256) | 0.5 to 0.6 s, but up to 6 of 32 sentences repeated themselves |
| Mean word probability | at least 0.66 for spoken words, down to "Ya."; at most 0.50 for noise. Hence the limit 0.58 |

Not run: a call on a real iPhone (microphone, echo, Bluetooth, talking over an answer, delay over a mobile network), a plan sent to a real Claude from the phone, the Whisper download inside the app, and the UI tests (`ALENA_UI_TESTS=1`).
