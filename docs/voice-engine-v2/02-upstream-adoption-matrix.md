# 02 — Upstream adoption matrix

Use OSS at component boundaries. Download/install dependencies only after checking upstream pinned version, code license, model license, transitive dependencies, resource limits, provenance, checksums and notices. References are not requests to clone entire projects. The candidate set is a recommendation, not approved dependencies.

| Project | Role | Adoption posture | Integrate in Alena | Explicitly avoid |
|---|---|---|---|---|
| k2-fsa/sherpa-onnx | current local TTS runtime | retain existing pin | Rust worker | changing backend unnecessarily |
| ARBO-TEAM/arboTTS / Nina v3 | current Indonesian voice | retain model pin | Sherpa provider | claiming model supports emotions not established |
| pipecat-ai/smart-turn | endpoint predictor | candidate model/component | native local turn analyzer | Python pipeline or mic sent daemon |
| pipecat-ai/pipecat | event-driven voice pipeline | architecture reference | typed events, priority cancel, backpressure and stage ownership | whole framework/runtime/server |
| OpenBMB/VoxCPM | expressive multilingual TTS | optional experimental model | behind provider adapter | selecting default before real tests |
| Neywa-Labs/mlx-audio | Apple Silicon runtime | candidate dependency, separate adapter/helper | VoxCPM2 via tested supported interface | assuming every model supports stream/Swift |
| livekit/agents | interruption/session patterns | reference only | barge-in, false interrupt, event lifecycle | hosted SFU/network stack |
| huggingface/speech-to-speech | modular stage pattern | reference only | stage separation/evaluation | replacing existing orchestrator with Python |

## Smart Turn adoption
Use official local analyzer source and official model card in docs/11. CPU file smart-turn-v3.2-cpu.onnx is approximately 8.68 MB according to official file listing; model uses Whisper-derived input features. Pin exact revision, verify model I/O shapes and dtype from graph, and implement upstream preprocessing parity; 16 kHz mono is the reference audio rate but does not imply model accepts raw PCM directly. Score is probability-like completion signal, not indisputable semantic understanding. Integrate local native analyzer; if ONNX Runtime Swift binding chosen, benchmark actual arm64 integration and package compatibility. Keep silence/PTT fallback. Evaluate Indonesian and code-switch separately. Verify code BSD-2-Clause and artifact/model terms separately.

## Pipecat / LiveKit patterns
Read frame overview and TTS service, distinguish system control (interrupt, stop) from ordered text/audio; design one session owner and typed stream events. Control must never wait behind a stalled audio queue. Use generation tagging so completion after cancellation cannot revive speech. False interruption: pause/resume only if actual frame identity and committed offset are known; otherwise cancel and re-enter listening, never replay stale audio. LiveKit is a design reference, not required runtime. Pipecat code reviewed at pinned revision if any selective integration, record BSD-style license obligations; verify precise license at chosen release. LiveKit Agents code commonly Apache-2.0; verify exact files and notices.

## VoxCPM2 / MLX Audio feasibility
Publisher documents 2B parameters, 30 languages including Indonesian, context-sensitive expressive speech, voice design and streaming, Apache-2.0 code/weights as published. Publisher GPU real-time claims do NOT establish M1 performance. MLX Audio documents multiple TTS models and quantized variants; check VoxCPM2-specific implementation, model format, release, and stream behavior. Example community artifacts mlx-community/VoxCPM2-4bit and mlx-community/VoxCPM2-8bit are candidates, not approved/pinned; verify model card, converter provenance, base revision, LICENSE and config. Historical GitHub issue #649 illustrates that model presence is not compatibility. Verify both model loading and generation with exact lockfile. Do not map incompatible model classes to older architectures. Test voice design and streaming separately. If MLX Swift lacks required implementation, optional isolated local helper is acceptable only with approved ADR and packaging plan. No HTTP listener by default. If no usable runtime, preserve Nina and record NO-GO.

## Alternatives and why not primary
- Qwen3-TTS: no confirmed Indonesian support from primary upstream for selected release; community fine-tunes require separate license, data and benchmark evaluation.
- OmniVoice: code license and model weights differ; verify terms; noncommercial model terms are incompatible with a future commercial distribution without further permission.
- Moshi / PersonaPlex: full-duplex designs interesting for research, but independent reasoning model, platform and hardware requirements change Alena's core and data path. Reference only, no migration.
- ElevenLabs and other paid cloud voice services: excluded, even as fallback.

## Adoption process (repeat per component)
1. Create candidate manifest with proposed role + upstream source link + exact commit/model revision.
2. Record code/model licenses, dependency graph, source/data provenance, notices, release caveats; mark unknowns BLOCKED, no automatic approvals.
3. Verify downloaded artifact hash, architecture, I/O, capabilities, package size.
4. Run isolated reproducible spike and archive anonymized metrics, fixture names, command and environment.
5. Review compatibility against existing session/worker boundaries. Compare against baseline and quantify impact.
6. Write ADR with alternatives, go/no-go, rollback. Owner approves defaults and new data boundaries.
7. Only then implement through stable interface with tests; optionally install only the proven provider. Add SBOM and update lockfiles.
8. Upstream update is explicit change: rerun parity/license/performance checks. No tracking main or automatic weights replacements.

## License caution
The existing Sherpa-related espeak-ng GPL component has an unresolved redistribution question per owner ADR. Personal-use acceptance is not public-release authorization. Audit source, static/dynamic linkage, assets, notices, and obligations for actual package; do not assert a subprocess eliminates license obligations. Check model-generated-audio terms independently when exporting/distributing, and voice identity rights. Do not use copyleft or NC artifacts beyond reviewed terms. Legal review where needed for actual distribution. See docs/08.
