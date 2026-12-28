# 11 — Sources, ADRs and traceability

Primary references reviewed as of 28 December 2026 (URLs may move; pin chosen revisions during implementation). No source code vendored in this document. Exact upstream releases/artifact hashes other than existing Nina pin are deliberately TBD pending spike.
- Alena repository baseline: https://github.com/winatabayu00/alena-project/tree/5faf610f9634c8a09422c014fbec763163a22f79
- https://github.com/k2-fsa/sherpa-onnx
- https://github.com/ARBO-TEAM/arboTTS
- https://huggingface.co/arbo-team/arbotts-nina-v3
- https://github.com/pipecat-ai/smart-turn
- https://huggingface.co/pipecat-ai/smart-turn-v3
- https://huggingface.co/pipecat-ai/smart-turn-v3/blob/main/smart-turn-v3.2-cpu.onnx
- https://docs.pipecat.ai/api-reference/server/utilities/turn-detection/smart-turn-overview
- https://github.com/pipecat-ai/pipecat/blob/main/src/pipecat/audio/turn/smart_turn/local_smart_turn_v3.py
- https://github.com/pipecat-ai/docs/blob/main/api-reference/server/frames/overview.mdx
- https://github.com/pipecat-ai/pipecat/blob/main/src/pipecat/services/tts_service.py
- https://github.com/OpenBMB/VoxCPM
- https://github.com/OpenBMB/VoxCPM/blob/main/src/voxcpm/model/voxcpm2.py
- https://github.com/Neywa-Labs/mlx-audio
- https://github.com/Neywa-Labs/mlx-audio/blob/main/docs/guides/streaming.md
- https://github.com/Neywa-Labs/mlx-audio/issues/649 (historical compatibility issue, not evidence of present failure)
- https://huggingface.co/mlx-community/VoxCPM2-4bit (candidate, verify)
- https://huggingface.co/mlx-community/VoxCPM2-8bit (candidate, verify)
- https://github.com/livekit/agents
- https://github.com/livekit/agents-js/blob/main/agents/src/voice/turn_config/interruption.ts
- https://github.com/huggingface/speech-to-speech
- https://github.com/QwenLM/Qwen3-TTS
- https://github.com/k2-fsa/OmniVoice
- https://github.com/kyutai-labs/moshi
- https://github.com/NVIDIA/personaplex
- Official subscription/API distinction: https://help.openai.com/en/articles/8156019

## Proposed ADRs (not approved)
| ID | Decision proposal | Alternatives | Review before |
|---|---|---|---|
| VOICE-V2-01 | retain native Swift session/Rust orchestration | entire Pipecat/LiveKit runtime | implementation after HEAD audit |
| VOICE-V2-02 | adopt Smart Turn only with native parity | silence fallback/PTT, external analyzer | feature promotion; changing mic boundary requires owner |
| VOICE-V2-03 | existing segment IPC first, negotiated events later | full duplex new protocol | transport audit |
| VOICE-V2-04 | Nina baseline; optional VoxCPM2/MLX | only Nina; candidate rejected | default switch and dependency approval |
| VOICE-V2-05 | explicit next-utterance local fallback | silent mid-utterance switch | UX decision |
| VOICE-V2-06 | local voice, private diagnostics, no cloud fallback | cloud services excluded | privacy review |
| VOICE-V2-07 | experimental helper optional only | native model runtime or defer | owner and packaging approval |
| VOICE-V2-08 | licensed/distribution and supported reasoning gate | personal use only or disabled integration | public release |

Existing approved ADRs prevail until owner explicitly revises. For each implementation decision attach: date, source commit, decision status, why, alternatives, impact, tests, rollback, owner approval when needed.
