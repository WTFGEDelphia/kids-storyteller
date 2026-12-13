//! Per-turn TTS (slice D1 + voice selection): synthesize a turn's
//! final narration text in the session's chosen voice and cache the
//! WAV by content hash.
//!
//! The audio the child hears must be the exact text shown on the page.
//! The old static B01.wav-B08.wav recordings are world-file narration
//! text, while the text shown per turn is the model's live narration —
//! same beat, different words (D1). A per-turn synthesis fixes the
//! mismatch; the static files remain only as a fallback when synthesis
//! fails, so a TTS outage never breaks the story.
//!
//! Voices (2026-12-12): the start screen offers a voice picker
//! (GET /api/voices). The built-in voice is "xiao-ya" (Piper sidecar,
//! mvp/tts/, localhost-only). Additional voices are ViiTorVoice-NAR
//! voice clones defined by an operator-supplied JSON file
//! (env TTS_VOICES_FILE): [{"id", "label", "ref_audio", "ref_text"?}]
//! where ref_audio is a WAV path (absolute, or relative to the JSON
//! file) holding 5-15 s of an authorised adult reference voice. The
//! reference recordings are personal/deployment data and must never be
//! committed to the repo. Synthesis POSTs multipart text +
//! language=zh + ref_audio to {VIITORVOICE_URL}/v1/voice-clone
//! (default http://100.72.217.1:17861, the 65.30 GPU host). An
//! optional emotion tag (env VIITORVOICE_EMOTION_TAG, default off;
//! set e.g. "happy" to enable) is prefixed to the TTS text only — the
//! displayed text never carries the tag — with CFG strength
//! VIITORVOICE_EMOTION_SCALE (default 6.0). On any ViiTorVoice
//! failure the Piper sidecar is tried next, then the caller falls
//! back to static beat audio: a clone-voice outage never breaks the
//! story, it just changes the voice for that turn.
//!
//! Cache key: SHA-256 of "voice_salt|story_version|beat_id|text",
//! where the salt names the voice and, for clones, a hash of the
//! reference audio plus the emotion settings — switching voice never
//! serves audio synthesized by another voice. Identical turns (e.g.
//! the fixed B08 scripted closing) hit the cache and never
//! re-synthesize. Cache dir is data/tts-cache/ (gitignored).

use std::path::{Path, PathBuf};

/// Built-in Piper voice id (always available, the default).
pub const PIPER_VOICE_ID: &str = "xiao-ya";

/// Cache key for one narration text under one voice salt:
/// SHA-256 hex of "salt|version|beat_id|text".
pub fn cache_key(salt: &str, version: &str, beat_id: &str, text: &str) -> String {
    crate::auth::sha256_hex(&format!("{}|{}|{}|{}", salt, version, beat_id, text))
}

/// Path of the cached WAV for a key (key is always 64 hex chars).
pub fn cache_path(cache_dir: &str, key: &str) -> PathBuf {
    Path::new(cache_dir).join(format!("{}.wav", key))
}

enum VoiceKind {
    Piper,
    Viitor {
        /// Reference-voice WAV bytes, sent with every synthesis
        /// request (the gateway is stateless; no voice registration).
        ref_audio: Vec<u8>,
        /// Optional transcript of the reference audio; improves
        /// alignment when known, the gateway accepts its absence.
        ref_text: Option<String>,
    },
}

/// One selectable narration voice.
pub struct Voice {
    pub id: String,
    pub label: String,
    kind: VoiceKind,
}

/// One entry of the TTS_VOICES_FILE JSON array.
#[derive(serde::Deserialize)]
struct VoiceFileEntry {
    id: String,
    label: String,
    ref_audio: String,
    #[serde(default)]
    ref_text: Option<String>,
}

