//! Per-turn TTS (slice D1): synthesize a turn's final narration text
//! with the Piper xiao_ya sidecar (mvp/tts/) and cache the WAV by
//! content hash.
//!
//! The audio the child hears must be the exact text shown on the page.
//! The old static B01.wav-B08.wav recordings are world-file narration
//! text, while the text shown per turn is the model's live narration —
//! same beat, different words (D1). A per-turn synthesis fixes the
//! mismatch; the static files remain only as a fallback when synthesis
//! fails, so a TTS outage never breaks the story.
//!
//! Cache key: SHA-256 of "story_version|beat_id|narration_text".
//! Identical turns (e.g. the fixed B08 scripted closing) hit the cache
//! and never re-synthesize. Cache dir is data/tts-cache/ (gitignored,
//! never in the repo). The sidecar is localhost-only; the server never
//! sends audio anywhere else.

use std::path::{Path, PathBuf};

/// Cache key for one narration text: SHA-256 hex of
/// "version|beat_id|text".
pub fn cache_key(version: &str, beat_id: &str, text: &str) -> String {
    crate::auth::sha256_hex(&format!("{}|{}|{}", version, beat_id, text))
}

/// Path of the cached WAV for a key (key is always 64 hex chars).
pub fn cache_path(cache_dir: &str, key: &str) -> PathBuf {
    Path::new(cache_dir).join(format!("{}.wav", key))
}

/// Client for the Piper TTS sidecar (mvp/tts/sidecar.py).
pub struct TtsClient {
    pub base_url: String,
    http: reqwest::Client,
}

impl TtsClient {
    pub fn new(base_url: String) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        Ok(Self { base_url, http })
    }

    /// Synthesize narration text to WAV bytes (22050 Hz mono).
    /// The sidecar enforces its own 500-char cap; rule-fixed narration
    /// is ~100 chars, far under it.
    pub async fn synthesize(&self, text: &str) -> Result<Vec<u8>, String> {
        let resp = self
            .http
            .post(format!("{}/synthesize", self.base_url))
            .json(&serde_json::json!({ "text": text }))
            .send()
            .await
            .map_err(|e| format!("tts sidecar unreachable: {}", e))?;
        if !resp.status().is_success() {
            let detail = resp.text().await.unwrap_or_default();
            let head: String = detail.chars().take(200).collect();
            return Err(format!("tts sidecar error: {}", head));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("tts read error: {}", e))?;
        if bytes.is_empty() {
            return Err("tts sidecar returned empty audio".to_string());
        }
        Ok(bytes.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_is_deterministic() {
        let a = cache_key("0.2", "B01", "武松出发了。");
        let b = cache_key("0.2", "B01", "武松出发了。");
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn cache_key_differs_by_text_version_beat() {
        let base = cache_key("0.2", "B01", "武松出发了。");
        assert_ne!(base, cache_key("0.2", "B01", "武松出发了！"));
        assert_ne!(base, cache_key("0.3", "B01", "武松出发了。"));
        assert_ne!(base, cache_key("0.2", "B02", "武松出发了。"));
    }

    #[test]
    fn cache_path_is_under_cache_dir() {
        let p = cache_path("data/tts-cache", "ab12");
        assert_eq!(p, Path::new("data/tts-cache/ab12.wav"));
    }

    /// Synthesize against a stub sidecar: the client must POST the text
    /// and return the WAV bytes verbatim.
    #[tokio::test]
    async fn synthesize_returns_stub_wav() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let wav: Vec<u8> = b"RIFF....WAVE".to_vec();
        let wav_clone = wav.clone();
        let app = axum::Router::new().route(
            "/synthesize",
            axum::routing::post(move || {
                let wav_clone = wav_clone.clone();
                async move {
                    (
                        axum::http::StatusCode::OK,
                        [("content-type", "audio/wav")],
                        wav_clone,
                    )
                }
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let client =
            TtsClient::new(format!("http://127.0.0.1:{}", port)).unwrap();
        let out = client.synthesize("武松出发了。").await.unwrap();
        assert_eq!(out, wav);
    }

    /// A sidecar 503 must surface as an error (caller falls back to
    /// static beat audio), never as a panic or empty bytes.
    #[tokio::test]
    async fn synthesize_error_on_sidecar_503() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = axum::Router::new().route(
            "/synthesize",
            axum::routing::post(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(serde_json::json!({"error": "boom"})),
                )
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let client =
            TtsClient::new(format!("http://127.0.0.1:{}", port)).unwrap();
        let err = client.synthesize("武松出发了。").await.unwrap_err();
        assert!(err.contains("tts sidecar error"), "unexpected: {}", err);
    }
}
