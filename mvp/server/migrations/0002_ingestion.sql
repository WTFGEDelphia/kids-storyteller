-- 0002_ingestion.sql — Slice A story ingestion pipeline (v1.6 Chapter 13).
-- Forward-only; never edit after apply.
--
-- story_versions gains a lifecycle status (draft / published / unpublished)
-- plus ingestion provenance: which SOURCE_BIBLE version, which source
-- snapshot, the automated check report (JSON), and publish timestamps.
-- A published version is immutable: its world-file bytes are identified by
-- source_hash and never rewritten; a change means a new version row.
-- Sessions pin story_version at creation (sessions.story_version), so
-- publish / unpublish / rollback never touch existing sessions.
--
-- source_snapshots: one row per registered source snapshot (public-domain
-- chapter text, or a parent-uploaded chapter text). Model memory is NOT
-- a source — a version cannot be published without a snapshot row.
-- ingestion_checks: automated check report rows, one run per version
-- (replaced wholesale on each ingest run).
-- ingestion_reviews: human review records; a version needs an 'approved'
-- review before it can be published.

ALTER TABLE story_versions ADD COLUMN status TEXT NOT NULL DEFAULT 'draft';
ALTER TABLE story_versions ADD COLUMN source_bible_version TEXT;
ALTER TABLE story_versions ADD COLUMN source_snapshot_id TEXT;
ALTER TABLE story_versions ADD COLUMN check_report TEXT;
ALTER TABLE story_versions ADD COLUMN published_at INTEGER;
ALTER TABLE story_versions ADD COLUMN unpublished_at INTEGER;
ALTER TABLE story_versions ADD COLUMN updated_at INTEGER;

CREATE TABLE IF NOT EXISTS source_snapshots (
    id             TEXT PRIMARY KEY,
    story_id       TEXT NOT NULL,
    chapter_ref    TEXT NOT NULL,
    source_url     TEXT NOT NULL,
    file_path      TEXT NOT NULL,
    sha256         TEXT NOT NULL,
    retrieved_date TEXT NOT NULL,
    kind           TEXT NOT NULL DEFAULT 'public_domain',
    note           TEXT NOT NULL DEFAULT '',
    created_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS ingestion_checks (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    version    TEXT NOT NULL,
    check_name TEXT NOT NULL,
    status     TEXT NOT NULL,
    detail     TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_checks_version ON ingestion_checks(version, created_at);

CREATE TABLE IF NOT EXISTS ingestion_reviews (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    version     TEXT NOT NULL,
    reviewer    TEXT NOT NULL,
    decision    TEXT NOT NULL,
    note        TEXT NOT NULL DEFAULT '',
    reviewed_at TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_reviews_version ON ingestion_reviews(version, created_at);
