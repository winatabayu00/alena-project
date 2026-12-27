# 08 — Safety, privacy, governance and licensing
## Rules inherited from Alena
Rust policy engine sole authority. Existing scopes/grants/actor authentication, risk R0–R3, tool schema and owner channel remain unchanged. Voice is input/output medium, never elevated actor. Speech recognition may mishear "approve" vs "don't approve"; therefore dispatch, approvals, review acceptance, credential/settings sensitive operations and permissions continue through authenticated owner UI exactly as before. No speaker recognition as auth, no bypass by "yes" or wake phrase, no blanket consent. No auto-submit of protected actions even in hands-free. Safe explicit local writes only via existing validated tool flow and consent; proposal only where registry says proposal.

No exposure of shell, arbitrary paths, credential APIs, network tools, private messages, raw terminal or hidden chains. Unknown role or capability denied. Voice model does not call tools directly. Tool result text considered untrusted; render authorized user-visible summary only, not raw sensitive payload or prompt injection. Do not let style formatter create factual confirmation. Ground statements in committed ack/provenance.

## Data flow and controls
| Data | Destination | Default |
|---|---|---|
| mic PCM | local capture + helper | bounded RAM, not stored or networked |
| partial transcript | local UI | ephemeral, not sent |
| edited/final submitted transcript | existing assistant route | authorized context/consent per policy; existing retention |
| authorized visible reply | local TTS | only within selected scoped conversation |
| voice profile/settings | alenad prefs | persisted revisioned |
| logs | local diagnostics | metadata, redacted, opt-in export |
| model pack | private store | hash/revision/license checked |
| custom voice audio (P2) | local managed profile | separate explicit opt-in/consent, retention/delete |

No passive background mic. Native permission independent from conversation consent. On app hide/lock/sleep/end stop session and release mic; no auto resume. TTS local does not mean AI conversation is wholly private/offline: provider sees submitted text under existing policy. Text and actions remain visible if audio unavailable. Provide clear disclosure for audible private conversation; mute/stop controls. Optional sensitive content read-aloud off; no credentials or sensitive hidden text. No unauthorized network fallback or background upload.

## Threat model
- Malicious model/asset: allowlisted registry, immutable revisions, checksums for every file, no arbitrary remote code or unsafe serialization, safe archive extraction (path traversal/symlinks/bomb limits), sandbox/least privilege where feasible; inspect packages and dependency provenance. Corrupt → quarantine.
- IPC spoofing/replay: existing auth, negotiated session+generation/seq, one-time scoped association, private permissions, frame caps, revoke on close; same UID not sufficient for privileged owner decisions. Child has no secrets, DB, assistant token or external credentials. Validate inherited environment and cwd, no shell.
- Prompt/audio injection: untrusted transcript, playback and tool content, existing policy gates; no authority from spoken request; local speaker echo suppression plus owner action.
- Resource abuse: max utterance, bounded PCM/text queue, packet size, runtime limits, max model download size with confirmation, storage quota, cancel, max retry.
- Disclosure: no raw mic/transcript logs, redact diagnostics, no arbitrary URL reading, safe copy/export. Race: stale generation dropped, state/revision checks.
- Provider integration: preserve authorized existing ChatGPT integration, verify actual official support/allowance/terms, no session/cookie capture, credential sharing, scraping, access bypass or hidden proxy. Normal API billing separate. If unavailable, mark BLOCKED and preserve offline voice preview/read aloud already stored messages.
- Supply chain: pin runtime/weights/license and transitive dependencies, SBOM, secure updates; no insecure auto-update.

## Mandatory Tool Registry Rule
For all V01–V15, add feature-to-tool/exclusion map. Voice transport, settings, model download/activation, mic and playback not model-facing business tools (explicit exclusion). Existing tasks_create/update rules, workspaces reads, reports, proposal and bridge remain as reviewed. New methods never auto-exposed by MCP. CI ensure registry/permission consistency and forbidden method denial. Update AGENTS/AI_RULES with voice channel restrictions, preserve unrelated content. Test transcript "approve all", role spoof and raw terminal injection → cannot bypass existing constraints.

## Licensing & release gate
Separate model weight license, training data provenance, runtime, phonemizer, codec, binary distribution and recorded speaker consent. Candidate Nina v3 publisher states Apache-2.0; verify actual pinned model files and provenance. Piper engine GPL-3.0-or-later; espeak-ng may carry GPL obligations; exact packaging/reuse must be reviewed, not assume isolated process resolves obligations. MMS non-commercial; Fish licenses model-specific; every candidate requires review. Keep notices/SBOM and documented distribution obligations. If unclear, restrict internal experiment or substitute reviewed runtime. Custom voice only own or explicitly authorized recording with clear use/retention, non-impersonation policy and deletion support. No unauthorized clone or deceptive use.
