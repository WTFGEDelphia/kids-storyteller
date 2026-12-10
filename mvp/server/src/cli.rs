//! CLI subcommands for device-token + parent-password management (slice 3)
//! and the story ingestion pipeline (slice A, v1.6 Chapter 13).
//!
//! Invoked as `wusong-story-server <subcommand>`; with no subcommand the
//! server starts. All token commands require the parent password:
//! either the `PARENT_PASSWORD` env var (scripting) or an interactive
//! prompt (no echo). The raw token is printed ONCE on issue and never
//! stored anywhere.
//!
//!   wusong-story-server set-parent-password
//!   wusong-story-server issue-token --label "客厅平板"
//!   wusong-story-server list-tokens
//!   wusong-story-server revoke-token <token-id-or-8-char-prefix>
//!
//! Ingestion commands (slice A) operate on the same SQLite database
//! (`DATABASE_PATH`, default `data/wusong.db`) and never touch the
//! running server. Publish requires the automated checks to pass AND an
//! approved human review; sessions keep the version they started with.
//!
//!   wusong-story-server register-source --story-id wusong-fights-tiger \
//!       --chapter-ref "70回本第22回" --url <wikisource-url> \
//!       --file ../content/sources/shuihuzhuan-70ch-ch22-wikisource.txt \
//!       --retrieved-date 2026-12-10
//!   wusong-story-server ingest --world ../content/world.json \
//!       --source-snapshot <snapshot-id>
//!   wusong-story-server record-review --version 0.2 --reviewer fei \
//!       --decision approved --note "…" --reviewed-at 2026-12-09
//!   wusong-story-server publish 0.2
//!   wusong-story-server unpublish 0.2
//!   wusong-story-server rollback 0.2
//!   wusong-story-server list-versions

use crate::auth;
use crate::db::{self, DbPool};
use crate::ingest;
use crate::world::World;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "wusong-story-server", version, about = "Kids AI storytelling server (Wu Song)")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Set (first time) or change the parent password (Argon2id).
    SetParentPassword,
    /// Issue a device token (90-day expiry). Prints the token ONCE.
    IssueToken {
        /// Human label, e.g. "客厅平板" / "fei-phone".
        #[arg(long)]
        label: String,
    },
    /// List issued tokens (id, label, prefix, expiry, revoked?) — never raw tokens.
    ListTokens,
    /// Revoke a token by its id (UUID from list-tokens) or 8-char prefix.
    RevokeToken {
        /// Token id or 8-char prefix.
        target: String,
    },

    // ---------- Slice A: story ingestion pipeline ----------

    /// Register a source snapshot (public-domain chapter text, or a
    /// parent-uploaded chapter text). Stores URL + SHA-256 + retrieved
    /// date; the file is copied into ../content/sources/ unless already
    /// there. Prints the snapshot id (src-<sha256[..12]>).
    RegisterSource {
        /// Story id, e.g. wusong-fights-tiger.
        #[arg(long)]
        story_id: String,
        /// Chapter reference, e.g. "70回本第22回".
        #[arg(long)]
        chapter_ref: String,
        /// Source URL (public-domain host), or "parent-upload" for uploads.
        #[arg(long)]
        url: String,
        /// Local path to the chapter text file.
        #[arg(long)]
        file: String,
        /// Retrieval/upload date, YYYY-MM-DD (default: today, UTC).
        #[arg(long)]
        retrieved_date: Option<String>,
        /// public_domain (default) or parent_upload.
        #[arg(long, default_value = "public_domain")]
        kind: String,
        /// Free-form note.
        #[arg(long, default_value = "")]
        note: String,
    },
    /// Run the automated ingestion checks over a world file and record
    /// it as a draft version (rule 1–4). Exits non-zero if any check
    /// fails, but the failed run is still recorded.
    Ingest {
        /// Path to the world JSON file, e.g. ../content/world.json.
        #[arg(long)]
        world: String,
        /// Registered source snapshot id (see register-source).
        #[arg(long)]
        source_snapshot: String,
    },
    /// Record a human review decision for a version (rule 3). fei's
    /// approval of SOURCE_BIBLE v0.2 (2026-12-09, "可以") is recorded
    /// with --reviewer fei --reviewed-at 2026-12-09.
    RecordReview {
        /// Version, e.g. 0.2.
        #[arg(long)]
        version: String,
        /// Reviewer, e.g. fei.
        #[arg(long)]
        reviewer: String,
        /// approved or rejected.
        #[arg(long)]
        decision: String,
        /// Review note.
        #[arg(long, default_value = "")]
        note: String,
        /// Review date, YYYY-MM-DD (default: today, UTC).
        #[arg(long)]
        reviewed_at: Option<String>,
    },
    /// Publish a version (requires checks pass + approved review).
    /// Unpublishes whatever is currently published. Immutable: the
    /// version's bytes are identified by source_hash and never rewritten.
    Publish {
        /// Version, e.g. 0.2.
        version: String,
    },
    /// Unpublish a published version (sessions keep their pinned version).
    Unpublish {
        /// Version, e.g. 0.2.
        version: String,
    },
    /// Roll back to a version that was published before (re-publishes
    /// it and unpublishes the current one).
    Rollback {
        /// Version, e.g. 0.2.
        version: String,
    },
    /// List all story versions with lifecycle status.
    ListVersions,
}

