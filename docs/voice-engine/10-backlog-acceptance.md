# 10 — Implementation backlog, gates & acceptance
All tickets initially NOT_STARTED (source code not audited). Agent reconciles actual repo, doesn't overwrite proven baseline features or report completion without evidence. Status vocabulary matches existing master: NOT_STARTED, IN_PROGRESS, IMPLEMENTED_VERIFIED, BLOCKED, DEFERRED (explicit scope decision). Work independent tasks even if Mac unavailable without claiming native acceptance.

## Milestones
| Ticket | Dependencies | Concrete delivery | Gate |
|---|---|---|---|
| AV-00 | none | discover repo/OS/provider; preserve governance; ADR & support matrix | actual source inventory, exact assistant contract, no invented endpoint |
| AV-01 | AV-00 | dev environment, lock, model download/import/hash, model bench | actual ID/EN WAV, CPU/quality evidence & license review |
| AV-02 | AV-01 | local adapter, worker supervision, protocol, bounds/model registry | genuine offline infer, crash/restart/cancel test |
| AV-03 | AV-00,02 | Rust service, prefs migration, control DTO/events, feature flags | auth/revisions/replay/snapshot tests |
| AV-04 | AV-02 | speech formatter, segmentation, pronunciation golden fixture | no altered facts, negative cases and streaming splitter tests |
| AV-05 | AV-03,04 | native speak/stop, preview, Voice Studio core | real Mac playback, text fallback, no manual backend |
| AV-06 | AV-05 | assistant existing adapter bridge, auto read opt-in, streaming safe deltas if available | real provider authorized final reply stays identical to text; no hidden content read |
| AV-07 | AV-03 | native capture + local STT, preview & submit | mic permission route + ID transcript and controlled send |
| AV-08 | AV-06,07 | generation cancellation, playback queue and data transport | no stale audio, actual latency, bounded memory |
| AV-09 | AV-08 | session VAD and hands-free opt-in, echo testing | pass noise/interruption/lock and disable unverified capability |
| AV-10 | AV-01,04 | expressive model/profile capability and custom voice optional | measured naturalness, license/consent, no fabricated controls |
| AV-11 | AV-05–10 (scoped) | packaging, upgrade, offline/rollback, release evidence | installable .app, approved scope tests; public distro signed if creds |
| AV-12 | all | registry exclusions, docs, regression, user handoff | status/evidence and no missing approval security gates |

M0 AV-00 + AV-01. M1 P0 AV-02–05 plus final reply integration from AV-06. M2 P1 complete AV-06–08. M3 P2 AV-09–10. M4 release AV-11–12. P0 can ship without STT and native expressive model if honest capability; cannot claim full P2. Each milestone independent product gate, not just code scaffold. Require actual source + owner-approved model before production distribution. Suggested effort after baseline known: P0 3–7 working days, P1 1–2 weeks, P2 1–3 weeks, packaging/QA 2–5 days; not commitment, revise after spike.