/// Load clone voices from the operator's JSON file. Ref-audio paths
/// resolve relative to the JSON file's directory. Any error is fatal
/// at startup (the caller exits): a configured-but-broken voice list
/// must never silently degrade to Piper-only.
pub fn load_voices_file(path: &str) -> Result<Vec<Voice>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read TTS_VOICES_FILE {}: {}", path, e))?;
    let entries: Vec<VoiceFileEntry> = serde_json::from_str(&raw)
        .map_err(|e| format!("TTS_VOICES_FILE {} is not valid JSON: {}", path, e))?;
    let base = Path::new(path).parent().unwrap_or_else(|| Path::new("."));
    let mut voices = Vec::new();
    for entry in entries {
        if entry.id.is_empty() || entry.id == PIPER_VOICE_ID {
            return Err(format!(
                "TTS_VOICES_FILE {}: voice id {:?} is empty or reserved",
                path, entry.id
            ));
        }
        if voices.iter().any(|v: &Voice| v.id == entry.id) {
            return Err(format!(
                "TTS_VOICES_FILE {}: duplicate voice id {:?}",
                path, entry.id
            ));
        }
        let ref_path = base.join(&entry.ref_audio);
        let ref_audio = std::fs::read(&ref_path).map_err(|e| {
            format!(
                "voice {:?}: cannot read ref_audio {}: {}",
                entry.id,
                ref_path.display(),
                e
            )
        })?;
        if ref_audio.len() < 44 || &ref_audio[0..4] != b"RIFF" {
            return Err(format!(
                "voice {:?}: ref_audio {} is not a WAV file",
                entry.id,
                ref_path.display()
            ));
        }
        voices.push(Voice {
            id: entry.id,
            label: entry.label,
            kind: VoiceKind::Viitor {
                ref_audio,
                ref_text: entry.ref_text.filter(|t| !t.is_empty()),
            },
        });
    }
    Ok(voices)
}

/// Per-turn TTS client: Piper sidecar plus the configured clone
/// voices, with Piper as every clone's fallback.
pub struct TtsClient {
    pub piper_url: String,
    pub viitor_url: String,
    voices: Vec<Voice>,
    emotion_tag: Option<String>,
    emotion_scale: f64,
    http: reqwest::Client,
}

