# 08 — Security, privacy, and governance

## Trust boundaries and data flow
| Data | Where | Retention/default |
|---|---|---|
| Microphone waveform | Native Swift capture and local analyzer only | bounded volatile ring, erase on stop |
| Transcript | native and existing authorized app/final reasoning provider | normal conversation policy; partial not sent |
| Canonical answer | existing conversation storage | existing policy |
| Spoken text | local TTS subprocess | request lifetime, no content logs |
| PCM output | subprocess/native bounded buffers | no disk by default |
| Model weights | approved local cache | opt-in, verified, removable |
| Diagnostics | local metrics | redacted, bounded, explicit export |
| Credentials | existing authorized provider boundary | never child env, logs or model download |

No cloud STT or TTS, no ElevenLabs or automated fallback to remote services. Audio never sent to cloud reasoning. Conversation transcript sent to configured approved reasoning provider as existing user intent; make this distinction visible. No hidden recorder, no background always-on wake word in scope. Respect mic permissions and revoke on session stop. Do not collect owner recording data without consent; synthetic fixtures preferred.

## Existing ChatGPT adapter boundary
Subscription to ChatGPT does not automatically grant programmatic API access. Current source inspection identified a Codex-specific adapter; authorization/official support for Alena third-party use was not established here. Audit permitted mechanism, provider documentation, applicable terms and account access before enabling. Do not imitate proprietary client sessions, scrape tokens, reverse engineer or add bypass methods. Do not expand unsupported access, private endpoints or auth. If official authorized integration unavailable, keep provider abstraction with disabled actionable status and seek owner choice; official API billing is separate if chosen, local LLM alternative requires separate approval. No substitution of an unauthorized mechanism. Voice/read-aloud work can be developed using fake adapter or existing approved final messages independently. Preserve user's chosen AI provider where legitimate; do not silently change it.

## Model supply chain
Allowlist exact repo/acquisition URL+revision, distribution license, architecture, expected filename and size/digest; transport TLS, bound bytes/time, atomic temporary file, hash before activation, reject symlink/path traversal, canonical cache path restricted to app-owned folder, no model-supplied executable code by default. Avoid trust-remote-code or arbitrary dynamic install. Cancellation removes partial staging safely, never previous active model. Startup revalidate metadata and artifact where appropriate; detect tampering. Use signed/notarized application/worker according to actual packaging. Offline model use after verified acquisition; don't contact model server each synthesis. Temporary assets and permissions least privilege.

## Worker containment
Child env_clear preserved, no credentials, no network listener, no inherited unnecessary file handles or user shell. Only bounded request fields and allowed model path; parse strict encoding and validate sample format, length and IDs; reject malformed/unexpected frames. Deadlines, bounded memory/queues, supervisor cleanup, process health. Malicious chat text cannot change config, fetch model, invoke shell, load arbitrary filesystem reference or execute tools by speaking. Existing voice tool exclusions remain. Settings updates authorized by UI and CAS. Errors omit payloads and absolute private paths.

## License release gate
Create component-level Software Bill of Materials including code, model weights, tokenizer/feature assets, voice references, conversion scripts and transitive/runtime libraries. Record exact commit/revision, SHA-256, chosen license text, notices, redistribution/use conditions, modifications, compatibility, reviewer and date. Identify sherpa/espeak-ng GPL obligations; prior personal-use ADR does not approve public distribution. Isolation alone does not resolve license obligations. Review model card and generated output terms independently, and identity rights. Unknown/NC-incompatible artifacts BLOCK release. Apache/BSD labels do not substitute for actual notices or model review. Consult qualified legal review for distribution decisions. No commercial permission claim based solely on repo license. Provide OSS acknowledgments and license text as required before packaging.

## Threat/tests
- Prompt attempts to leak token/tool args to speech -> eligibility filter.
- Corrupt/wrong artifact, oversized or path traversal -> fail verification.
- Worker crash/hang/partial framing -> reset/reap; no old generation sound.
- Denied/revoked mic access -> stop and visible explanation.
- Malicious PCM dimensions/overflow -> reject before allocation.
- Network offline -> no hidden fallback; permitted read-aloud local remains.
- Debug export -> no raw transcripts, waveform, prompt, token, private paths by default.
- A/B recordings -> consent, purpose limitation, explicit retention/deletion.
- Unsupported provider auth -> disabled, no workarounds.