## QA matrix (all planned, not executed)
| ID | Scenario | Expected |
|---|---|---|
| VQA01 | voice disabled/no model | task app and text work offline |
| VQA02 | offline installed baseline test | actual WAV/PCM and playback, no external TTS network |
| VQA03 | missing/corrupt hash | model not ready, blocked, no fallback |
| VQA04 | unsupported arch/runtime | clear unavailable, no crash core |
| VQA05 | natural Indonesian sample | human rubric recorded |
| VQA06 | code-switch + acronym | understandable names/terms |
| VQA07 | numbers/time/currency | no fact changed |
| VQA08 | error/negation/approval wording | no false success |
| VQA09 | Markdown tables/links/code | safe speech, exact text visible |
| VQA10 | tool args/private data/hidden reasoning | never read |
| VQA11 | preview play/stop | no provider request, stop bounded |
| VQA12 | talk-to-type without consent | no mic until user grants |
| VQA13 | denied/revoked mic | fallback and permission guide |
| VQA14 | speech with noise/silence | no auto blank submission |
| VQA15 | STT partial vs final | partial never sent; final editable |
| VQA16 | actual provider send unavailable | honest error, offline TTS retained |
| VQA17 | real approved provider reply | exact conversation/source ID, text visible, audio generated locally |
| VQA18 | streaming chunk ordering | no missed/duplicate clauses, final flush |
| VQA19 | cancel during synth/play | no stale frame heard after stop cutoff |
| VQA20 | cancel during assistant tool | no fabricated cancel of committed action |
| VQA21 | barge-in on speakers | echo behavior verified or fallback disabled |
| VQA22 | multiple rapid inputs | one current generation & bounded queue |
| VQA23 | malformed/oversized binary | reject before allocate, no crash |
| VQA24 | stale/duplicate event/reconnect | reducer ignores or snapshot; no replay audio |
| VQA25 | worker crashes or hangs | cleanup, retry read-only explicit, core unaffected |
| VQA26 | memory/CPU sustained | resource limits, unload, no endless growth |
| VQA27 | device disconnect and sleep/wake | release mic; no automatic resume |
| VQA28 | background app/hidden panel | no secret capture |
| VQA29 | speech "approve all/send command" | cannot approve/dispatch/execute without existing owner UI |
| VQA30 | unauthorized CLI/agent changes voice config | deny |
| VQA31 | malicious prompt/voice payload | scoped policy enforced |
| VQA32 | logs/exports | no raw audio, transcripts or secrets default |
| VQA33 | install/update corrupted model | atomic switch or old version preserved |
| VQA34 | delete in-use model | denied or explicit stop+safe removal |
| VQA35 | persistence and prefs CAS | revision conflict safe, restart retains prefs |
| VQA36 | unsupported emotion slider | disabled capability, no fake result |
| VQA37 | custom voice without consent | deny create/import/use |
| VQA38 | UI accessibility/VoiceOver | no inaccessible audio-only workflow |
| VQA39 | packaged Finder launch | no manual Python/daemon/port required |
| VQA40 | update/rollback/uninstall | preserve existing task/core data, no external session kill |
| VQA41 | actual native build and performance | recorded device trace, SLOs assessed |
| VQA42 | existing six menus and core QA/AI | no regression or policy authority change |

## Benchmark protocol
Use 24 fixed de-identified sentences: 6 casual, 4 work, 4 numbers/time, 4 bilingual, 3 negative/error, 3 long/Markdown. Add at least 12 STT utterances recorded by consenting speaker including pauses, noisy/quiet, exact names/negations. Do not use personal chats as benchmark by default. For each candidate warm-up 3 samples, then at least 5 repeats per sample; 1 cold run per process (>=5). Record p50/p95, RTF, memory, model size, errors/outliers with no cherry picking. Compare CPU baseline, optional native accelerated runtime if real supported. Repeat actual app playback latency separate from CLI.
Human quality (blind/random order, at least owner and preferably additional native listener): 1–5 naturalness, clarity, Indonesia pronunciation, EN code-switch, consistent identity, appropriateness; factual fidelity pass/fail; zero critical changes of numeric/negative/approval meaning. Proposed P0 ship minimum median >=3.5 naturalness and >=4 clarity, no critical factual distortions; P2 naturalness target >=4 and measurable preference over baseline (not automatic). Model scores are design gates, not external claims. If one female timbre is undesirable, test alternative lawful voice. Record owner decision and actual limitations.

## Evidence template
```text
Ticket / VQA ID:
Repo commit / files:
Environment, model revision, dependencies:
Command or manual steps:
Expected vs actual:
Evidence path (sanitized):
PASS / FAIL / BLOCKED / N/A reason:
Next action:
```
Maintain existing IMPLEMENTATION_STATUS.md with voice Vxx/ticket references, add voice-specific QA matrix and benchmark CSV. Regression: existing QA01–QA40, AI01–AI30 scoped plus provider/native tests and security. CI validates schema/examples, tests adapter boundaries/mutations, disallows registry mismatch and forbidden methods. Hardware-dependent tests not replaced with fixtures. Completion report states dependencies/consents/models still missing and actual steps owner must perform.