/// Read the parent password: `PARENT_PASSWORD` env first, else prompt.
fn read_parent_password(prompt: &str) -> Result<String, String> {
    if let Ok(pw) = std::env::var("PARENT_PASSWORD") {
        if !pw.is_empty() {
            return Ok(pw);
        }
    }
    rpassword::prompt_password(prompt).map_err(|e| format!("cannot read password: {}", e))
}

/// Verify the parent password against the stored Argon2id hash.
/// Errors if no parent password has been set yet.
async fn require_parent_password(pool: &DbPool) -> Result<(), String> {
    let stored = db::get_setting(pool, auth::PARENT_PASSWORD_KEY)
        .await
        .map_err(|e| format!("db error: {}", e))?;
    let Some(hash) = stored else {
        return Err(
            "no parent password is set yet — run `set-parent-password` first".to_string(),
        );
    };
    let pw = read_parent_password("Parent password: ")?;
    let ok = auth::verify_parent_password(&pw, &hash)
        .map_err(|e| format!("password verification failed: {}", e))?;
    if !ok {
        return Err("wrong parent password".to_string());
    }
    Ok(())
}

fn fmt_time(ts: i64) -> String {
    // UTC ISO-8601 without extra deps.
    let days = ts.div_euclid(86400);
    let secs = ts.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        y,
        m,
        d,
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub async fn run_cli(cmd: Commands) -> Result<(), String> {
    let pool = db::open_and_migrate()
        .await
        .map_err(|e| format!("cannot open database: {}", e))?;
    match cmd {
        Commands::SetParentPassword => {
            let existing = db::get_setting(&pool, auth::PARENT_PASSWORD_KEY)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            if let Some(hash) = existing {
                // Changing: verify the current password first.
                let cur = read_parent_password("Current parent password: ")?;
                let ok = auth::verify_parent_password(&cur, &hash)
                    .map_err(|e| format!("password verification failed: {}", e))?;
                if !ok {
                    return Err("wrong current parent password".to_string());
                }
            }
            let pw1 = read_parent_password("New parent password: ")?;
            if pw1.len() < 8 {
                return Err("parent password must be at least 8 characters".to_string());
            }
            let pw2 = read_parent_password("Repeat new parent password: ")?;
            if pw1 != pw2 {
                return Err("passwords do not match".to_string());
            }
            let hash = auth::hash_parent_password(&pw1)
                .map_err(|e| format!("cannot hash password: {}", e))?;
            db::set_setting(&pool, auth::PARENT_PASSWORD_KEY, &hash)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            println!("Parent password set (Argon2id hash stored in the database).");
            Ok(())
        }
        Commands::IssueToken { label } => {
            require_parent_password(&pool).await?;
            let (token, hash, prefix) = auth::generate_token();
            let id = uuid::Uuid::new_v4().to_string();
            let expires = db::now_secs() + auth::TOKEN_TTL_SECS;
            db::insert_token(&pool, &id, &label, &hash, &prefix, expires)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            println!("Device token issued (valid 90 days, until {}):", fmt_time(expires));
            println!("  label:  {}", label);
            println!("  id:     {}", id);
            println!("  prefix: {}", prefix);
            println!();
            println!("  TOKEN (shown ONCE — copy it now, it is never stored):");
            println!("  {}", token);
            println!();
            println!("Send it as: Authorization: Bearer <token>");
            Ok(())
        }
        Commands::ListTokens => {
            require_parent_password(&pool).await?;
            let tokens = db::list_tokens(&pool)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            if tokens.is_empty() {
                println!("No device tokens issued yet.");
                return Ok(());
            }
            println!(
                "{:<36} {:<8} {:<20} {:<20} {}",
                "id", "prefix", "label", "expires", "status"
            );
            for t in tokens {
                let status = if t.revoked_at.is_some() {
                    "REVOKED".to_string()
                } else if t.expires_at <= db::now_secs() {
                    "EXPIRED".to_string()
                } else {
                    "active".to_string()
                };
                println!(
                    "{:<36} {:<8} {:<20} {:<20} {}",
                    t.id,
                    t.token_prefix,
                    t.label,
                    fmt_time(t.expires_at),
                    status
                );
            }
            Ok(())
        }
        Commands::RevokeToken { target } => {
            require_parent_password(&pool).await?;
            let n = db::revoke_token(&pool, &target)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            if n == 0 {
                Err(format!(
                    "no active token matches id/prefix '{}'",
                    target
                ))
            } else {
                println!("Revoked {} token(s) matching '{}'.", n, target);
                Ok(())
            }
        }

        // ---------- Slice A: ingestion pipeline ----------

        Commands::RegisterSource {
            story_id,
            chapter_ref,
            url,
            file,
            retrieved_date,
            kind,
            note,
        } => {
            if kind != "public_domain" && kind != "parent_upload" {
                return Err("kind must be public_domain or parent_upload".to_string());
            }
            let bytes = std::fs::read(&file)
                .map_err(|e| format!("cannot read source file {}: {}", file, e))?;
            if bytes.is_empty() {
                return Err("source file is empty".to_string());
            }
            let sha = auth::sha256_hex_bytes(&bytes);
            let id = format!("src-{}", &sha[..12]);
            // Store the snapshot text under ../content/sources/ (the
            // repo's snapshot store) unless it is already there.
            let sources_dir = std::path::Path::new("../content/sources");
            let file_name = std::path::Path::new(&file)
                .file_name()
                .ok_or_else(|| "source file has no file name".to_string())?
                .to_string_lossy()
                .to_string();
            let stored_path = sources_dir.join(&file_name);
            let stored_display = stored_path.to_string_lossy().to_string();
            let already_stored = std::fs::canonicalize(&file).ok()
                == std::fs::canonicalize(&stored_path).ok();
            if !already_stored {
                std::fs::create_dir_all(sources_dir).map_err(|e| {
                    format!("cannot create {}: {}", sources_dir.display(), e)
                })?;
                std::fs::write(&stored_path, &bytes).map_err(|e| {
                    format!("cannot store snapshot at {}: {}", stored_display, e)
                })?;
            }
            let date = retrieved_date.unwrap_or_else(|| today_utc());
            db::register_source_snapshot(
                &pool, &id, &story_id, &chapter_ref, &url, &stored_display, &sha, &date,
                &kind, &note,
            )
            .await
            .map_err(|e| format!("db error: {}", e))?;
            println!("Source snapshot registered:");
            println!("  id:             {}", id);
            println!("  story:          {}", story_id);
            println!("  chapter:        {}", chapter_ref);
            println!("  kind:           {}", kind);
            println!("  url:            {}", url);
            println!("  file:           {}", stored_display);
            println!("  sha256:         {}", sha);
            println!("  retrieved_date: {}", date);
            Ok(())
        }
        Commands::Ingest {
            world: world_path,
            source_snapshot,
        } => {
            let bytes = std::fs::read(&world_path)
                .map_err(|e| format!("cannot read world file {}: {}", world_path, e))?;
            let world_hash = auth::sha256_hex_bytes(&bytes);
            let world: World = serde_json::from_slice(&bytes).map_err(|e| {
                format!("cannot parse world file {}: {}", world_path, e)
            })?;
            let snapshot_present = db::get_source_snapshot(&pool, &source_snapshot)
                .await
                .map_err(|e| format!("db error: {}", e))?
                .is_some();
            let checks = ingest::run_checks(&world, snapshot_present);
            let n_pass = checks.iter().filter(|c| c.passed).count();
            println!(
                "Ingestion checks for {} v{} (source_bible {}, snapshot {}):",
                world.story_id,
                world.version,
                if world.source_bible_version.is_empty() {
                    "(none)"
                } else {
                    &world.source_bible_version
                },
                source_snapshot
            );
            for c in &checks {
                println!(
                    "  [{}] {:<20} {}",
                    if c.passed { "PASS" } else { "FAIL" },
                    c.name,
                    c.detail
                );
            }
            let report = serde_json::to_string(
                &checks
                    .iter()
                    .map(|c| {
                        serde_json::json!({"name": c.name, "passed": c.passed, "detail": c.detail})
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_else(|_| "[]".to_string());
            let rows: Vec<(String, String, String)> = checks
                .iter()
                .map(|c| {
                    (
                        c.name.to_string(),
                        if c.passed { "pass".to_string() } else { "fail".to_string() },
                        c.detail.clone(),
                    )
                })
                .collect();
            db::replace_checks(&pool, &world.version, &rows)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            db::upsert_ingested_version(
                &pool,
                &world.version,
                &world_path,
                &world_hash,
                &world.source_bible_version,
                &source_snapshot,
                &report,
            )
            .await
            .map_err(|e| format!("db error: {}", e))?;
            if ingest::all_passed(&checks) {
                println!(
                    "All {} checks passed. Version {} recorded as draft (world sha256 {}).",
                    n_pass, world.version, world_hash
                );
                Ok(())
            } else {
                Err(format!(
                    "{}/{} checks passed; version {} recorded as draft with failing checks — \
                     fix the world file and re-run ingest (it will NOT publish)",
                    n_pass,
                    checks.len(),
                    world.version
                ))
            }
        }
        Commands::RecordReview {
            version,
            reviewer,
            decision,
            note,
            reviewed_at,
        } => {
            if decision != "approved" && decision != "rejected" {
                return Err("decision must be approved or rejected".to_string());
            }
            let row = db::get_story_version(&pool, &version)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            if row.is_none() {
                return Err(format!(
                    "no such version '{}' — run ingest first",
                    version
                ));
            }
            let date = reviewed_at.unwrap_or_else(|| today_utc());
            db::record_review(&pool, &version, &reviewer, &decision, &note, &date)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            println!(
                "Review recorded for version {}: {} by {} on {} ({}).",
                version, decision, reviewer, date, note
            );
            Ok(())
        }
        Commands::Publish { version } => {
            ensure_publishable(&pool, &version).await?;
            db::publish_version(&pool, &version)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            println!(
                "Version {} is now PUBLISHED (any previously published version was unpublished).",
                version
            );
            Ok(())
        }
        Commands::Unpublish { version } => {
            let n = db::unpublish_version(&pool, &version)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            if n == 0 {
                Err(format!("version '{}' is not published", version))
            } else {
                println!("Version {} is now UNPUBLISHED.", version);
                Ok(())
            }
        }
        Commands::Rollback { version } => {
            let row = db::get_story_version(&pool, &version)
                .await
                .map_err(|e| format!("db error: {}", e))?
                .ok_or_else(|| format!("no such version '{}'", version))?;
            if row.published_at.is_none() {
                return Err(format!(
                    "version '{}' was never published — rollback only re-publishes \
                     a version that was published before",
                    version
                ));
            }
            let current = db::current_published(&pool)
                .await
                .map_err(|e| format!("db error: {}", e))?
                .map(|r| r.version);
            ensure_publishable(&pool, &version).await?;
            db::publish_version(&pool, &version)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            match current {
                Some(cur) if cur != version => println!(
                    "Rolled back: version {} unpublished, version {} re-published.",
                    cur, version
                ),
                _ => println!("Version {} re-published.", version),
            }
            Ok(())
        }
        Commands::ListVersions => {
            let versions = db::list_story_versions(&pool)
                .await
                .map_err(|e| format!("db error: {}", e))?;
            if versions.is_empty() {
                println!("No story versions recorded yet.");
                return Ok(());
            }
            println!(
                "{:<8} {:<11} {:<10} {:<16} {:<20} {}",
                "version", "status", "bible", "snapshot", "published_at", "source"
            );
            for v in versions {
                println!(
                    "{:<8} {:<11} {:<10} {:<16} {:<20} {}",
                    v.version,
                    v.status,
                    v.source_bible_version.as_deref().unwrap_or("-"),
                    v.source_snapshot_id.as_deref().unwrap_or("-"),
                    v.published_at.map(fmt_time).unwrap_or_else(|| "-".to_string()),
                    v.source
                );
            }
            Ok(())
        }
    }
}

/// Today's date in UTC, YYYY-MM-DD.
fn today_utc() -> String {
    fmt_time(db::now_secs())[..10].to_string()
}

/// Publish gate (rule 3 + rule 5): the latest automated checks must all
/// pass and the latest human review must be 'approved'.
async fn ensure_publishable(pool: &DbPool, version: &str) -> Result<(), String> {
    let row = db::get_story_version(pool, version)
        .await
        .map_err(|e| format!("db error: {}", e))?
        .ok_or_else(|| format!("no such version '{}' — run ingest first", version))?;
    let _ = row;
    let checks = db::latest_checks(pool, version)
        .await
        .map_err(|e| format!("db error: {}", e))?;
    if checks.is_empty() {
        return Err(format!(
            "version '{}' has no recorded checks — run ingest first",
            version
        ));
    }
    let failed: Vec<&str> = checks
        .iter()
        .filter(|c| c.status != "pass")
        .map(|c| c.check_name.as_str())
        .collect();
    if !failed.is_empty() {
        return Err(format!(
            "version '{}' cannot be published: failing checks: {}",
            version,
            failed.join(", ")
        ));
    }
    match db::latest_review(pool, version)
        .await
        .map_err(|e| format!("db error: {}", e))?
    {
        Some(r) if r.decision == "approved" => Ok(()),
        Some(r) => Err(format!(
            "version '{}' cannot be published: latest human review is '{}' (by {}, {})",
            version, r.decision, r.reviewer, r.reviewed_at
        )),
        None => Err(format!(
            "version '{}' cannot be published: no human review recorded — \
             record one with record-review first",
            version
        )),
    }
}
