//! Device-token auth + parent password (slice 3).
//!
//! Device tokens: `wusong_<64 hex chars>` (32 random bytes). Only the
//! SHA-256 hex hash is stored in `device_tokens`; the raw token is printed
//! ONCE by the `issue-token` CLI and never written to the DB or logs.
//! Tokens expire 90 days after issue; revocation sets `revoked_at`.
//!
//! Parent password: Argon2id PHC hash in `settings` under
//! `parent_password_hash`. Required for `issue-token`, `revoke-token`,
//! `list-tokens`. Set/changed via the `set-parent-password` CLI command.

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use rand::RngCore;
use sha2::{Digest, Sha256};

pub const TOKEN_PREFIX_STR: &str = "wusong_";
/// Token validity: 90 days, in seconds.
pub const TOKEN_TTL_SECS: i64 = 90 * 24 * 3600;
pub const PARENT_PASSWORD_KEY: &str = "parent_password_hash";

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Generate a fresh device token. Returns (raw_token, sha256_hex, prefix).
/// `prefix` is the first 8 hex chars of the random part — used to identify
/// the token in `list-tokens` output and `revoke-token`.
pub fn generate_token() -> (String, String, String) {
    let mut raw_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw_bytes);
    let random_hex = hex_encode(&raw_bytes);
    let token = format!("{}{}", TOKEN_PREFIX_STR, random_hex);
    let hash = sha256_hex(&token);
    let prefix = random_hex[..8].to_string();
    (token, hash, prefix)
}

/// SHA-256 hex digest of bytes.
pub fn sha256_hex_bytes(b: &[u8]) -> String {
    hex_encode(&Sha256::digest(b))
}

/// SHA-256 hex digest of a token (or any string).
pub fn sha256_hex(s: &str) -> String {
    sha256_hex_bytes(s.as_bytes())
}

/// Parse an `Authorization: Bearer <token>` header value; None if absent
/// or malformed. The returned token is never logged.
pub fn bearer_token(header: &str) -> Option<String> {
    let t = header.strip_prefix("Bearer ")?;
    let t = t.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

// ---------- parent password (Argon2id) ----------

pub fn hash_parent_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default().hash_password(password.as_bytes(), &salt)?;
    Ok(hash.to_string())
}

pub fn verify_parent_password(
    password: &str,
    stored_phc: &str,
) -> Result<bool, argon2::password_hash::Error> {
    let parsed = PasswordHash::new(stored_phc)?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_roundtrip_hash() {
        let (token, hash, prefix) = generate_token();
        assert!(token.starts_with(TOKEN_PREFIX_STR));
        assert_eq!(token.len(), TOKEN_PREFIX_STR.len() + 64);
        assert_eq!(sha256_hex(&token), hash);
        assert_eq!(prefix.len(), 8);
        assert!(token[TOKEN_PREFIX_STR.len()..].starts_with(&prefix));
        // A different token hashes differently.
        let (_, hash2, _) = generate_token();
        assert_ne!(hash, hash2);
    }

    #[test]
    fn bearer_parsing() {
        assert_eq!(bearer_token("Bearer wusong_abc"), Some("wusong_abc".to_string()));
        assert_eq!(bearer_token("bearer wusong_abc"), None);
        assert_eq!(bearer_token("Bearer "), None);
        assert_eq!(bearer_token(""), None);
    }

    #[test]
    fn parent_password_hash_verify() {
        let h = hash_parent_password("correct horse battery staple").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_parent_password("correct horse battery staple", &h).unwrap());
        assert!(!verify_parent_password("wrong password", &h).unwrap());
    }
}