impl TtsClient {
    pub fn new(
        piper_url: String,
        viitor_url: String,
        clone_voices: Vec<Voice>,
        emotion_tag: Option<String>,
        emotion_scale: f64,
    ) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        let mut voices = vec![Voice {
            id: PIPER_VOICE_ID.to_string(),
            label: "小雅".to_string(),
            kind: VoiceKind::Piper,
        }];
        voices.extend(clone_voices);
        Ok(Self {
            piper_url,
            viitor_url,
            voices,
            emotion_tag,
            emotion_scale,
            http,
        })
    }

    /// Selectable voices as (id, label), Piper first.
    pub fn voices(&self) -> Vec<(String, String)> {
        self.voices
            .iter()
            .map(|v| (v.id.clone(), v.label.clone()))
            .collect()
    }

    pub fn has_voice(&self, voice_id: &str) -> bool {
        self.voices.iter().any(|v| v.id == voice_id)
    }

    fn voice(&self, voice_id: &str) -> &Voice {
        // Unknown ids (e.g. a session created before a voice was
        // removed from the config) degrade to Piper, never to an error.
        self.voices
            .iter()
            .find(|v| v.id == voice_id)
            .unwrap_or(&self.voices[0])
    }

    /// Cache salt naming the voice, its reference audio and the
    /// emotion settings, so different voices never share cache files.
    pub fn cache_salt(&self, voice_id: &str) -> String {
        match &self.voice(voice_id).kind {
            VoiceKind::Piper => "piper".to_string(),
            VoiceKind::Viitor { ref_audio, .. } => {
                let digest = crate::auth::sha256_hex_bytes(ref_audio);
                format!(
                    "viitor:{}:{}:{}:{}",
                    voice_id,
                    &digest[..12],
                    self.emotion_tag.as_deref().unwrap_or(""),
                    self.emotion_scale
                )
            }
        }
    }

    /// Synthesize narration text to WAV bytes in the chosen voice.
    /// Clone voices fall back to the Piper sidecar on failure; the
    /// caller falls back to static beat audio when this returns Err.
    pub async fn synthesize(&self, voice_id: &str, text: &str) -> Result<Vec<u8>, String> {
        if let VoiceKind::Viitor {
            ref_audio,
            ref_text,
        } = &self.voice(voice_id).kind
        {
            match self
                .synthesize_viitor(text, ref_audio, ref_text.as_deref())
                .await
            {
                Ok(bytes) => return Ok(bytes),
                Err(e) => {
                    tracing::warn!(
                        voice = %voice_id,
                        error = %e,
                        "viitorvoice synthesis failed; falling back to piper sidecar"
                    );
                }
            }
        }
        self.synthesize_piper(text).await
    }

    async fn synthesize_piper(&self, text: &str) -> Result<Vec<u8>, String> {
        let resp = self
            .http
            .post(format!("{}/synthesize", self.piper_url))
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

    async fn synthesize_viitor(
        &self,
        text: &str,
        ref_audio: &[u8],
        ref_text: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        // Emotion tag prefixes the TTS text only; the page keeps
        // showing the plain narration text.
        let tagged;
        let tts_text = match &self.emotion_tag {
            Some(tag) => {
                tagged = format!("<|emotion-{}|>{}", tag, text);
                &tagged
            }
            None => text,
        };
        let boundary = format!("----wusong-tts-{}", uuid::Uuid::new_v4().simple());
        let body = multipart_body(
            &boundary,
            tts_text,
            ref_text,
            ref_audio,
            self.emotion_tag.as_ref().map(|_| self.emotion_scale),
        );
        let resp = self
            .http
            .post(format!(
                "{}/v1/voice-clone",
                self.viitor_url.trim_end_matches('/')
            ))
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={}", boundary),
            )
            .body(body)
            .send()
            .await
            .map_err(|e| format!("viitorvoice unreachable: {}", e))?;
        if !resp.status().is_success() {
            let detail = resp.text().await.unwrap_or_default();
            let head: String = detail.chars().take(200).collect();
            return Err(format!("viitorvoice error: {}", head));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("viitorvoice read error: {}", e))?;
        // A WAV starts with RIFF; anything else is an error page the
        // gateway returned with a 200, and must not reach the cache.
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" {
            return Err("viitorvoice returned non-WAV audio".to_string());
        }
        Ok(bytes.to_vec())
    }
}

