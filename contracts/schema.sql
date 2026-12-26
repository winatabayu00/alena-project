-- Alena bootstrap schema (design v1.0, not shipped migration).
-- Service validates transitions, UUIDs, UTC timestamps, scope, JSON sizes, time zones.
-- PRAGMA foreign_keys applies per connection; WAL setup is migration/runtime controlled.
PRAGMA foreign_keys = ON;

CREATE TABLE workspaces (
    id TEXT PRIMARY KEY, name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120),
    mode TEXT NOT NULL CHECK(mode IN ('personal','project','inbox')),
    color TEXT, local_path TEXT, timezone TEXT NOT NULL DEFAULT 'Asia/Jakarta',
    archived_at TEXT, version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX ux_workspace_inbox ON workspaces(mode) WHERE mode='inbox' AND archived_at IS NULL;

CREATE TABLE tasks (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL CHECK(kind IN ('manual','delegated')),
    status TEXT NOT NULL DEFAULT 'todo' CHECK(status IN ('todo','in_progress','waiting','awaiting_review','completed','cancelled')),
    waiting_reason TEXT CHECK(waiting_reason IN ('paused','agent_blocked','approval','dispatch','dependency','other')),
    priority TEXT NOT NULL DEFAULT 'normal' CHECK(priority IN ('low','normal','high','urgent')),
    plan_date TEXT, due_date TEXT, due_at TEXT,
    position INTEGER NOT NULL DEFAULT 0, estimate_minutes INTEGER CHECK(estimate_minutes >= 0),
    created_by TEXT NOT NULL, completed_at TEXT, cancelled_at TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    CHECK((status='waiting' AND waiting_reason IS NOT NULL) OR (status<>'waiting' AND waiting_reason IS NULL)),
    CHECK((status='completed' AND completed_at IS NOT NULL) OR (status<>'completed' AND completed_at IS NULL)),
    CHECK(due_date IS NULL OR due_at IS NULL)
);
CREATE INDEX ix_tasks_workspace_status ON tasks(workspace_id,status,plan_date);
CREATE INDEX ix_tasks_today ON tasks(plan_date,priority,position);
CREATE INDEX ix_tasks_due ON tasks(due_date,due_at);

CREATE TABLE subtasks (
    id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 200),
    required INTEGER NOT NULL DEFAULT 1 CHECK(required IN (0,1)),
    checked INTEGER NOT NULL DEFAULT 0 CHECK(checked IN (0,1)), checked_at TEXT,
    position INTEGER NOT NULL DEFAULT 0, version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    CHECK((checked=1 AND checked_at IS NOT NULL) OR (checked=0 AND checked_at IS NULL))
);
CREATE INDEX ix_subtasks_task ON subtasks(task_id,position);

CREATE TABLE tags (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    label TEXT NOT NULL, normalized_label TEXT NOT NULL, created_at TEXT NOT NULL,
    UNIQUE(workspace_id,normalized_label)
);
CREATE TABLE task_tags (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE RESTRICT, PRIMARY KEY(task_id,tag_id)
);

CREATE TABLE runtime_connections (
    id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL,
    endpoint_ref TEXT NOT NULL, generation TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('online','offline','stale','unsupported','connecting')),
    protocol_version TEXT, capabilities_json TEXT NOT NULL DEFAULT '{}', last_seen_at TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE workspace_links (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    connection_id TEXT NOT NULL REFERENCES runtime_connections(id) ON DELETE RESTRICT,
    external_workspace_id TEXT NOT NULL, external_path TEXT, confirmed_at TEXT NOT NULL,
    revoked_at TEXT, version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0)
);
CREATE UNIQUE INDEX ux_active_workspace_link ON workspace_links(connection_id,external_workspace_id) WHERE revoked_at IS NULL;
CREATE INDEX ix_workspace_links_local ON workspace_links(workspace_id);

