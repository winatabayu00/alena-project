# 11 — Sources, decision log and open gates
## Project source
- Alena_Master_Implementation_Prompt.md v1.0 (26 December 2026): read current file in Library, full extracted text. Link: https://chatgpt.com/library?file_id=libfile_fde3_f-9515b079be308191a8786cfee61f438d_c560f1b0c86c8191a9f796bc04bd14f8&account_id=personal
- Referenced master package, standalone AI Governance and UI Blueprint v1.1 remain required inputs for coding agent. This extension does not reproduce/replace them. They were referenced via master prompt; not extracted or source-audited here.
- User decisions in this conversation: ChatGPT subscription used for AI existing; natural conversation, local voice engine preferred, no mandatory third-party voice API, use pretrained model rather than train from scratch.
- No repository inspection, actual provider auth, hardware, inference, native build or benchmarks verified for this documentation.

## Reviewed public references (27 December 2026)
1. ArboTTS Nina v3 model card: https://huggingface.co/arbo-team/arbotts-nina-v3 — publisher claims bilingual ID/EN single female speaker, ONNX FP32 ~60.57 MiB, Apache-2.0, CPU results; validate pinned versions and provenance, don't copy benchmarks as ours.
2. Meta MMS Indonesian: https://huggingface.co/facebook/mms-tts-ind — VITS, Indonesian, CC-BY-NC-4.0.
3. SWARAI: https://huggingface.co/neugi-com/swarai — community Qwen3 TTS 0.6B Indonesian fine-tune; candidate only.
4. Piper CLI / Python API: https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/CLI.md and https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/API_PYTHON.md — install piper-tts and current invocation; version compatibility required.
5. Piper licensing: https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/LICENSING.md — GPL runtime separate from model license.
6. Silero VAD: https://github.com/snakers4/silero-vad — package/extras and ONNX notes.
7. Faster Whisper upstream for coding agent verification: https://github.com/SYSTRAN/faster-whisper — confirm exact build/CPU and lock at implementation.
8. OpenAI billing: https://help.openai.com/en/articles/9039756-managing-billing-for-chatgpt-and-the-api-platform — subscription and API billing separate.
9. ChatGPT Plus: https://help.openai.com/en/articles/6950777-what-is-chatgpt-plus — eligible participants can be authorized to use allowance through official flow; not blanket API authorization.
10. Chatterbox upstream: https://github.com/resemble-ai/chatterbox — official language list inspected, Indonesian not listed; may change. Fish Speech: https://speech.fish.audio/ — verify exact model license.
11. Apple notarization: https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution — distribution signing/notarization.
12. Apple native audio docs to verify implementation details: https://developer.apple.com/documentation/avfaudio/avaudioengine and https://developer.apple.com/documentation/bundleresources/information-property-list/nsmicrophoneusagedescription

## ADRs (proposed; ratify after inspection)
| ADR | Decision | Reason / tradeoff | Verify |
|---|---|---|---|
| AV-ADR01 | local-first STT/TTS, preserve existing ChatGPT | no per-character voice API, cloud reasoning still depends on provider | authorized adapter + offline audio |
| AV-ADR02 | Rust orchestrator + native Swift audio + isolated helper | preserve existing architecture, no second daemon DB or network port | secure IPC + native package |
| AV-ADR03 | CPU-first lightweight baseline, expressive model later | unknown Mac resources, naturalness vs latency | model license and benchmark |
| AV-ADR04 | canonical text distinct from spoken render | factual consistency, no unnecessary LLM calls | golden tests |
| AV-ADR05 | turn-taking + generation cancel | reduce race/echo, full duplex not promised | interrupt and echo |
| AV-ADR06 | voice never authorizes protected actions | existing trusted owner UI remains sole path | negative security tests |
| AV-ADR07 | no raw audio persistence default | privacy; fewer diagnostics by design | storage/network/log tests |
| AV-ADR08 | production app bundles worker (or native adapter) | user doesn't manually install Python/Homebrew | signed/actual Mac build |
| AV-ADR09 | no automatic cloud fallback | consent, costs and voice identity control | disconnect tests |

## Required decisions before final release
- Actual repo, branch, assistant/provider endpoint/official authentication capability. Do not infer from subscription.
- Hardware/OS/arch, memory and performance, acceptable voice quality/timbre.
- Confirm license obligations and provenance for weights/runtime; decide bundled vs separately imported pack.
- P2 hands-free preference and echo behavior; custom voice consent/recordings if requested.
- Signing/distribution ownership and credential availability; without them local developer release only.
