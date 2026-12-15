CREATE TABLE IF NOT EXISTS sessions (
    session_id BLOB NOT NULL,
    trace_id BLOB PRIMARY KEY,
    created_at DATETIME NOT NULL,
    agent_name TEXT NOT NULL,
    agent_version TEXT NOT NULL,
    framework TEXT,
    duration_ms BIGINT DEFAULT 0,
    event_count BIGINT DEFAULT 0,
    model_calls BIGINT DEFAULT 0,
    tool_calls BIGINT DEFAULT 0,
    total_tokens BIGINT DEFAULT 0,
    total_cost_usd REAL DEFAULT 0.0,
    errors BIGINT DEFAULT 0,
    config_hash BLOB NOT NULL,
    tags_json TEXT
);

CREATE TABLE IF NOT EXISTS bookmarks (
    trace_id BLOB NOT NULL,
    event_index BIGINT NOT NULL,
    label TEXT NOT NULL,
    note TEXT,
    created_at DATETIME NOT NULL,
    FOREIGN KEY(trace_id) REFERENCES sessions(trace_id)
);

CREATE INDEX IF NOT EXISTS idx_sessions_session_id ON sessions(session_id);
CREATE INDEX IF NOT EXISTS idx_bookmarks_trace_id ON bookmarks(trace_id);
