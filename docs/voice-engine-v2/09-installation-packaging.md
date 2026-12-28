# 09 — Installation and packaging

## Principle
Do not install all research repositories. Reuse existing project toolchain/pins and add only components passing spikes. This is an installation plan and verification checklist, not a tested installation transcript. Re-audit actual README/lockfiles and target macOS first.

## Existing required setup
- Apple Silicon target (existing benchmark M1/16 GB); confirm OS, Xcode/Swift toolchain, on-device DictationTranscriber support (existing macOS 26+ guard), microphone/speech permissions.
- Rust toolchain per current repo manifest/toolchain, Cargo lock, existing Swift package/project configuration and build scripts.
- Current sherpa-onnx 1.13.8 and associated native dependencies, pinned Nina v3. Use current documented repo setup, do not re-install globally or replace lockfiles gratuitously.
- Local app model cache and manual model download as existing flow. No ElevenLabs account or token. Existing reasoning provider requires approved access separately.

## Reproducible preparation
From clean repo on owner machine, record output (do not include credential environment):
    git rev-parse HEAD
    git status --short
    uname -m
    sw_vers
    xcodebuild -version
    swift --version
    rustc --version
    cargo --version
Inspect README, Cargo.lock, Package.resolved (where present), scripts/test.sh and scripts/package.sh. Run existing scripts as repository requires, e.g. ./scripts/test.sh if present/executable. Record actual command, exit code, time, logs. Never assume local test pass means signed build. No automated install via pipe to shell.

## Dependency spike A — Smart Turn
1. Read official upstream analyzer and model card (docs/11). Record code and model revisions/license and file digest in manifest.
2. Evaluate native arm64 ONNX integration (existing runtime reuse possible only if compatible dependencies and API proved). Download official CPU ONNX only after consent/pin/hash.
3. Add fixture WAV -> upstream feature extraction -> native graph parity harness within development environment (reference Python environment optional, not production requirement). Lock all spike dependencies and check licenses.
4. Benchmark CPU/time and native packaging; no microphone data outside native process. If parity fails or duplicate runtime conflicts, defer candidate; keep validated fallback.

## Dependency spike B — VoxCPM2 + MLX Audio
1. Use isolated arm64 development environment only. Pick verified MLX Audio release or commit with actual VoxCPM2 implementation and tested model artifact. Read release installation instructions for chosen version; avoid commands for unspecified model class. Lock exact Python/MLX/audio package and transitive versions if Python chosen; runtime/native Swift alternative evaluated on equal terms.
2. Verify 4/8-bit artifact base revision and converter provenance, exact digest, size, supported model type; no remote executable code. Benchmark disk and peak memory before install on owner device. Manual consent.
3. Load and synthesize fixed test text Indonesian, validate output sample format. Compare full audio vs actual streaming availability; test stop and cancel; measure CPU/GPU/system memory pressure.
4. Choose native runtime if supported, otherwise isolated local helper via supervised framed pipe only after ADR. Packaging plan must support arm64, pinned runtime assets, absence of credentials/no network, code signing/notarization obligations and license notices. Avoid global pip installs, shell injection and unpinned dependencies. If compatibility or packaging impossible, NO-GO.
5. Run benchmark and owner audition, update manifest statuses with evidence, never default candidate simply because import succeeded.

## App installation experience
Keep base installer lightweight; no multi-GB bundled candidate by default. Model manager offers optional install with actual size/license, free-space preflight, version/hash check, progress/cancel and activation. Atomic staged directory, fsync/rename where appropriate, prior model retained; failed install leaves last-good. Cache located in app-managed directory, no arbitrary path access. Offline read-aloud after verified model present. Uninstall/unload only when idle, confirm removing local model; avoid deleting another provider.
On model/runtime update, compatibility and integrity tests must be rerun. Maintain rollback versions and docs. Current packaging bundles/signs worker; extend without breaking native signing. Verify clean install, update from v1, offline launch, no model installed, interrupted download, corrupted cache, real microphone permission denied, process cleanup.

## Owner checkpoints
A: approve actual target hardware/OS and dependency candidate; B: approve model download/terms; C: approve optional helper/new ADR if required; D: listen and approve default switch; E: approve public distribution only after license review. Until checkpoints, feature flag defaults off. Code work using fakes may proceed without experimental model.
