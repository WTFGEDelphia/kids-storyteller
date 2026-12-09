-- 0001_init.sql — slice 3 initial schema (forward-only; never edit after apply).
--
-- sessions: one row per story session. story_version is pinned at creation
-- (world.json v0.2). row_version is bumped on every turn commit and used
-- for optimistic concurrency (UPDATE ... WHERE row_version = ?).
-- turns: one row per played turn. choices is JSON: the choice the child
-- made that turn, e.g. {"choice_id":"c1","choice_text":"..."} or {}.
-- story_versions: every world-file version the server has ever started with
-- (source path + SHA-256 of the file bytes at startup).
-- device_tokens: ONLY the SHA-256 hash of a device token is stored here.
-- The raw token is printed once at issue time and never stored or logged.
-- settings: key/value store; key 'parent_password_hash' holds the Argon2id
-- PHC string for the parent password (set via CLI, never in code).

CREATE TABLE IF NOT EXISTS sessions (
    id            TEXT PRIMARY KEY,
    age_band      TEXT NOT NULL,
    story_version TEXT NOT NULL,
    current_beat  TEXT NOT NULL,
    finished      INTEGER NOT NULL DEFAULT 0,
    row_version   INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS turns (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id     TEXT NOT NULL REFERENCES sessions(id),
    beat_id        TEXT NOT NULL,
    narration_text TEXT NOT NULL,
    choices        TEXT NOT NULL DEFAULT '{}',
    fallback       INTEGER NOT NULL DEFAULT 0,
    latency_ms     INTEGER NOT NULL DEFAULT 0,
    created_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_turns_session ON turns(session_id, created_at);

CREATE TABLE IF NOT EXISTS story_versions (
    version     TEXT PRIMARY KEY,
    source      TEXT NOT NULL,
    source_hash TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS device_tokens (
    id           TEXT PRIMARY KEY,
    label        TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    token_prefix TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL,
    revoked_at   INTEGER,
    last_used_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_tokens_hash ON device_tokens(token_hash);
CREATE INDEX IF NOT EXISTS idx_tokens_prefix ON device_tokens(token_prefix);

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