CREATE TABLE agent_sessions (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES runtime_connections(id) ON DELETE RESTRICT,
    workspace_link_id TEXT REFERENCES workspace_links(id) ON DELETE RESTRICT,
    external_session_id TEXT NOT NULL, external_pane_id TEXT NOT NULL,
    occupant_key TEXT NOT NULL, identity_verified INTEGER NOT NULL DEFAULT 0 CHECK(identity_verified IN (0,1)),
    connection_generation TEXT NOT NULL, provider TEXT NOT NULL, display_name TEXT NOT NULL,
    observed_state TEXT NOT NULL CHECK(observed_state IN ('working','idle','done','blocked','unknown','offline','stale')),
    observed_at TEXT, ended_at TEXT, capabilities_json TEXT NOT NULL DEFAULT '{}',
    version INTEGER NOT NULL DEFAULT 1 CHECK(version > 0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    UNIQUE(connection_id,external_session_id,external_pane_id,occupant_key,connection_generation)
);
CREATE INDEX ix_agent_runtime ON agent_sessions(connection_id,observed_state,observed_at);
CREATE UNIQUE INDEX ux_agent_current_pane ON agent_sessions(connection_id,external_session_id,external_pane_id)
WHERE ended_at IS NULL;

CREATE TABLE task_runs (
    id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    agent_session_id TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE RESTRICT,
    target_fingerprint TEXT NOT NULL, state TEXT NOT NULL
       CHECK(state IN ('assigned','running','blocked','reported','failed','cancelled','lost')),
    started_at TEXT, ended_at TEXT, latest_report_seq INTEGER NOT NULL DEFAULT 0 CHECK(latest_report_seq>=0),
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX ux_task_active_run ON task_runs(task_id) WHERE state IN ('assigned','running','blocked');
CREATE UNIQUE INDEX ux_agent_active_run ON task_runs(agent_session_id) WHERE state IN ('assigned','running','blocked');
CREATE INDEX ix_runs_task ON task_runs(task_id,created_at);

CREATE TABLE agent_grants (
    id TEXT PRIMARY KEY, run_id TEXT NOT NULL REFERENCES task_runs(id) ON DELETE RESTRICT,
    token_hash TEXT NOT NULL UNIQUE, scopes_json TEXT NOT NULL,
    expires_at TEXT NOT NULL, revoked_at TEXT, created_at TEXT NOT NULL
);
CREATE INDEX ix_agent_grants_run ON agent_grants(run_id);

CREATE TABLE reports (
    id TEXT PRIMARY KEY, run_id TEXT NOT NULL REFERENCES task_runs(id) ON DELETE RESTRICT,
    seq INTEGER NOT NULL CHECK(seq>0), kind TEXT NOT NULL CHECK(kind IN ('progress','block','completion','failure')),
    outcome TEXT CHECK(outcome IN ('success','failure','partial','unknown')),
    summary TEXT NOT NULL CHECK(length(summary) BETWEEN 1 AND 16000),
    evidence_json TEXT NOT NULL DEFAULT '{}', limitations_json TEXT NOT NULL DEFAULT '[]',
    content_digest TEXT NOT NULL, submitted_by TEXT NOT NULL, submitted_at TEXT NOT NULL,
    UNIQUE(run_id,seq), CHECK(kind<>'completion' OR outcome IS NOT NULL)
);
CREATE INDEX ix_reports_run ON reports(run_id,submitted_at);

CREATE TABLE approval_requests (
    id TEXT PRIMARY KEY, run_id TEXT REFERENCES task_runs(id) ON DELETE RESTRICT,
    agent_session_id TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE RESTRICT,
    external_request_id TEXT NOT NULL, source TEXT NOT NULL CHECK(source IN ('structured_bridge','verified_parser')),
    kind TEXT NOT NULL CHECK(kind IN ('permission','choice')),
    risk TEXT NOT NULL CHECK(risk IN ('R0','R1','R2','R3')),
    question TEXT NOT NULL, action_details_json TEXT NOT NULL, options_json TEXT NOT NULL,
    target_fingerprint TEXT NOT NULL, request_fingerprint TEXT NOT NULL,
    can_direct_respond INTEGER NOT NULL DEFAULT 0 CHECK(can_direct_respond IN (0,1)),
    status TEXT NOT NULL CHECK(status IN ('pending','decided','expired','stale','cancelled')),
    resolution TEXT NOT NULL DEFAULT 'unobserved' CHECK(resolution IN ('unobserved','observed','unknown')),
    observed_at TEXT NOT NULL, expires_at TEXT NOT NULL, closed_at TEXT,
    created_by TEXT NOT NULL, version INTEGER NOT NULL DEFAULT 1 CHECK(version>0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    UNIQUE(agent_session_id,external_request_id)
);
CREATE INDEX ix_approval_queue ON approval_requests(status,expires_at);
CREATE UNIQUE INDEX ux_parser_active ON approval_requests(agent_session_id)
WHERE source='verified_parser' AND status='pending';

CREATE TABLE approval_decisions (
    id TEXT PRIMARY KEY, approval_id TEXT NOT NULL UNIQUE REFERENCES approval_requests(id) ON DELETE RESTRICT,
    decision TEXT NOT NULL CHECK(decision IN ('approve','reject','select')),
    option_id TEXT, reason TEXT, request_fingerprint TEXT NOT NULL, owner_actor_id TEXT NOT NULL,
    confirmation_id TEXT NOT NULL UNIQUE, decided_at TEXT NOT NULL,
    CHECK(decision='reject' OR option_id IS NOT NULL)
);

CREATE TABLE review_records (
    id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE RESTRICT,
    run_id TEXT NOT NULL REFERENCES task_runs(id) ON DELETE RESTRICT,
    report_id TEXT NOT NULL REFERENCES reports(id) ON DELETE RESTRICT,
    decision TEXT NOT NULL CHECK(decision IN ('accept','revise')),
    notes TEXT, override_reason TEXT, owner_actor_id TEXT NOT NULL, reviewed_at TEXT NOT NULL
);
CREATE INDEX ix_reviews_task ON review_records(task_id,reviewed_at);

CREATE TABLE conversations (
    id TEXT PRIMARY KEY, workspace_id TEXT REFERENCES workspaces(id) ON DELETE RESTRICT,
    mode TEXT NOT NULL CHECK(mode IN ('external_pm','internal')),
    title TEXT NOT NULL, provider_ref TEXT, pm_session_id TEXT REFERENCES agent_sessions(id) ON DELETE RESTRICT,
    archived_at TEXT, version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE messages (
    id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE RESTRICT,
    sender_kind TEXT NOT NULL CHECK(sender_kind IN ('owner','assistant','agent','system')),
    content TEXT NOT NULL, correlation_id TEXT NOT NULL,
    reply_to_id TEXT REFERENCES messages(id) ON DELETE RESTRICT, context_refs_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL CHECK(status IN ('queued','sent','received','failed','unknown','cancelled')),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE INDEX ix_message_conversation ON messages(conversation_id,created_at);

-- Durable jobs for external effects. Sensitive payloads use scoped references or redacted metadata.
CREATE TABLE jobs (
    id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('dispatch','approval_delivery','assistant_send','backup','restore')),
    run_id TEXT REFERENCES task_runs(id) ON DELETE RESTRICT,
    decision_id TEXT REFERENCES approval_decisions(id) ON DELETE RESTRICT,
    message_id TEXT REFERENCES messages(id) ON DELETE RESTRICT,
    dedupe_key TEXT NOT NULL UNIQUE, target_fingerprint TEXT,
    payload_json TEXT NOT NULL DEFAULT '{}', state TEXT NOT NULL
      CHECK(state IN ('queued','claimed','succeeded','failed','unknown','cancelled')),
    claimed_by TEXT, claimed_at TEXT, attempt INTEGER NOT NULL DEFAULT 0 CHECK(attempt>=0),
    outcome_json TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    CHECK(kind<>'approval_delivery' OR decision_id IS NOT NULL),
    CHECK(kind<>'dispatch' OR run_id IS NOT NULL),
    CHECK(kind<>'assistant_send' OR message_id IS NOT NULL)
);
CREATE UNIQUE INDEX ux_job_decision_once ON jobs(decision_id) WHERE decision_id IS NOT NULL AND kind='approval_delivery';
CREATE UNIQUE INDEX ux_job_dispatch_run_once ON jobs(run_id) WHERE kind='dispatch';
CREATE INDEX ix_jobs_worker ON jobs(state,created_at);

CREATE TABLE widget_instances (
    id TEXT PRIMARY KEY, widget_type TEXT NOT NULL, workspace_id TEXT REFERENCES workspaces(id) ON DELETE RESTRICT,
    visible INTEGER NOT NULL DEFAULT 1 CHECK(visible IN (0,1)), locked INTEGER NOT NULL DEFAULT 0 CHECK(locked IN (0,1)),
    mode TEXT NOT NULL CHECK(mode IN ('desktop','floating')), layout_profile TEXT NOT NULL DEFAULT 'default',
    display_ref TEXT, frame_json TEXT NOT NULL, config_json TEXT NOT NULL DEFAULT '{}',
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE INDEX ix_widget_profile ON widget_instances(layout_profile,visible);

CREATE TABLE settings (
    key TEXT PRIMARY KEY, value_json TEXT NOT NULL, version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), updated_at TEXT NOT NULL
);
CREATE TABLE secret_refs (
    id TEXT PRIMARY KEY, provider_kind TEXT NOT NULL, keychain_ref TEXT NOT NULL UNIQUE, label TEXT, created_at TEXT NOT NULL
);

CREATE TABLE attachments (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    report_id TEXT REFERENCES reports(id) ON DELETE RESTRICT, message_id TEXT REFERENCES messages(id) ON DELETE RESTRICT,
    managed_rel_path TEXT NOT NULL UNIQUE, sha256 TEXT NOT NULL, byte_size INTEGER NOT NULL CHECK(byte_size>=0),
    media_type TEXT NOT NULL, display_name TEXT NOT NULL, created_at TEXT NOT NULL,
    CHECK(report_id IS NOT NULL OR message_id IS NOT NULL)
);
CREATE INDEX ix_attachments_report ON attachments(report_id);

-- P2 tables; defer actual migration introduction until corresponding slice.
CREATE TABLE notes (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    title TEXT NOT NULL, body TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('note','idea')),
    converted_task_id TEXT REFERENCES tasks(id) ON DELETE RESTRICT, archived_at TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE focus_sessions (
    id TEXT PRIMARY KEY, task_id TEXT REFERENCES tasks(id) ON DELETE RESTRICT,
    state TEXT NOT NULL CHECK(state IN ('running','paused','ended')),
    accumulated_ms INTEGER NOT NULL DEFAULT 0 CHECK(accumulated_ms>=0),
    started_at TEXT NOT NULL, running_since TEXT, ended_at TEXT,
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0), updated_at TEXT NOT NULL,
    CHECK(state<>'running' OR running_since IS NOT NULL)
);
CREATE UNIQUE INDEX ux_one_active_focus ON focus_sessions((1)) WHERE state IN ('running','paused');
CREATE TABLE time_blocks (
    id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE RESTRICT,
    task_id TEXT REFERENCES tasks(id) ON DELETE RESTRICT,
    title TEXT NOT NULL, start_at TEXT NOT NULL, end_at TEXT NOT NULL, timezone TEXT NOT NULL,
    external_calendar_ref TEXT, version INTEGER NOT NULL DEFAULT 1 CHECK(version>0),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    CHECK(end_at > start_at)
);

CREATE TABLE tool_invocations (
    id TEXT PRIMARY KEY, conversation_id TEXT REFERENCES conversations(id) ON DELETE RESTRICT,
    tool_name TEXT NOT NULL, actor_id TEXT NOT NULL, scope_digest TEXT NOT NULL, input_digest TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK(outcome IN ('allowed','denied','needs_owner','failed','succeeded')),
    error_code TEXT, event_seq INTEGER, created_at TEXT NOT NULL
);

CREATE TABLE domain_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, event_id TEXT NOT NULL UNIQUE, event_type TEXT NOT NULL,
    aggregate_kind TEXT NOT NULL, entity_id TEXT NOT NULL, entity_version INTEGER,
    workspace_id TEXT REFERENCES workspaces(id) ON DELETE RESTRICT,
    actor_id TEXT NOT NULL, correlation_id TEXT NOT NULL, payload_json TEXT NOT NULL DEFAULT '{}',
    occurred_at TEXT NOT NULL
);
CREATE INDEX ix_events_by_scope ON domain_events(workspace_id,seq);
CREATE INDEX ix_events_by_time ON domain_events(occurred_at,event_type);
CREATE TABLE idempotency_keys (
    actor_id TEXT NOT NULL, method TEXT NOT NULL, key TEXT NOT NULL, request_digest TEXT NOT NULL,
    result_json TEXT NOT NULL, created_at TEXT NOT NULL, expires_at TEXT NOT NULL,
    PRIMARY KEY(actor_id,method,key)
);
CREATE INDEX ix_idempotency_expiry ON idempotency_keys(expires_at);
