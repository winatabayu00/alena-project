# 06 — API, event, persistence and model contracts
All method/event names below are **proposed extension contracts**, reconcile with existing protocol and registry conventions. Use typed Rust/Swift DTOs, schema validation, negotiated protocol major/minor, request_id correlation and authorization. Existing `assistant.message/reply/cancel` path remains authoritative. JSON shapes in examples are fixtures, not live RPC.

## RPC control methods (authenticated existing socket)
| Method | Request (summary) | Result and behavior |
|---|---|---|
| voice.capabilities | none | engine/model capabilities, state, reason codes, protocol |
| voice.settings.get | scope from session | validated config + revision |
| voice.settings.update | expected_revision, patch, idempotency | owner-only, CAS, committed config; unknown fields denied |
| voice.models.list | none | installed/integrity/licensing/capability/arch/status |
| voice.models.prepare | allowlisted model_id, pinned revision, explicit owner consent | durable bounded installation job, not ready until verification |
| voice.models.activate | model_id, revision, expected config rev | owner-only, validate and atomically select when idle |
| voice.models.remove | model_id, explicit consent, expected rev | deny active/in-use; no arbitrary paths |
| voice.preview | allowed sample_id, model_id/profile, optional bounded custom text | local only, owner intent, read-only playback |
| voice.speak | conversation_id, message_id | retrieve authorized final visible reply; returns accepted session/generation, not played |
| voice.stop | session_id, generation | invalidate and flush, idempotent, stale no-op |
| voice.session.start | mode, conversation_id | owner scope; negotiate data channel, no capture until actual consent and permission |
| voice.capture.start | session_id | validate capability and permission |
| voice.capture.end | session_id, utterance_id | finalize local transcript |
| voice.transcript.submit | session_id, utterance_id, final_revision, edited_text, idempotency | binds source and actual owner intent; maps to existing assistant.message |
| voice.session.end | session_id | stop and revoke channel |
| voice.snapshot | session id or current scoped | snapshot seq, generation, states, last known errors |

State mutations apply existing revision/idempotency rule and audit conventions. Actor/approval/scope supplied by model or client payload never establishes auth. Only trusted owner UI may alter voice installation/profile/privacy settings; audio channel scoped to current session, never generic RPC tunnel. Voice transcript submission is not equivalent to authenticated owner approval/credential permission. All business mutations remain governed by existing services.

## Errors (stable machine codes)
VOICE_DISABLED, VOICE_PROVIDER_UNAVAILABLE, VOICE_MODEL_MISSING, VOICE_MODEL_CORRUPT, VOICE_MODEL_INCOMPATIBLE, VOICE_PERMISSION_DENIED, VOICE_SESSION_EXPIRED, VOICE_CONFLICT, VOICE_INVALID_AUDIO, VOICE_BUFFER_OVERFLOW, VOICE_TIMEOUT, VOICE_ENGINE_CRASHED, VOICE_CANCELLED, VOICE_UNSUPPORTED_CAPABILITY, VOICE_SCOPE_DENIED, VOICE_ASSISTANT_UNAVAILABLE. Map to existing error envelope; bounded detail no secrets/path leaks. Recoverable boolean and owner next action. Avoid fabricated HTTP status for socket protocol.

## Events
`voice.session.state`, `voice.capture.started/stopped`, `voice.transcript.partial/final`, `voice.assistant.waiting` (existing status reference), `voice.synthesis.started`, `voice.playback.started/completed/interrupted`, `voice.error`, `voice.model.status`, `voice.settings.changed`. Every session event: protocol version, session UUID, generation monotonically increasing, sequence, timestamp, payload. UI reducer rejects prior generation and duplicate seq; on gap, resnapshot rather than assumes completed. Ephemeral audio/deltas not stored in global business journal; durable preferences/model job status and consent metadata via existing service if required. No unsolicited text read-aloud on resync.

## Binary audio transport (private proposed protocol)
Bind dedicated channel to negotiated scoped ephemeral association, credential not logged. One direction capture PCM16LE mono 16k and other playback sample rate specified in header; header length capped at 4 KiB, payload max 64 KiB, agreed magic/version/header length/payload length (network order) followed by bounded JSON header and raw payload, or equivalent typed binary envelope. Header fields: session_id, utterance_id or speech_segment_id, generation, seq, sample_rate_hz, channels, encoding, samples_per_channel, monotonic capture timestamp, end flag. Validate lengths before allocate, sample count × channels × bytes equals payload, max sample rate/channel negotiated, endian fixed, no path. Audio channel accepts only frame types, cannot mutate tasks. End/cancel controls through authenticated control plane; immediately reject after revoke. Backpressure bounded ring and credits; no unlimited queues. Prefer reusing secure native framing if existing one supports this without flooding JSON-RPC.

## Config and persistence
A small migration under existing SQLite schema and alenad service, not new DB. Reuse prefs pattern; if row schema needed:
```sql
-- illustrative; adapt to actual migrations
CREATE TABLE voice_preferences (
  owner_id TEXT PRIMARY KEY,
  schema_version INTEGER NOT NULL,
  revision INTEGER NOT NULL CHECK (revision >= 0),
  config_json TEXT NOT NULL CHECK (json_valid(config_json)),
  updated_at TEXT NOT NULL
);
```
If owner identity is implicit single-owner, use existing owner preference key; no invented multi-user scope. Validate JSON schema and policy in Rust. Model manifest stored private under managed Application Support root, contains repo/revision, filenames, sha256, bytes, format, runtime/version, license refs, locale/speaker identity/capabilities, status. Managed relative filenames only, immutable versions. Install atomic temp directory → verify → rename, activate through prefs CAS. Quarantine corruption. Do not persist raw PCM; no separate transcript duplicate: final submitted conversation follows existing history/privacy; unsent/canceled local transcript ephemeral by default. Store durable audit on config/model changes only, sanitized diagnostics opt-in. Backups exclude transient audio/temp; document model size and restore missing model state.

## Tool registry decision
No new LLM tools needed for voice.speak, voice.stop, voice.capture, settings, model management or session lifecycle; explicit exclusion reason: UI/transport/media privileged lifecycle and privacy, not business capability. Existing allowed assistant tools retained unchanged; update functional feature register/CI exclusion list and AI_RULES. If later voice control tool requested, separate review, never broad endpoint exposure.
