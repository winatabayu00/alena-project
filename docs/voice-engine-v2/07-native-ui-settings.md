# 07 — Native UI and settings

Preserve existing SwiftUI design and voice panel. No unrelated redesign. Actual state drives UI and animations, never fake progress.
| State | Display | Action |
|---|---|---|
| Idle | mic/read aloud entry | start |
| Listening | real mic indicator, partial transcript | finish/release/cancel |
| Thinking pause | "Mendengarkan..." | finish manually |
| Finalizing | "Menyiapkan transkrip" | cancel |
| Review | editable final | Send, edit, retry |
| Awaiting reply | status | stop |
| Buffering | "Menyiapkan suara" | stop |
| Speaking | playback-driven indicator | stop/barge-in if safe |
| Failure | concise cause, actual engine | retry/repair/change model |
| Permission denied | explicit reason | settings/manual chat |

Keep keyboard/VoiceOver, reduced motion and contrast; no recording indication with mic closed. Distinguish stop input, stop speech and cancel reply; convey that committed side effects remain. Close session/sleep stops capture by default.

## Settings
- Conversation mode PTT/review/handsfree; explicit handsfree opt-in, barge-in capability and limitation; not enabled by migration without consent.
- Voice provider, installed actual engine, locale, supported preset/speed, preview fixed non-sensitive sample; explicit alternate local engine fallback (default off). No unsupported emotion slider.
- Models: exact version, artifact size/license, manual download, real bytes/status, cancel, verify, repair, remove/unload idle, rollback. States not-installed/downloading/verifying/ready/incompatible/failed/removed. No silent network fetch.
- Privacy: mic controls; voice local, cloud reasoning as configured, no raw logs; avoid implying whole app offline.
- Diagnostics: redacted readiness, error category, latency breakdown, clear cache/logs, explicit export.
Use settings CAS/migration; keep current selected model/consent, new experimentation off by default. Capture settings revision per turn. Change applies next turn or stop/restart confirmation. Preview never invokes tools.

## Journeys
A. PTT -> permission/capture -> release/finalize -> review -> Send -> spoken reply -> Stop; text stays.
B. Handsfree -> active indicator -> wait through hesitation -> submit once -> speak -> interrupt -> new turn; close disables capture.
C. Choose candidate -> consent download -> verify -> select preview -> if fail stable model available, no mixed voice.
D. Offline read-aloud retained if local model installed; configured cloud reasoning may be unavailable, tell user connection needed.
E. Route changed -> mute/reset -> reopen only if session valid and permission; auto-barge-in disabled on unreliable route.

## Tests
Rapid toggle, denied mic, download cancel, actual indicators, no unsupported controls, stale callbacks, editable review no silent send, explicit fallback, offline reasoning error, UI responsive under synthesis, accessibility and recovery. Fake clock/provider/capture for deterministic tests; real device mic/speaker/headphone tests.
