//! SQLite persistence (slice 3) — SQLx, forward-only migrations in
//! `migrations/`, applied on startup. DB file: `DATABASE_PATH`
//! (default `data/wusong.db`, gitignored).
//!
//! All timestamps are Unix seconds (INTEGER). No raw device token or API
//! key is ever stored here — only SHA-256 token hashes (see auth.rs).

use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use std::str::FromStr;

pub type DbPool = SqlitePool;

/// Unix timestamp (seconds).
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Database path: `DATABASE_PATH` env, else `data/wusong.db` next to the
/// server binary's working directory (start.sh runs from mvp/server).
pub fn db_path() -> String {
    std::env::var("DATABASE_PATH").unwrap_or_else(|_| "data/wusong.db".to_string())
}

/// Open the pool (creating parent dirs + the file) and apply migrations.
pub async fn open_and_migrate() -> Result<DbPool, sqlx::Error> {
    let path = db_path();
    if let Some(parent) = std::path::Path::new(&path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                sqlx::Error::Io(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("cannot create db dir {}: {}", parent.display(), e),
                ))
            })?;
        }
    }
    let opts = SqliteConnectOptions::from_str(&format!("sqlite:{}?mode=rwc", path))?
        .create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(opts)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

// ---------- rows ----------

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionRow {
    pub id: String,
    pub age_band: String,
    pub story_version: String,
    pub current_beat: String,
    pub finished: i64,
    pub row_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    /// Free-conversation entry (migration 0003): "guided" | "free".
    pub mode: String,
    /// Free-mode progress JSON; '{}' for guided sessions.
    pub free_state: String,
    /// Narration voice id (migration 0004); "xiao-ya" for old rows.
    pub voice: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TurnRow {
    pub id: i64,
    pub session_id: String,
    pub beat_id: String,
    pub narration_text: String,
    pub choices: String,
    pub fallback: i64,
    pub latency_ms: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TokenRow {
    pub id: String,
    pub label: String,
    pub token_hash: String,
    pub token_prefix: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub revoked_at: Option<i64>,
    pub last_used_at: Option<i64>,
}

// ---------- sessions / turns ----------

pub async fn insert_session(
    pool: &DbPool,
    id: &str,
    age_band: &str,
    story_version: &str,
    mode: &str,
    voice: &str,
) -> Result<(), sqlx::Error> {
    let now = now_secs();
    sqlx::query(
        "INSERT INTO sessions (id, age_band, story_version, current_beat, finished, \
         row_version, created_at, updated_at, mode, free_state, voice) VALUES (?, ?, ?, 'B01', 0, 0, ?, ?, ?, '{}', ?)",
    )
    .bind(id)
    .bind(age_band)
    .bind(story_version)
    .bind(now)
    .bind(now)
    .bind(mode)
    .bind(voice)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_session(pool: &DbPool, id: &str) -> Result<Option<SessionRow>, sqlx::Error> {
    sqlx::query_as::<_, SessionRow>("SELECT * FROM sessions WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn count_turns(pool: &DbPool, session_id: &str) -> Result<i64, sqlx::Error> {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM turns WHERE session_id = ?")
        .bind(session_id)
        .fetch_one(pool)
        .await?;
    Ok(n)
}

/// Last `n` turns for a session, oldest first (for chat-history rebuild).
pub async fn last_turns(
    pool: &DbPool,
    session_id: &str,
    n: i64,
) -> Result<Vec<TurnRow>, sqlx::Error> {
    let mut rows = sqlx::query_as::<_, TurnRow>(
        "SELECT * FROM turns WHERE session_id = ? ORDER BY created_at DESC, id DESC LIMIT ?",
    )
    .bind(session_id)
    .bind(n)
    .fetch_all(pool)
    .await?;
    rows.reverse();
    Ok(rows)
}

/// Insert a turn row AND advance the session (optimistic update on
/// row_version) in one transaction. Returns Ok(false) if the session row
/// was concurrently modified (row_version mismatch) — the caller must
/// treat that as a 409 and not advance the in-memory session either.
/// `free_state_json`: Some(new JSON) in free mode (persisted alongside
/// the beat advance); None in guided mode (column untouched).
pub async fn commit_turn(
    pool: &DbPool,
    session_id: &str,
    expected_row_version: i64,
    beat_id: &str,
    narration_text: &str,
    choices_json: &str,
    fallback: bool,
    latency_ms: i64,
    next_beat: Option<&str>,
    finished: bool,
    free_state_json: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let now = now_secs();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO turns (session_id, beat_id, narration_text, choices, fallback, \
         latency_ms, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(session_id)
    .bind(beat_id)
    .bind(narration_text)
    .bind(choices_json)
    .bind(if fallback { 1 } else { 0 })
    .bind(latency_ms)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let next = next_beat.unwrap_or(beat_id);
    let res = if let Some(fs) = free_state_json {
        sqlx::query(
            "UPDATE sessions SET current_beat = ?, finished = ?, row_version = row_version + 1, \
             updated_at = ?, free_state = ? WHERE id = ? AND row_version = ?",
        )
        .bind(next)
        .bind(if finished { 1 } else { 0 })
        .bind(now)
        .bind(fs)
        .bind(session_id)
        .bind(expected_row_version)
        .execute(&mut *tx)
        .await?
    } else {
        sqlx::query(
            "UPDATE sessions SET current_beat = ?, finished = ?, row_version = row_version + 1, \
             updated_at = ? WHERE id = ? AND row_version = ?",
        )
        .bind(next)
        .bind(if finished { 1 } else { 0 })
        .bind(now)
        .bind(session_id)
        .bind(expected_row_version)
        .execute(&mut *tx)
        .await?
    };
    if res.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(false);
    }
    tx.commit().await?;
    Ok(true)
}

// ---------- story_versions ----------

/// Record the world-file version the server started with (upsert).
pub async fn record_story_version(
    pool: &DbPool,
    version: &str,
    source: &str,
    source_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO story_versions (version, source, source_hash, created_at) \
         VALUES (?, ?, ?, ?) \
         ON CONFLICT(version) DO UPDATE SET source = excluded.source, source_hash = excluded.source_hash",
    )
    .bind(version)
    .bind(source)
    .bind(source_hash)
    .bind(now_secs())
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct StoryVersionRow {
    pub version: String,
    pub source: String,
    pub source_hash: String,
    pub status: String,
    pub source_bible_version: Option<String>,
    pub source_snapshot_id: Option<String>,
    pub check_report: Option<String>,
    pub published_at: Option<i64>,
    pub unpublished_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SourceSnapshotRow {
    pub id: String,
    pub story_id: String,
    pub chapter_ref: String,
    pub source_url: String,
    pub file_path: String,
    pub sha256: String,
    pub retrieved_date: String,
    pub kind: String,
    pub note: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CheckRow {
    pub id: i64,
    pub version: String,
    pub check_name: String,
    pub status: String,
    pub detail: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ReviewRow {
    pub id: i64,
    pub version: String,
    pub reviewer: String,
    pub decision: String,
    pub note: String,
    pub reviewed_at: String,
    pub created_at: i64,
}

/// Ingest (or re-ingest) a world-file version as a draft, with its
/// provenance: SOURCE_BIBLE version, source snapshot id, and the
/// automated check report (JSON). Re-ingesting an existing version
/// keeps its lifecycle status (a published version stays published —
/// its bytes are identified by source_hash and never rewritten).
pub async fn upsert_ingested_version(
    pool: &DbPool,
    version: &str,
    source: &str,
    source_hash: &str,
    source_bible_version: &str,
    source_snapshot_id: &str,
    check_report_json: &str,
) -> Result<(), sqlx::Error> {
    let now = now_secs();
    sqlx::query(
        "INSERT INTO story_versions (version, source, source_hash, source_bible_version, \
         source_snapshot_id, check_report, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(version) DO UPDATE SET source = excluded.source, \
         source_hash = excluded.source_hash, \
         source_bible_version = excluded.source_bible_version, \
         source_snapshot_id = excluded.source_snapshot_id, \
         check_report = excluded.check_report, updated_at = excluded.updated_at",
    )
    .bind(version)
    .bind(source)
    .bind(source_hash)
    .bind(source_bible_version)
    .bind(source_snapshot_id)
    .bind(check_report_json)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_story_version(
    pool: &DbPool,
    version: &str,
) -> Result<Option<StoryVersionRow>, sqlx::Error> {
    sqlx::query_as::<_, StoryVersionRow>("SELECT * FROM story_versions WHERE version = ?")
        .bind(version)
        .fetch_optional(pool)
        .await
}

pub async fn list_story_versions(pool: &DbPool) -> Result<Vec<StoryVersionRow>, sqlx::Error> {
    sqlx::query_as::<_, StoryVersionRow>(
        "SELECT * FROM story_versions ORDER BY created_at ASC, version ASC",
    )
    .fetch_all(pool)
    .await
}

/// The currently published version, if any. Single-story MVP: at most
/// one row has status 'published' (publish/rollback enforce this).
pub async fn current_published(pool: &DbPool) -> Result<Option<StoryVersionRow>, sqlx::Error> {
    sqlx::query_as::<_, StoryVersionRow>(
        "SELECT * FROM story_versions WHERE status = 'published' LIMIT 1",
    )
    .fetch_optional(pool)
    .await
}

/// Publish a version: unpublish whatever is currently published, then
/// mark this version published. Caller must have checked publishability
/// (checks pass + approved human review).
pub async fn publish_version(pool: &DbPool, version: &str) -> Result<(), sqlx::Error> {
    let now = now_secs();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE story_versions SET status = 'unpublished', unpublished_at = ? \
         WHERE status = 'published' AND version != ?",
    )
    .bind(now)
    .bind(version)
    .execute(&mut *tx)
    .await?;
    let res = sqlx::query(
        "UPDATE story_versions SET status = 'published', published_at = ?, \
         unpublished_at = NULL, updated_at = ? WHERE version = ?",
    )
    .bind(now)
    .bind(now)
    .bind(version)
    .execute(&mut *tx)
    .await?;
    if res.rows_affected() == 0 {
        tx.rollback().await?;
        return Err(sqlx::Error::RowNotFound);
    }
    tx.commit().await?;
    Ok(())
}

/// Unpublish a published version. No-op (0 rows) if it is not published.
pub async fn unpublish_version(pool: &DbPool, version: &str) -> Result<u64, sqlx::Error> {
    let now = now_secs();
    let res = sqlx::query(
        "UPDATE story_versions SET status = 'unpublished', unpublished_at = ?, \
         updated_at = ? WHERE version = ? AND status = 'published'",
    )
    .bind(now)
    .bind(now)
    .bind(version)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

// ---------- source snapshots ----------

pub async fn register_source_snapshot(
    pool: &DbPool,
    id: &str,
    story_id: &str,
    chapter_ref: &str,
    source_url: &str,
    file_path: &str,
    sha256: &str,
    retrieved_date: &str,
    kind: &str,
    note: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO source_snapshots (id, story_id, chapter_ref, source_url, file_path, \
         sha256, retrieved_date, kind, note, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET story_id = excluded.story_id, \
         chapter_ref = excluded.chapter_ref, source_url = excluded.source_url, \
         file_path = excluded.file_path, sha256 = excluded.sha256, \
         retrieved_date = excluded.retrieved_date, kind = excluded.kind, \
         note = excluded.note",
    )
    .bind(id)
    .bind(story_id)
    .bind(chapter_ref)
    .bind(source_url)
    .bind(file_path)
    .bind(sha256)
    .bind(retrieved_date)
    .bind(kind)
    .bind(note)
    .bind(now_secs())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_source_snapshot(
    pool: &DbPool,
    id: &str,
) -> Result<Option<SourceSnapshotRow>, sqlx::Error> {
    sqlx::query_as::<_, SourceSnapshotRow>("SELECT * FROM source_snapshots WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn list_source_snapshots(pool: &DbPool) -> Result<Vec<SourceSnapshotRow>, sqlx::Error> {
    sqlx::query_as::<_, SourceSnapshotRow>(
        "SELECT * FROM source_snapshots ORDER BY created_at ASC",
    )
    .fetch_all(pool)
    .await
}

// ---------- ingestion checks / reviews ----------

/// Replace the whole check report for a version with one fresh run.
pub async fn replace_checks(
    pool: &DbPool,
    version: &str,
    checks: &[(String, String, String)],
) -> Result<(), sqlx::Error> {
    let now = now_secs();
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM ingestion_checks WHERE version = ?")
        .bind(version)
        .execute(&mut *tx)
        .await?;
    for (name, status, detail) in checks {
        sqlx::query(
            "INSERT INTO ingestion_checks (version, check_name, status, detail, created_at) \
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(version)
        .bind(name)
        .bind(status)
        .bind(detail)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn latest_checks(pool: &DbPool, version: &str) -> Result<Vec<CheckRow>, sqlx::Error> {
    sqlx::query_as::<_, CheckRow>(
        "SELECT * FROM ingestion_checks WHERE version = ? ORDER BY check_name ASC",
    )
    .bind(version)
    .fetch_all(pool)
    .await
}

pub async fn record_review(
    pool: &DbPool,
    version: &str,
    reviewer: &str,
    decision: &str,
    note: &str,
    reviewed_at: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ingestion_reviews (version, reviewer, decision, note, reviewed_at, created_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(version)
    .bind(reviewer)
    .bind(decision)
    .bind(note)
    .bind(reviewed_at)
    .bind(now_secs())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn latest_review(
    pool: &DbPool,
    version: &str,
) -> Result<Option<ReviewRow>, sqlx::Error> {
    sqlx::query_as::<_, ReviewRow>(
        "SELECT * FROM ingestion_reviews WHERE version = ? \
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(version)
    .fetch_optional(pool)
    .await
}

// ---------- device tokens ----------

pub async fn insert_token(
    pool: &DbPool,
    id: &str,
    label: &str,
    token_hash: &str,
    token_prefix: &str,
    expires_at: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO device_tokens (id, label, token_hash, token_prefix, created_at, \
         expires_at, revoked_at, last_used_at) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL)",
    )
    .bind(id)
    .bind(label)
    .bind(token_hash)
    .bind(token_prefix)
    .bind(now_secs())
    .bind(expires_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Look up a token by its SHA-256 hash; returns None for unknown, revoked,
/// or expired tokens. On a hit, bumps last_used_at.
pub async fn verify_token_hash(
    pool: &DbPool,
    token_hash: &str,
) -> Result<Option<TokenRow>, sqlx::Error> {
    let row = sqlx::query_as::<_, TokenRow>(
        "SELECT * FROM device_tokens WHERE token_hash = ? AND revoked_at IS NULL \
         AND expires_at > ?",
    )
    .bind(token_hash)
    .bind(now_secs())
    .fetch_optional(pool)
    .await?;
    if let Some(ref t) = row {
        sqlx::query("UPDATE device_tokens SET last_used_at = ? WHERE id = ?")
            .bind(now_secs())
            .bind(&t.id)
            .execute(pool)
            .await?;
    }
    Ok(row)
}

pub async fn list_tokens(pool: &DbPool) -> Result<Vec<TokenRow>, sqlx::Error> {
    sqlx::query_as::<_, TokenRow>(
        "SELECT * FROM device_tokens ORDER BY created_at DESC",
    )
    .fetch_all(pool)
    .await
}

/// Revoke by token id (UUID) or by token prefix. Returns rows revoked.
pub async fn revoke_token(pool: &DbPool, target: &str) -> Result<u64, sqlx::Error> {
    let now = now_secs();
    let res = sqlx::query(
        "UPDATE device_tokens SET revoked_at = ? WHERE revoked_at IS NULL \
         AND (id = ? OR token_prefix = ? OR token_prefix LIKE ?)",
    )
    .bind(now)
    .bind(target)
    .bind(target)
    .bind(format!("{}%", target))
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

// ---------- settings (parent password hash) ----------

pub async fn get_setting(pool: &DbPool, key: &str) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT value FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|r| r.0))
}

pub async fn set_setting(pool: &DbPool, key: &str, value: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn mem_pool() -> DbPool {
        let pool = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn session_turn_roundtrip_with_optimistic_lock() {
        let pool = mem_pool().await;
        insert_session(&pool, "sess-1", "3-4", "0.2", "guided", "xiao-ya").await.unwrap();
        let row = get_session(&pool, "sess-1").await.unwrap().unwrap();
        assert_eq!(row.current_beat, "B01");
        assert_eq!(row.row_version, 0);
        assert_eq!(row.mode, "guided");
        assert_eq!(row.free_state, "{}");

        // Commit turn B01 -> B02.
        let ok = commit_turn(
            &pool, "sess-1", 0, "B01", "从前……", "{\"choice_id\":\"c1\"}", false, 123,
            Some("B02"), false, None,
        )
        .await
        .unwrap();
        assert!(ok);
        let row = get_session(&pool, "sess-1").await.unwrap().unwrap();
        assert_eq!(row.current_beat, "B02");
        assert_eq!(row.row_version, 1);

        // Stale row_version must be rejected and must NOT insert a turn.
        let ok = commit_turn(
            &pool, "sess-1", 0, "B02", "后来……", "{}", false, 10, Some("B03"), false, None,
        )
        .await
        .unwrap();
        assert!(!ok);
        assert_eq!(count_turns(&pool, "sess-1").await.unwrap(), 1);

        // Correct version commits.
        let ok = commit_turn(
            &pool, "sess-1", 1, "B02", "后来……", "{}", false, 10, Some("B03"), false, None,
        )
        .await
        .unwrap();
        assert!(ok);
        let turns = last_turns(&pool, "sess-1", 5).await.unwrap();
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].beat_id, "B01");
        assert_eq!(turns[1].beat_id, "B02");
    }

    #[tokio::test]
    async fn free_session_persists_mode_and_free_state() {
        let pool = mem_pool().await;
        insert_session(&pool, "sess-free", "3-4", "0.2", "free", "xiao-ya").await.unwrap();
        let row = get_session(&pool, "sess-free").await.unwrap().unwrap();
        assert_eq!(row.mode, "free");
        assert_eq!(row.free_state, "{}");
        // A free turn commit persists the tracker JSON alongside the beat.
        let fs = "{\"covered\":[\"B01\"],\"current\":\"B02\",\"same_beat_streak\":0}";
        let ok = commit_turn(
            &pool, "sess-free", 0, "B02", "走到小酒店……", "{\"choice_id\":\"continue\"}",
            false, 50, Some("B02"), false, Some(fs),
        )
        .await
        .unwrap();
        assert!(ok);
        let row = get_session(&pool, "sess-free").await.unwrap().unwrap();
        assert_eq!(row.current_beat, "B02");
        assert_eq!(row.free_state, fs);
        // A guided commit (None) leaves free_state untouched.
        let ok = commit_turn(
            &pool, "sess-free", 1, "B02", "后来……", "{}", false, 10, Some("B02"), false, None,
        )
        .await
        .unwrap();
        assert!(ok);
        let row = get_session(&pool, "sess-free").await.unwrap().unwrap();
        assert_eq!(row.free_state, fs);
    }

    #[tokio::test]
    async fn token_verify_expiry_and_revoke() {
        let pool = mem_pool().await;
        let hash = "deadbeef";
        let future = now_secs() + 3600;
        insert_token(&pool, "tok-1", "test", hash, "deadbeef", future)
            .await
            .unwrap();
        assert!(verify_token_hash(&pool, hash).await.unwrap().is_some());
        assert!(verify_token_hash(&pool, "nope").await.unwrap().is_none());

        // Expired token is rejected.
        insert_token(&pool, "tok-2", "old", "oldhash", "oldhash1", now_secs() - 1)
            .await
            .unwrap();
        assert!(verify_token_hash(&pool, "oldhash").await.unwrap().is_none());

        // Revoke by prefix.
        assert_eq!(revoke_token(&pool, "deadbeef").await.unwrap(), 1);
        assert!(verify_token_hash(&pool, hash).await.unwrap().is_none());
        // Revoking again revokes nothing.
        assert_eq!(revoke_token(&pool, "deadbeef").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn settings_roundtrip() {
        let pool = mem_pool().await;
        assert!(get_setting(&pool, "k").await.unwrap().is_none());
        set_setting(&pool, "k", "v1").await.unwrap();
        assert_eq!(get_setting(&pool, "k").await.unwrap().as_deref(), Some("v1"));
        set_setting(&pool, "k", "v2").await.unwrap();
        assert_eq!(get_setting(&pool, "k").await.unwrap().as_deref(), Some("v2"));
    }
}
