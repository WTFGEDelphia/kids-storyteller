//! CLI subcommands for device-token + parent-password management (slice 3).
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

use crate::auth;
use crate::db::{self, DbPool};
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
    }
}