/// Hand-rolled multipart/form-data body for POST /v1/voice-clone:
/// text + language=zh + optional ref_text + optional
/// emotion_guidance_scale + ref_audio file part. (reqwest is built
/// without its multipart feature; the format is small and fixed, so
/// no new dependency is needed.)
fn multipart_body(
    boundary: &str,
    text: &str,
    ref_text: Option<&str>,
    ref_audio: &[u8],
    emotion_scale: Option<f64>,
) -> Vec<u8> {
    let mut body: Vec<u8> = Vec::with_capacity(ref_audio.len() + text.len() + 512);
    let mut field = |body: &mut Vec<u8>, name: &str, value: &str| {
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{}\"\r\n\r\n", name).as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    };
    field(&mut body, "text", text);
    field(&mut body, "language", "zh");
    if let Some(ref_text) = ref_text {
        if !ref_text.is_empty() {
            field(&mut body, "ref_text", ref_text);
        }
    }
    if let Some(scale) = emotion_scale {
        field(&mut body, "emotion_guidance_scale", &scale.to_string());
    }
    body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"ref_audio\"; filename=\"ref.wav\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    body.extend_from_slice(ref_audio);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_is_deterministic() {
        let a = cache_key("piper", "0.2", "B01", "武松出发了。");
        let b = cache_key("piper", "0.2", "B01", "武松出发了。");
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn cache_key_differs_by_salt_text_version_beat() {
        let base = cache_key("piper", "0.2", "B01", "武松出发了。");
        assert_ne!(base, cache_key("viitor:male:abc", "0.2", "B01", "武松出发了。"));
        assert_ne!(base, cache_key("piper", "0.2", "B01", "武松出发了！"));
        assert_ne!(base, cache_key("piper", "0.3", "B01", "武松出发了。"));
        assert_ne!(base, cache_key("piper", "0.2", "B02", "武松出发了。"));
    }

    #[test]
    fn cache_path_is_under_cache_dir() {
        let p = cache_path("data/tts-cache", "ab12");
        assert_eq!(p, Path::new("data/tts-cache/ab12.wav"));
    }

    #[test]
    fn multipart_body_carries_fields_and_audio() {
        let body = multipart_body(
            "BOUND",
            "<|emotion-happy|>武松出发了。",
            Some("参考文本"),
            b"RIFFDATA",
            Some(6.0),
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--BOUND\r\n"));
        assert!(text.contains("name=\"text\"\r\n\r\n<|emotion-happy|>武松出发了。"));
        assert!(text.contains("name=\"language\"\r\n\r\nzh"));
        assert!(text.contains("name=\"ref_text\"\r\n\r\n参考文本"));
        assert!(text.contains("name=\"emotion_guidance_scale\"\r\n\r\n6"));
        assert!(text.contains("name=\"ref_audio\"; filename=\"ref.wav\""));
        assert!(text.contains("RIFFDATA"));
        assert!(text.ends_with("--BOUND--\r\n"));
        // Optional parts absent when not configured.
        let body = multipart_body("BOUND", "武松出发了。", None, b"RIFFDATA", None);
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("ref_text"));
        assert!(!text.contains("emotion_guidance_scale"));
    }

    fn stub_wav() -> Vec<u8> {
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&[0u8; 40]);
        wav.extend_from_slice(b"WAVEdata");
        wav
    }

    fn clone_voice(id: &str) -> Voice {
        Voice {
            id: id.to_string(),
            label: id.to_string(),
            kind: VoiceKind::Viitor {
                ref_audio: stub_wav(),
                ref_text: None,
            },
        }
    }

    async fn spawn_stub(app: axum::Router) -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        port
    }

    fn wav_app(route: &'static str) -> axum::Router {
        axum::Router::new().route(
            route,
            axum::routing::post(move || async move {
                (
                    axum::http::StatusCode::OK,
                    [("content-type", "audio/wav")],
                    stub_wav(),
                )
            }),
        )
    }

    /// Piper voice: POST the text to the sidecar, return WAV verbatim.
    #[tokio::test]
    async fn synthesize_piper_returns_stub_wav() {
        let port = spawn_stub(wav_app("/synthesize")).await;
        let client = TtsClient::new(
            format!("http://127.0.0.1:{}", port),
            "http://127.0.0.1:1".to_string(),
            vec![],
            None,
            6.0,
        )
        .unwrap();
        assert_eq!(client.voices(), vec![("xiao-ya".into(), "小雅".into())]);
        assert!(client.has_voice("xiao-ya"));
        assert!(!client.has_voice("male"));
        assert_eq!(client.cache_salt("xiao-ya"), "piper");
        // Unknown voice ids degrade to Piper, never to an error.
        assert_eq!(client.cache_salt("gone"), "piper");
        let out = client.synthesize("xiao-ya", "武松出发了。").await.unwrap();
        assert_eq!(out, stub_wav());
    }

    /// A sidecar 503 must surface as an error (caller falls back to
    /// static beat audio), never as a panic or empty bytes.
    #[tokio::test]
    async fn synthesize_error_on_sidecar_503() {
        let app = axum::Router::new().route(
            "/synthesize",
            axum::routing::post(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(serde_json::json!({"error": "boom"})),
                )
            }),
        );
        let port = spawn_stub(app).await;
        let client = TtsClient::new(
            format!("http://127.0.0.1:{}", port),
            "http://127.0.0.1:1".to_string(),
            vec![],
            None,
            6.0,
        )
        .unwrap();
        let err = client
            .synthesize("xiao-ya", "武松出发了。")
            .await
            .unwrap_err();
        assert!(err.contains("tts sidecar error"), "unexpected: {}", err);
    }

    /// Clone voice: POSTs multipart (emotion-tagged text + ref_audio)
    /// to /v1/voice-clone and returns the WAV; the cache salt names
    /// the voice so clones never share Piper cache files.
    #[tokio::test]
    async fn synthesize_clone_voice_returns_stub_wav() {
        let app = axum::Router::new().route(
            "/v1/voice-clone",
            axum::routing::post(move |body: axum::body::Bytes| async move {
                let text = String::from_utf8_lossy(&body);
                assert!(text.contains("name=\"ref_audio\""), "body: {}", text);
                assert!(
                    text.contains("<|emotion-happy|>武松出发了。"),
                    "body: {}",
                    text
                );
                (
                    axum::http::StatusCode::OK,
                    [("content-type", "audio/wav")],
                    stub_wav(),
                )
            }),
        );
        let port = spawn_stub(app).await;
        let client = TtsClient::new(
            "http://127.0.0.1:1".to_string(),
            format!("http://127.0.0.1:{}", port),
            vec![clone_voice("male")],
            Some("happy".to_string()),
            6.0,
        )
        .unwrap();
        assert!(client.has_voice("male"));
        assert!(client.cache_salt("male").starts_with("viitor:male:"));
        assert_ne!(client.cache_salt("male"), client.cache_salt("xiao-ya"));
        let out = client.synthesize("male", "武松出发了。").await.unwrap();
        assert_eq!(out, stub_wav());
    }

    /// Clone-voice failure falls back to the Piper sidecar; the story
    /// never breaks because the GPU host is down.
    #[tokio::test]
    async fn synthesize_clone_failure_falls_back_to_piper() {
        let piper_port = spawn_stub(wav_app("/synthesize")).await;
        let viitor_app = axum::Router::new().route(
            "/v1/voice-clone",
            axum::routing::post(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(serde_json::json!({"error": "down"})),
                )
            }),
        );
        let viitor_port = spawn_stub(viitor_app).await;
        let client = TtsClient::new(
            format!("http://127.0.0.1:{}", piper_port),
            format!("http://127.0.0.1:{}", viitor_port),
            vec![clone_voice("male")],
            Some("happy".to_string()),
            6.0,
        )
        .unwrap();
        let out = client.synthesize("male", "武松出发了。").await.unwrap();
        assert_eq!(out, stub_wav());
    }

    /// Voices file: entries load with ref audio resolved relative to
    /// the JSON file; reserved/duplicate ids and non-WAV refs fail.
    #[test]
    fn load_voices_file_parses_and_validates() {
        let dir = std::env::temp_dir().join(format!("wusong-voices-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("male.wav"), stub_wav()).unwrap();
        let good = dir.join("voices.json");
        std::fs::write(
            &good,
            r#"[{"id":"male","label":"男声","ref_audio":"male.wav","ref_text":"你好"}]"#,
        )
        .unwrap();
        let voices = load_voices_file(good.to_str().unwrap()).unwrap();
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].id, "male");
        assert_eq!(voices[0].label, "男声");

        let reserved = dir.join("reserved.json");
        std::fs::write(
            &reserved,
            r#"[{"id":"xiao-ya","label":"x","ref_audio":"male.wav"}]"#,
        )
        .unwrap();
        assert!(load_voices_file(reserved.to_str().unwrap()).is_err());

        let missing = dir.join("missing.json");
        std::fs::write(
            &missing,
            r#"[{"id":"male","label":"男声","ref_audio":"nope.wav"}]"#,
        )
        .unwrap();
        assert!(load_voices_file(missing.to_str().unwrap()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
