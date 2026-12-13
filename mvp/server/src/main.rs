//! Wu Song fights the tiger — kids AI storytelling MVP server (slice 3).
//!
//! Axum + Tokio. World file: SOURCE_BIBLE v0.2 (mvp/content/world.json).
//! One Qwen chat call per turn (B01–B07); B08 is a fixed scripted closing
//! with no model call. Rule fixes from the validated Python run
//! (validation/validate_wusong_golden_rulefix.py) are enforced here:
//! hard-trim to 3 sentences (no retry since 2026-12-12), alcohol rule,
//! banned-term interception with safe fallback narration.
//!
//! Slice 3: sessions + turns persist in SQLite (`data/wusong.db`,
//! migrations in `migrations/`, applied on startup). Sessions survive a
//! server restart with beat progress intact. Device-token auth
//! (Authorization: Bearer) guards every session/turn/audio endpoint;
//! /api/health and static web files stay public. Token issue/revoke is a
//! CLI subcommand gated by the Argon2id parent password (see cli.rs).
//!
//! Env:
//! WORLD_PATH default../content/world.json
//! AUDIO_DIR default../content/audio/
//! WEB_DIR default../clients/web/
//! PORT default 8080
//! DATABASE_PATH default data/wusong.db
//! QWEN_BASE_URL default http://100.72.217.1:18000/v1
//! QWEN_MODEL default qwen4-35b-a3b
//! QWEN_API_KEY required for live narration (never hardcoded, never logged)
//! TUNNEL_PROXY optional; else derived from HTTPS_PROXY (:3128 ->:3130)
//! TTS_SIDECAR_URL default http://127.0.0.1:8766 (Piper xiao_ya sidecar)
//! TTS_CACHE_DIR default data/tts-cache (per-turn audio, gitignored)
//! TTS_VOICES_FILE optional JSON list of ViiTorVoice clone voices
//!   [{"id","label","ref_audio","ref_text"?}] for the voice picker
//!   (GET /api/voices); ref recordings are deployment data, never in git
//! VIITORVOICE_URL default http://100.72.217.1:17861 (clone gateway)
//! VIITORVOICE_EMOTION_TAG default off (set e.g. "happy" to enable; shifts clone pitch)
//! VIITORVOICE_EMOTION_SCALE default 6.0 (emotion CFG strength)

mod auth;
mod cli;
mod db;
mod free_talk;
mod ingest;
mod qwen;
mod rules;
mod tts;
mod world;

use axum::{
extract::{Path, State},
http::{header, StatusCode},
middleware,
response::{IntoResponse, Response},
routing::{get, post},
Json, Router,
};
use clap::Parser;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use free_talk::{FreeState, Progress};
use qwen::{
    system_prompt_for_beat, system_prompt_for_free, system_prompt_for_free_speech,
    QwenClient, QwenConfig,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc, time::Instant};
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use tracing::{info, warn};
use tts::TtsClient;
use uuid::Uuid;
use world::World;

#[derive(Debug, Clone)]
struct Session {
id: String,
story_id: String,
version: String,
current_beat_id: String,
age_band: String,
/// Free-conversation entry (2026-12-11): "guided" (fixed B01-B08 main
/// line, default) or "free" (free talk inside the story framework).
mode: String,
/// Narration voice id chosen at creation: "xiao-ya" (Piper, default)
/// or a ViiTorVoice clone voice from TTS_VOICES_FILE.
voice: String,
/// Free-mode progress (persisted as JSON in sessions.free_state).
free_state: FreeState,
finished: bool,
/// Mirrors the DB row_version (optimistic concurrency, slice 3).
row_version: i64,
/// (beat_id, choice_id, choice_text) — choices never change the main line.
history: Vec<(String, Option<String>, Option<String>)>,
/// Last 6 exchanges for the model context window: (role, text).
chat_history: Vec<(String, String)>,
}

struct AppState {
world: World,
audio_dir: String,
qwen: QwenClient,
db: db::DbPool,
sessions: RwLock<HashMap<String, Session>>,
/// Slice C: faster-whisper sidecar base URL (env STT_SIDECAR_URL,
/// default http://127.0.0.1:8765). The server only forwards audio there;
/// if it is down, POST /api/stt answers 503 and the story flow is unaffected.
stt_url: String,
stt_client: reqwest::Client,
/// Slice D1: Piper TTS sidecar (env TTS_SIDECAR_URL, default
/// http://127.0.0.1:8766) + per-turn audio cache dir (env TTS_CACHE_DIR,
/// default data/tts-cache). If synthesis fails, the turn still succeeds
/// with the static beat audio; TTS never breaks the story.
tts: TtsClient,
tts_cache_dir: String,
}

type SharedState = Arc<AppState>;

// ---------- request / response types ----------

#[derive(Debug, Deserialize)]
struct CreateSessionReq {
age_band: String,
/// Free-conversation entry: "guided" (default) | "free".
#[serde(default)]
mode: Option<String>,
/// Narration voice id from GET /api/voices (default "xiao-ya").
#[serde(default)]
voice: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreateSessionResp {
session_id: String,
story_id: String,
version: String,
current_beat_id: String,
age_band: String,
mode: String,
voice: String,
}

#[derive(Debug, Serialize)]
struct SessionInfo {
session_id: String,
story_id: String,
version: String,
age_band: String,
mode: String,
voice: String,
current_beat_id: String,
covered_beats: Vec<String>,
finished: bool,
row_version: i64,
turns: i64,
created_at: i64,
updated_at: i64,
}

#[derive(Debug, Deserialize)]
struct TurnReq {
#[serde(default)]
choice_id: Option<String>,
#[serde(default)]
choice_text: Option<String>,
/// Slice D2 (call mode): the child's free speech, transcribed by STT.
/// When non-empty, the server replies in-beat WITHOUT advancing the beat;
/// the beat advances only when the child picks a choice.
#[serde(default)]
child_text: Option<String>,
}

#[derive(Debug, Serialize)]
struct ChoiceOut {
id: String,
label: String,
}

#[derive(Debug, Serialize)]
struct TurnResp {
session_id: String,
beat_id: String,
next_beat_id: Option<String>,
text: String,
audio_url: String,
/// Slice D1: true when audio_url is per-turn TTS audio of this exact
/// text; false when it fell back to the static beat recording.
tts_audio: bool,
choices: Vec<ChoiceOut>,
is_end: bool,
fallback: bool,
#[serde(skip_serializing_if = "is_false")]
intercepted: bool,
#[serde(skip_serializing_if = "is_false")]
scripted: bool,
/// Slice D2: true when this turn is a free-speech reply that did NOT
/// advance the beat (call mode); the client keeps the same choices.
#[serde(skip_serializing_if = "is_false")]
free_speech: bool,
/// Free-conversation entry: the session mode ("guided" | "free").
mode: String,
/// Beats covered so far, in story order. Guided: B01..=narrated beat.
/// Free: the tracker's covered list.
covered_beats: Vec<String>,
}

fn is_false(b: &bool) -> bool {
!*b
}

#[derive(Debug, Serialize)]
struct ErrorResp {
error: String,
}

fn err(status: StatusCode, msg: &str) -> Response {
(status, Json(ErrorResp { error: msg.to_string()})).into_response()
}

// ---------- auth middleware (slice 3) ----------

/// Require `Authorization: Bearer <device-token>` on protected routes.
/// Only the SHA-256 hash is ever compared (see db::verify_token_hash);
/// the raw token never reaches a log. Missing/invalid/expired/revoked
/// tokens get 401. /api/health and static files are NOT behind this.
async fn require_token(
State(state): State<SharedState>,
req: axum::http::Request<axum::body::Body>,
next: middleware::Next,
) -> Response {
let token = req
.headers()
.get(header::AUTHORIZATION)
.and_then(|v| v.to_str().ok())
.and_then(auth::bearer_token);
match token {
Some(t) => {
let hash = auth::sha256_hex(&t);
match db::verify_token_hash(&state.db, &hash).await {
Ok(Some(_)) => next.run(req).await,
Ok(None) => err(
StatusCode::UNAUTHORIZED,
"unauthorized: invalid, expired or revoked device token",
),
Err(e) => {
warn!("token verification db error: {}", e);
err(StatusCode::INTERNAL_SERVER_ERROR, "auth lookup failed")
}
}
}
None => err(
StatusCode::UNAUTHORIZED,
"unauthorized: missing Authorization: Bearer <token>",
),
}
}

// ---------- session loading (slice 3) ----------

/// Rebuild an in-memory Session from its DB row + last 3 turns.
/// chat_history is reconstructed exactly as post_turn builds it, so a
/// resumed session keeps the same model context window.
async fn load_session_from_db(
pool: &db::DbPool,
row: db::SessionRow,
story_id: &str,
) -> Result<Session, sqlx::Error> {
let turns = db::last_turns(pool, &row.id, 3).await?;
let mut chat_history: Vec<(String, String)> = Vec::new();
let mut history: Vec<(String, Option<String>, Option<String>)> = Vec::new();
for t in &turns {
let choice: serde_json::Value =
serde_json::from_str(&t.choices).unwrap_or(serde_json::json!({}));
let cid = choice
.get("choice_id")
.and_then(|v| v.as_str())
.map(|s| s.to_string());
let ctext = choice
.get("choice_text")
.and_then(|v| v.as_str())
.map(|s| s.to_string());
history.push((t.beat_id.clone(), cid, ctext.clone()));
chat_history.push((
"user".to_string(),
match &ctext {
Some(t) => format!("孩子说：{}", t),
None => "孩子想继续听故事。".to_string(),
},
));
chat_history.push(("assistant".to_string(), t.narration_text.clone()));
}
Ok(Session {
id: row.id,
story_id: story_id.to_string(),
version: row.story_version,
current_beat_id: row.current_beat,
age_band: row.age_band,
mode: if row.mode == "free" { "free".to_string() } else { "guided".to_string() },
voice: row.voice,
free_state: FreeState::from_json(&row.free_state),
finished: row.finished!= 0,
row_version: row.row_version,
history,
chat_history,
})
}

/// Get a session from the in-memory cache, loading from SQLite on a miss
/// (i.e. after a server restart). Returns Ok(None) if it exists nowhere.
async fn get_or_load_session(
state: &SharedState,
session_id: &str,
) -> Result<Option<Session>, sqlx::Error> {
if let Some(s) = state.sessions.read().await.get(session_id) {
return Ok(Some(s.clone()));
}
let Some(row) = db::get_session(&state.db, session_id).await? else {
return Ok(None);
};
let session = load_session_from_db(&state.db, row, &state.world.story_id).await?;
state
.sessions
.write()
.await
.insert(session_id.to_string(), session.clone());
Ok(Some(session))
}

// ---------- handlers ----------

async fn health(State(state): State<SharedState>) -> Json<serde_json::Value> {
Json(serde_json::json!({
"status": "ok",
"story": state.world.story_id,
"version": state.world.version,
"model": state.qwen.config.model,
"voices": state.tts.voices().iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
}))
}

/// Voice picker list for the start screen: Piper xiao_ya first, then
/// the configured ViiTorVoice clone voices.
async fn list_voices(State(state): State<SharedState>) -> Json<serde_json::Value> {
Json(serde_json::json!({
"default": tts::PIPER_VOICE_ID,
"voices": state.tts.voices().iter().map(|(id, label)| {
serde_json::json!({ "id": id, "label": label })
}).collect::<Vec<_>>(),
}))
}

/// Voice preview for the picker: synthesize one fixed sample line in
/// the requested voice (cached like turn audio) and return its URL.
async fn voice_preview(
State(state): State<SharedState>,
Path(voice_id): Path<String>,
) -> Response {
if !state.tts.has_voice(&voice_id) {
return err(StatusCode::NOT_FOUND, "unknown voice");
}
let sample = "你好呀，我来给你讲武松打虎的故事，咱们出发吧！";
let version = state.world.version.clone();
let (audio_url, tts_audio, _tts_ms) =
synthesize_turn_audio(&state, "preview", &version, "preview", sample, &voice_id).await;
if !tts_audio {
return err(StatusCode::SERVICE_UNAVAILABLE, "preview synthesis failed");
}
Json(serde_json::json!({ "voice": voice_id, "audio_url": audio_url })).into_response()
}

async fn create_session(
State(state): State<SharedState>,
Json(req): Json<CreateSessionReq>,
) -> Response {
if req.age_band!= "3-4" && req.age_band!= "5-6" {
return err(
StatusCode::BAD_REQUEST,
"age_band must be \"3-4\" or \"5-6\"",
);
}
let mode = match req.mode.as_deref() {
None | Some("guided") => "guided".to_string(),
Some("free") => "free".to_string(),
Some(_) => {
return err(
StatusCode::BAD_REQUEST,
"mode must be \"guided\" or \"free\"",
);
}
};
let voice = match req.voice.as_deref() {
None => tts::PIPER_VOICE_ID.to_string(),
Some(v) if state.tts.has_voice(v) => v.to_string(),
Some(_) => {
return err(
StatusCode::BAD_REQUEST,
"voice must be one of GET /api/voices",
);
}
};
let id = Uuid::new_v4().to_string();
// Persist first so a crash between DB and memory cannot lose the session.
if let Err(e) = db::insert_session(&state.db, &id, &req.age_band, &state.world.version, &mode, &voice).await
{
warn!("failed to persist new session {}: {}", id, e);
return err(StatusCode::INTERNAL_SERVER_ERROR, "failed to create session");
}
let session = Session {
id: id.clone(),
story_id: state.world.story_id.clone(),
version: state.world.version.clone(),
current_beat_id: "B01".to_string(),
age_band: req.age_band.clone(),
mode: mode.clone(),
voice: voice.clone(),
free_state: FreeState::new(),
finished: false,
row_version: 0,
history: Vec::new(),
chat_history: Vec::new(),
};
state.sessions.write().await.insert(id.clone(), session);
info!(session_id = %id, age_band = %req.age_band, mode = %mode, voice = %voice, "session created");
Json(CreateSessionResp {
session_id: id,
story_id: state.world.story_id.clone(),
version: state.world.version.clone(),
current_beat_id: "B01".to_string(),
age_band: req.age_band,
mode,
voice,
})
.into_response()
}

async fn get_session(
State(state): State<SharedState>,
Path(session_id): Path<String>,
) -> Response {
match get_or_load_session(&state, &session_id).await {
Ok(Some(s)) => {
let turns = db::count_turns(&state.db, &session_id).await.unwrap_or(0);
let (created_at, updated_at) =
match db::get_session(&state.db, &session_id).await {
Ok(Some(row)) => (row.created_at, row.updated_at),
_ => (0, 0),
};
Json(SessionInfo {
session_id: s.id,
story_id: s.story_id,
version: s.version,
age_band: s.age_band,
mode: s.mode.clone(),
voice: s.voice.clone(),
current_beat_id: s.current_beat_id.clone(),
covered_beats: if s.mode == "free" {
s.free_state.covered_sorted()
} else {
free_talk::covered_upto(&s.current_beat_id)
},
finished: s.finished,
row_version: s.row_version,
turns,
created_at,
updated_at,
})
.into_response()
}
Ok(None) => err(StatusCode::NOT_FOUND, "session not found"),
Err(e) => {
warn!("session lookup db error: {}", e);
err(StatusCode::INTERNAL_SERVER_ERROR, "session lookup failed")
}
}
}

async fn post_turn(
State(state): State<SharedState>,
Path(session_id): Path<String>,
Json(req): Json<TurnReq>,
) -> Response {
let started = Instant::now();
// Load from SQLite on a miss (server restart resume path).
let loaded = match get_or_load_session(&state, &session_id).await {
Ok(Some(s)) => s,
Ok(None) => return err(StatusCode::NOT_FOUND, "session not found"),
Err(e) => {
warn!("session load db error: {}", e);
return err(StatusCode::INTERNAL_SERVER_ERROR, "session lookup failed");
}
};
// Free-conversation entry: a separate turn flow (post_turn_free). The
// guided flow below is untouched by free mode.
if loaded.mode == "free" {
return post_turn_free(state, session_id, req).await;
}
let mut sessions = state.sessions.write().await;
let Some(session) = sessions.get_mut(&session_id) else {
return err(StatusCode::NOT_FOUND, "session not found");
};
if session.finished {
return err(StatusCode::CONFLICT, "session finished (story ended at B08)");
}
let beat_id = session.current_beat_id.clone();
let age_band = session.age_band.clone();
let version = session.version.clone();
let voice = session.voice.clone();
let Some(beat) = state.world.beat(&beat_id).cloned() else {
return err(StatusCode::INTERNAL_SERVER_ERROR, "world file has no such beat");
};
// Slice D2: free speech (call mode) — the child said something that is
// not one of the beat's choices. The reply stays in this beat; only a
// choice advances the story. B08 is always the scripted closing.
let child_text = req.child_text.clone().unwrap_or_default();
let free_speech =
!child_text.trim().is_empty() && !beat.scripted_closing && beat.id != "B08";
// Record what the child said/did (it never changes the main line,
// per SOURCE_BIBLE §7).
let said = if free_speech {
Some(child_text.clone())
} else {
req.choice_text.clone()
};
session
.history
.push((beat_id.clone(), req.choice_id.clone(), said));
let choice_label = req
.choice_text
.clone()
.or_else(|| {
req.choice_id.as_ref().and_then(|cid| {
beat.choices
.for_age_band(&age_band)
.iter()
.find(|c| &c.id == cid)
.map(|c| c.text.clone())
})
});

// Slice E 讲问对齐 (2026-12-11): a turn's narration and its choices must
// belong to the SAME beat. Before this fix the server narrated the current
// beat but returned the NEXT beat's choices, so every question was asked
// one beat before its scene was told (B01 text + B02 question).
// Now a real choice answers the current beat's question: advance first,
// narrate the NEXT beat and return ITS choices. start / continue / empty /
// unknown-id turns (and free speech) do NOT advance: they narrate the
// current beat and return ITS choices. `next_beat_id` in the response is
// the session's current beat after the turn (== narrated beat, None only
// at the B08 end), the same observable invariant as before.
let choice_matched = req.choice_id.as_ref().map_or(false, |cid| {
beat.choices
.for_age_band(&age_band)
.iter()
.any(|c| &c.id == cid)
});
let advancing = !free_speech && choice_matched;
let narrated_beat: crate::world::Beat = if advancing {
match beat
.next_beat_id
.as_ref()
.and_then(|id| state.world.beat(id))
{
Some(nb) => nb.clone(),
// Defensive: no next beat but the session is not finished (cannot
// happen — B08 ends the session). Stay on the current beat.
None => beat.clone(),
}
} else {
beat.clone()
};
let narrated_id = narrated_beat.id.clone();
// Clone what the model call needs, then drop the lock while awaiting.
let chat_history: Vec<(String, String)> = session.chat_history.clone();
drop(sessions);

let canonical_alcohol = state.world.canonical_alcohol_explanation().to_string();
let mut fallback = false;
let mut intercepted = false;
let mut scripted = false;

let text: String;
if narrated_beat.scripted_closing || narrated_beat.id == "B08" {
// Rule fix 2: B08 closing is fixed scripted text, NO model call.
scripted = true;
text = state.world.scripted_closing().to_string();
info!(session_id = %session_id, beat_id = %narrated_id, "B08 scripted closing, no model call");
} else {
let (system, user) = if free_speech {
// Slice D2: answer the child's own words inside this beat; the
// reply must not advance the story (see system_prompt_for_free_speech).
(
system_prompt_for_free_speech(&state.world, &beat, &age_band, &child_text),
format!("孩子（{}岁档）说：{}", age_band, child_text),
)
} else {
let system =
system_prompt_for_beat(&state.world, &narrated_beat, &age_band, choice_label.as_deref());
let user = match &choice_label {
Some(t) => format!("孩子（{}岁档）说：{}", age_band, t),
None => format!("孩子（{}岁档）想继续听故事。", age_band),
};
(system, user)
};
// Exactly ONE Qwen call per turn. The old retry-once rule (second
// full generation when the reply exceeded 3 sentences) was removed
// 2026-12-12: live logs showed attempts=2 + trim=true on nearly
// every turn, i.e. the retry rarely fixed the length but doubled
// the child's wait. Hard-trim below still enforces <=3 sentences.
let mut attempts = 0;
let mut generated: Option<String> = None;
let mut call_error: Option<String> = None;
match state.qwen.chat(&system, &chat_history, &user).await {
Ok(t) => {
attempts = 1;
generated = Some(t);
}
Err(e) => call_error = Some(e),
}
let raw = match generated {
Some(t) => t,
None => {
// Qwen error / timeout / empty content -> world-file fallback.
fallback = true;
let e = call_error.unwrap_or_else(|| "unknown Qwen error".to_string());
warn!(session_id = %session_id, beat_id = %narrated_id, "Qwen call failed ({}); using world-file fallback narration", e);
narrated_beat.narration_text.clone()
}
};
// Rule fix 1b + 3: hard-trim to 3 sentences, alcohol explanation.
let (mut fixed, trim_fired, alcohol_fired) =
rules::apply_rules(&raw, &canonical_alcohol);
if trim_fired || alcohol_fired {
info!(session_id = %session_id, beat_id = %narrated_id, attempts = attempts, trim = trim_fired, alcohol_rule = alcohol_fired, "rule fixes applied");
}
// Banned-term interception: replace the whole turn with the safe
// world-file narration and log it. No banned term in the response.
if let Some(term) = rules::find_banned_term(&fixed, &state.world.banned_terms) {
warn!(session_id = %session_id, beat_id = %narrated_id, term = term, "BANNED TERM intercepted; replacing turn with safe fallback narration");
intercepted = true;
let (safe, _, _) =
rules::apply_rules(&narrated_beat.narration_text, &canonical_alcohol);
fixed = safe;
}
if fixed.trim().is_empty() {
// Last resort: never return an empty text.
fallback = true;
let (safe, _, _) =
rules::apply_rules(&narrated_beat.narration_text, &canonical_alcohol);
fixed = safe;
}
text = fixed;
}

// Advance along the fixed main line B01..B08; choices do not branch.
// Slice D2: a free-speech reply does NOT advance — same beat, same
// choices, so the child can still pick one to move on. Slice E: the
// returned choices always belong to the narrated beat (see above), so
// free speech and start/continue turns keep the current beat's choices
// and a choice turn returns the next beat's choices. is_end is true
// only when the narrated beat is the B08 scripted closing.
let is_end = !free_speech && narrated_beat.next_beat_id.is_none();
let next_beat_id = if is_end {
None
} else {
Some(narrated_id.clone())
};
let choices: Vec<ChoiceOut> = narrated_beat
.choices
.for_age_band(&age_band)
.iter()
.map(|c| ChoiceOut { id: c.id.clone(), label: c.text.clone() })
.collect();

let wall_ms = started.elapsed().as_millis() as i64;

// Commit the turn: persist to SQLite FIRST (turn row + optimistic
// session update in one transaction), then update in-memory state.
// If the DB commit fails, the session is NOT advanced.
let mut sessions = state.sessions.write().await;
if let Some(session) = sessions.get_mut(&session_id) {
let choices_json = if free_speech {
serde_json::json!({ "child_text": child_text }).to_string()
} else {
match (&req.choice_id, &choice_label) {
(None, None) => "{}".to_string(),
(cid, ctext) => serde_json::json!({
"choice_id": cid,
"choice_text": ctext,
})
.to_string(),
}
};
match db::commit_turn(
&state.db,
&session_id,
session.row_version,
&narrated_id,
&text,
&choices_json,
fallback,
wall_ms,
next_beat_id.as_deref(),
is_end,
None,
)
.await
{
Ok(true) => {
session.row_version += 1;
}
Ok(false) => {
warn!(session_id = %session_id, beat_id = %narrated_id, "optimistic row_version conflict; turn not committed");
return err(
StatusCode::CONFLICT,
"session was modified concurrently; retry the turn",
);
}
Err(e) => {
warn!(session_id = %session_id, beat_id = %narrated_id, "failed to persist turn: {}", e);
return err(StatusCode::INTERNAL_SERVER_ERROR, "failed to persist turn");
}
}
let history_user = if free_speech {
format!("孩子说：{}", child_text)
} else {
match &choice_label {
Some(t) => format!("孩子说：{}", t),
None => "孩子想继续听故事。".to_string(),
}
};
session.chat_history.push(("user".to_string(), history_user));
session.chat_history.push(("assistant".to_string(), text.clone()));
if session.chat_history.len() > 6 {
let excess = session.chat_history.len() - 6;
session.chat_history.drain(..excess);
}
match &next_beat_id {
Some(nb) => session.current_beat_id = nb.clone(),
None => {
session.finished = true;
}
}
}
drop(sessions);

// Slice D1: per-turn TTS (shared with free mode — see
// synthesize_turn_audio). The turn is already committed above, so TTS
// can never break it.
let (audio_url, tts_audio, tts_ms) =
synthesize_turn_audio(&state, &session_id, &version, &narrated_id, &text, &voice).await;

info!(
session_id = %session_id, beat_id = %narrated_id,
next_beat_id =?next_beat_id, wall_ms = wall_ms,
tts_ms = tts_ms, tts_audio = tts_audio,
free_speech = free_speech,
fallback = fallback, intercepted = intercepted, scripted = scripted,
sentences = rules::sentence_count(&text),
"turn done"
);
Json(TurnResp {
session_id: session_id.clone(),
beat_id: narrated_id.clone(),
next_beat_id,
text,
audio_url,
tts_audio,
choices,
is_end,
fallback,
intercepted,
scripted,
free_speech,
mode: "guided".to_string(),
covered_beats: free_talk::covered_upto(&narrated_id),
})
.into_response()
}

/// Slice D1: per-turn TTS — synthesize the exact displayed text so the
/// audio always matches the page. Cache by (version, beat, text); a
/// cache hit (e.g. the fixed B08 scripted closing) never re-synthesizes.
/// Synthesis failure falls back to the static beat audio.
/// Returns (audio_url, tts_audio, tts_ms).
async fn synthesize_turn_audio(
state: &SharedState,
session_id: &str,
version: &str,
beat_id: &str,
text: &str,
voice: &str,
) -> (String, bool, i64) {
let tts_started = Instant::now();
let tts_key = tts::cache_key(&state.tts.cache_salt(voice), version, beat_id, text);
let tts_file = tts::cache_path(&state.tts_cache_dir, &tts_key);
let (audio_url, tts_audio) = if tts_file.exists() {
info!(session_id = %session_id, beat_id = %beat_id, "tts cache hit");
(format!("/api/audio/tts/{}.wav", tts_key), true)
} else {
match tokio::time::timeout(
std::time::Duration::from_secs(10),
state.tts.synthesize(voice, text),
)
.await
{
Ok(Ok(bytes)) => {
// Write temp + rename so a concurrent read never sees a half file.
let tmp = tts_file.with_extension("wav.tmp");
let written = match tokio::fs::write(&tmp, &bytes).await {
Ok(()) => tokio::fs::rename(&tmp, &tts_file).await.is_ok(),
Err(_) => false,
};
if written {
(format!("/api/audio/tts/{}.wav", tts_key), true)
} else {
warn!(session_id = %session_id, beat_id = %beat_id, "tts cache write failed; static audio fallback");
let _ = tokio::fs::remove_file(&tmp).await;
(format!("/api/audio/{}.wav", beat_id), false)
}
}
Ok(Err(e)) => {
warn!(session_id = %session_id, beat_id = %beat_id, "tts synthesis failed ({}); static audio fallback", e);
(format!("/api/audio/{}.wav", beat_id), false)
}
Err(_) => {
warn!(session_id = %session_id, beat_id = %beat_id, "tts synthesis timed out (10s); static audio fallback");
(format!("/api/audio/{}.wav", beat_id), false)
}
}
};
let tts_ms = tts_started.elapsed().as_millis() as i64;
(audio_url, tts_audio, tts_ms)
}

// ---------- free-conversation entry ("自由聊故事") ----------
//
// The guided flow above is untouched. A free session narrates inside the
// story framework (see qwen::system_prompt_for_free) instead of the fixed
// main line, and the free_talk progress tracker guards every reply:
// stay / advance one beat / regenerate once on skip-or-spoiler, else fall
// back to the current-beat world narration. Free speech never moves the
// story; only continue turns do. B08 is the same fixed scripted closing
// as guided mode, with no model call.
async fn post_turn_free(
state: SharedState,
session_id: String,
req: TurnReq,
) -> Response {
let started = Instant::now();
let mut sessions = state.sessions.write().await;
let Some(session) = sessions.get_mut(&session_id) else {
return err(StatusCode::NOT_FOUND, "session not found");
};
if session.finished {
return err(StatusCode::CONFLICT, "session finished (story ended at B08)");
}
// Self-heal: the tracker current beat always mirrors the session beat.
let mut free_state = session.free_state.clone();
free_state.current = session.current_beat_id.clone();
let age_band = session.age_band.clone();
let version = session.version.clone();
let voice = session.voice.clone();
let current_id = session.current_beat_id.clone();
let Some(beat) = state.world.beat(&current_id).cloned() else {
return err(StatusCode::INTERNAL_SERVER_ERROR, "world file has no such beat");
};
let child_text = req.child_text.clone().unwrap_or_default();
let free_speech = !child_text.trim().is_empty();
// Any choice_id ("continue" / "start" / empty / anything else) is a
// continue in free mode: there is no choice matching here.
let is_start_turn = free_state.covered.is_empty()
&& matches!(req.choice_id.as_deref(), Some("start") | None)
&& !free_speech;
session.history.push((
current_id.clone(),
req.choice_id.clone(),
if free_speech {
Some(child_text.clone())
} else {
req.choice_text.clone()
},
));
let chat_history: Vec<(String, String)> = session.chat_history.clone();
drop(sessions);

let canonical_alcohol = state.world.canonical_alcohol_explanation().to_string();
let mut fallback = false;
let mut intercepted = false;
let mut scripted = false;
let mut outcome = Progress::Stay;
let mut is_end = false;

let text: String;
if current_id == "B08" {
// The B08 continue turn delivers the same fixed scripted closing as
// guided mode; no model call.
scripted = true;
text = state.world.scripted_closing().to_string();
free_state.mark_covered("B08");
is_end = true;
info!(session_id = %session_id, beat_id = "B08", "free B08 scripted closing, no model call");
} else {
// Force-advance: a continue turn ("继续讲", incl. auto-play) after the
// story has already stayed on this beat twice must move forward. The
// old >=3 nudge let the model linger on B01 for five turns while
// auto-play was on, and the Skip fallback replayed the B01 opening
// text, which sounded like the story restarting from section 1.
// The beat this turn narrates is the next beat when forcing, else the
// current beat; every fallback below uses the target beat so the story
// only ever moves forward, never rewinds.
let next_beat = beat
.next_beat_id
.as_deref()
.and_then(|id| state.world.beat(id).cloned());
let force_advance =
free_talk::should_force_advance(&free_state, free_speech) && next_beat.is_some();
let target_beat = match (force_advance, &next_beat) {
(true, Some(nb)) => nb.clone(),
_ => beat.clone(),
};
let target_id = target_beat.id.clone();
if force_advance {
info!(session_id = %session_id, beat_id = %current_id, next_beat_id = %target_id, streak = free_state.same_beat_streak, "free force-advance: same beat stayed twice, narrating next beat");
}
let extra = if force_advance {
format!("孩子已经听够了上一节，现在必须讲第 {} 节，别再讲上一节", target_id)
} else {
String::new()
};
let system = system_prompt_for_free(
&state.world,
&age_band,
&target_beat,
&free_state.covered_sorted(),
&child_text,
&extra,
);
let user = if free_speech {
format!("孩子（{}岁档）说：{}", age_band, child_text)
} else if force_advance {
format!("孩子（{}岁档）想继续听故事，请讲下一节。", age_band)
} else {
format!("孩子（{}岁档）想继续听故事。", age_band)
};
let generated = generate_free_reply(&state, &system, &chat_history, &user).await;
let raw = match generated {
Some(t) => t,
None => {
// Qwen error / timeout / empty content -> world-file fallback
// narration of the TARGET beat (forward, never a rewind).
fallback = true;
warn!(session_id = %session_id, beat_id = %current_id, "free Qwen call failed; using world-file fallback narration");
target_beat.narration_text.clone()
}
};
// Rule fixes (same as guided): hard-trim to 3 sentences, alcohol rule.
let (mut fixed, trim_fired, alcohol_fired) =
rules::apply_rules(&raw, &canonical_alcohol);
if trim_fired || alcohol_fired {
info!(session_id = %session_id, beat_id = %current_id, trim = trim_fired, alcohol_rule = alcohol_fired, "free rule fixes applied");
}
// Banned-term interception: replace the whole turn with the safe
// world-file narration of the target beat and log it.
if let Some(term) = rules::find_banned_term(&fixed, &state.world.banned_terms) {
warn!(session_id = %session_id, beat_id = %current_id, term = term, "free BANNED TERM intercepted; replacing turn with safe fallback narration");
intercepted = true;
let (safe, _, _) =
rules::apply_rules(&target_beat.narration_text, &canonical_alcohol);
fixed = safe;
}
if fixed.trim().is_empty() {
// Last resort: never return an empty text.
fallback = true;
let (safe, _, _) =
rules::apply_rules(&target_beat.narration_text, &canonical_alcohol);
fixed = safe;
}
// Progress guardrail (continue turns only; free speech never moves).
if !free_speech {
outcome = free_talk::assess(&free_state, &fixed);
if outcome == Progress::Skip || outcome == Progress::Spoiler {
let regen_extra = if outcome == Progress::Skip {
"刚才的回答一下子跳到后面好几节去了，请重新讲，只讲当前这一节，一次只讲一节，别跳到后面"
} else {
"刚才的回答提前剧透了后面的情节，请重新讲，只讲当前这一节，不要提老虎被打趴下、不要提故事结尾"
};
let system2 = system_prompt_for_free(
&state.world,
&age_band,
&target_beat,
&free_state.covered_sorted(),
&child_text,
regen_extra,
);
if let Some(rt) = generate_free_reply(&state, &system2, &chat_history, &user).await
{
if !rt.trim().is_empty() {
let (mut fixed2, _, _) = rules::apply_rules(&rt, &canonical_alcohol);
if let Some(term) =
rules::find_banned_term(&fixed2, &state.world.banned_terms)
{
warn!(session_id = %session_id, beat_id = %current_id, term = term, "free regen BANNED TERM intercepted");
intercepted = true;
let (safe, _, _) =
rules::apply_rules(&target_beat.narration_text, &canonical_alcohol);
fixed2 = safe;
}
if !fixed2.trim().is_empty() {
let outcome2 = free_talk::assess(&free_state, &fixed2);
if outcome2 != Progress::Skip && outcome2 != Progress::Spoiler {
fixed = fixed2;
outcome = outcome2;
}
}
}
}
// Forward fallback: a reply that still skips/spoils after the regen —
// or a forced turn whose reply did not move forward — is replaced
// with the NEXT beat's world narration, never with the current beat's.
// Replaying the current beat's opening (B01) sounded like the story
// restarting from section 1. Narrating B08's text is the scripted
// closing, so that turn also ends the story.
let need_forward_fallback = outcome == Progress::Skip
|| outcome == Progress::Spoiler
|| (force_advance && outcome != Progress::Advance(target_id.clone()));
if need_forward_fallback {
if let Some(fb) = next_beat.clone() {
warn!(session_id = %session_id, beat_id = %current_id, outcome = ?outcome, "free forward fallback to next-beat world narration");
fallback = true;
let (safe, _, _) =
rules::apply_rules(&fb.narration_text, &canonical_alcohol);
fixed = safe;
outcome = Progress::Advance(fb.id.clone());
if fb.id == "B08" {
is_end = true;
}
} else if outcome == Progress::Skip || outcome == Progress::Spoiler {
// No next beat (only reachable outside B08 if the world file ends
// early): keep the old safe behaviour.
warn!(session_id = %session_id, beat_id = %current_id, outcome = ?outcome, "free progress guardrail fallback to world narration");
fallback = true;
let (safe, _, _) =
rules::apply_rules(&beat.narration_text, &canonical_alcohol);
fixed = safe;
outcome = Progress::Stay;
}
}
}
}
// Progress tracker update — runs for EVERY non-B08 turn, including free
// speech. (It must NOT live inside the `if !free_speech` guardrail
// above: a free-speech answer that stays on the beat counts toward the
// streak, so "继续讲" forces forward after two stays of any kind. The
// guardrail only decides the outcome; the tracker records it.)
if is_start_turn {
// The first B01 narration is not a "re-narration": mark it covered
// without touching the streak.
free_state.mark_covered(&current_id);
} else {
free_talk::apply_outcome(&mut free_state, &outcome);
}
// If this turn ended up narrating B08's world text through a fallback
// (model failure / banned term / empty reply on a forced turn), that
// text IS the scripted closing: end the story here instead of
// repeating the identical closing on the next turn.
if !is_end && free_state.current == "B08" && (fallback || intercepted) {
is_end = true;
}
text = fixed;
}

// The narrated beat is the tracker's current beat after the turn
// (== the beat whose content was told); null next only at the B08 end.
let narrated_id = free_state.current.clone();
let next_beat_id = if is_end {
None
} else {
Some(narrated_id.clone())
};
let choices = vec![ChoiceOut {
id: "continue".to_string(),
label: "继续讲".to_string(),
}];
let covered_beats = free_state.covered_sorted();
let wall_ms = started.elapsed().as_millis() as i64;

// Commit the turn: persist to SQLite FIRST (turn row + optimistic
// session update + free_state in one transaction), then update
// in-memory state. If the DB commit fails, the session is NOT advanced.
let mut sessions = state.sessions.write().await;
if let Some(session) = sessions.get_mut(&session_id) {
let choices_json = if free_speech {
serde_json::json!({ "child_text": child_text, "choice_text": child_text }).to_string()
} else {
match (&req.choice_id, &req.choice_text) {
(None, None) => "{}".to_string(),
(cid, ctext) => serde_json::json!({
"choice_id": cid,
"choice_text": ctext,
})
.to_string(),
}
};
match db::commit_turn(
&state.db,
&session_id,
session.row_version,
&narrated_id,
&text,
&choices_json,
fallback,
wall_ms,
next_beat_id.as_deref(),
is_end,
Some(&free_state.to_json()),
)
.await
{
Ok(true) => {
session.row_version += 1;
}
Ok(false) => {
warn!(session_id = %session_id, beat_id = %narrated_id, "free optimistic row_version conflict; turn not committed");
return err(
StatusCode::CONFLICT,
"session was modified concurrently; retry the turn",
);
}
Err(e) => {
warn!(session_id = %session_id, beat_id = %narrated_id, "free failed to persist turn: {}", e);
return err(StatusCode::INTERNAL_SERVER_ERROR, "failed to persist turn");
}
}
let history_user = if free_speech {
format!("孩子说：{}", child_text)
} else {
"孩子想继续听故事。".to_string()
};
session.chat_history.push(("user".to_string(), history_user));
session.chat_history.push(("assistant".to_string(), text.clone()));
if session.chat_history.len() > 6 {
let excess = session.chat_history.len() - 6;
session.chat_history.drain(..excess);
}
session.free_state = free_state.clone();
match &next_beat_id {
Some(nb) => session.current_beat_id = nb.clone(),
None => {
session.finished = true;
}
}
}
drop(sessions);

let (audio_url, tts_audio, tts_ms) =
synthesize_turn_audio(&state, &session_id, &version, &narrated_id, &text, &voice).await;

info!(
session_id = %session_id, beat_id = %narrated_id,
next_beat_id =?next_beat_id, wall_ms = wall_ms,
tts_ms = tts_ms, tts_audio = tts_audio,
free_speech = free_speech, outcome = ?outcome,
fallback = fallback, intercepted = intercepted, scripted = scripted,
sentences = rules::sentence_count(&text),
"free turn done"
);
Json(TurnResp {
session_id: session_id.clone(),
beat_id: narrated_id.clone(),
next_beat_id,
text,
audio_url,
tts_audio,
choices,
is_end,
fallback,
intercepted,
scripted,
free_speech,
mode: "free".to_string(),
covered_beats,
})
.into_response()
}

/// One model call for a free turn. No sentence-count retry (removed
/// 2026-12-12, same reason as guided mode); the caller hard-trims.
/// Returns None when the model call fails entirely (caller falls back).
async fn generate_free_reply(
state: &SharedState,
system: &str,
chat_history: &[(String, String)],
user: &str,
) -> Option<String> {
let mut generated: Option<String> = None;
match state.qwen.chat(system, chat_history, user).await {
Ok(t) => {
generated = Some(t);
}
Err(e) => {
warn!("free Qwen call failed: {}", e);
}
}
generated
}

async fn serve_audio(
State(state): State<SharedState>,
Path(beat): Path<String>,
) -> Response {
// Only B01..B08 are valid; anything else is 404.
let beat_id = beat.trim_end_matches(".wav");
let valid = state.world.beat(beat_id).is_some()
&& beat_id.len() == 3
&& beat_id.starts_with('B');
if!valid {
return err(StatusCode::NOT_FOUND, "unknown beat");
}
let path = std::path::Path::new(&state.audio_dir).join(format!("{}.wav", beat_id));
match tokio::fs::read(&path).await {
Ok(bytes) => (
StatusCode::OK,
[("content-type", "audio/wav")],
bytes,
)
.into_response(),
Err(_) => err(StatusCode::NOT_FOUND, "audio not found for this beat"),
}
}

// ---------- slice D1: per-turn TTS audio ----------

/// GET /api/audio/tts/{hash}.wav — serve a cached per-turn synthesis.
/// The name must be exactly a 64-hex cache key (+ ".wav"); anything
/// else is 404, so no path can escape the cache dir.
async fn serve_tts_audio(
State(state): State<SharedState>,
Path(name): Path<String>,
) -> Response {
let hash = name.trim_end_matches(".wav");
let valid = hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit());
if !valid {
return err(StatusCode::NOT_FOUND, "unknown tts audio");
}
let path = tts::cache_path(&state.tts_cache_dir, hash);
match tokio::fs::read(&path).await {
Ok(bytes) => (
StatusCode::OK,
[("content-type", "audio/wav")],
bytes,
)
.into_response(),
Err(_) => err(StatusCode::NOT_FOUND, "tts audio not found"),
}
}

// ---------- slice C: server-side STT ----------

/// Max decoded audio per STT request (2 MB, same as the sidecar). A short
/// child utterance at 16 kHz mono is a few hundred KB; anything bigger is
/// rejected before it reaches the model.
const MAX_STT_AUDIO_BYTES: usize = 2_000_000;

fn stt_format_valid(format: &str) -> bool {
matches!(format, "wav" | "webm" | "mp3" | "ogg" | "m4a")
}

#[derive(Debug, Deserialize)]
struct SttReq {
#[serde(default)]
session_id: Option<String>,
#[serde(default)]
beat_id: Option<String>,
audio_base64: String,
#[serde(default = "default_stt_format")]
format: String,
}

fn default_stt_format() -> String {
"wav".to_string()
}

/// POST /api/stt — forward one short recording to the faster-whisper
/// sidecar and return transcript + matched choice + confidence.
///
/// Voice is auxiliary: the response only ever *highlights* a choice
/// (`matched_choice_id`); the client must still wait for the child to tap
/// a button. `fallback: true` means "show the buttons, do not guess".
/// The sidecar being down is a 503 with a clear error — never a crash,
/// never a story-flow failure. Audio is held only for this request: it is
/// forwarded to the sidecar (which deletes its temp file after
/// transcribing) and never written to disk or the DB here.
async fn post_stt(State(state): State<SharedState>, Json(req): Json<SttReq>) -> Response {
// Resolve beat + age band: from the session when one is given (the
// session's current beat is the question being asked), else explicit.
let mut age_band = "3-4".to_string();
let mut beat_id = req.beat_id.clone();
let mut is_free = false;
if let Some(sid) = &req.session_id {
match get_or_load_session(&state, sid).await {
Ok(Some(s)) => {
age_band = s.age_band.clone();
is_free = s.mode == "free";
if beat_id.is_none() {
beat_id = Some(s.current_beat_id.clone());
}
}
Ok(None) => return err(StatusCode::NOT_FOUND, "session not found"),
Err(e) => {
warn!("stt session lookup db error: {}", e);
return err(StatusCode::INTERNAL_SERVER_ERROR, "session lookup failed");
}
}
}
let Some(beat_id) = beat_id else {
return err(StatusCode::BAD_REQUEST, "beat_id or session_id is required");
};
if state.world.beat(&beat_id).is_none() {
return err(StatusCode::BAD_REQUEST, "unknown beat");
}
if !stt_format_valid(&req.format) {
return err(StatusCode::BAD_REQUEST, "unsupported audio format");
}
let audio = match B64.decode(req.audio_base64.trim()) {
Ok(b) => b,
Err(_) => return err(StatusCode::BAD_REQUEST, "audio_base64 is not valid base64"),
};
if audio.is_empty() || audio.len() > MAX_STT_AUDIO_BYTES {
return err(StatusCode::PAYLOAD_TOO_LARGE, "audio empty or over 2 MB decoded");
}
let sidecar_audio = B64.encode(&audio);
let resp = state
.stt_client
.post(format!("{}/transcribe", state.stt_url))
.json(&serde_json::json!({
"audio_base64": sidecar_audio,
"format": req.format,
"beat_id": beat_id,
"age_band": age_band,
}))
.send()
.await;
let resp = match resp {
Ok(r) => r,
Err(e) => {
warn!("stt sidecar unreachable ({}); returning 503, story flow unaffected", e);
return err(
StatusCode::SERVICE_UNAVAILABLE,
"stt_unavailable: voice service is down; please use the buttons",
);
}
};
if !resp.status().is_success() {
let detail = resp.text().await.unwrap_or_default();
warn!("stt sidecar error: {}; returning 503", detail);
return err(
StatusCode::SERVICE_UNAVAILABLE,
"stt_unavailable: voice service failed; please use the buttons",
);
}
match resp.json::<serde_json::Value>().await {
Ok(mut v) => {
v["stt_available"] = serde_json::json!(true);
// Free mode: no choice matching — the client treats every transcript
// as free speech. Guided sessions keep the match. Unknown/absent
// session_id also keeps the current behavior.
if is_free {
v["matched_choice_id"] = serde_json::Value::Null;
v["fallback"] = serde_json::json!(false);
}
(Json(v)).into_response()
}
Err(e) => {
warn!("stt sidecar bad response: {}", e);
err(
StatusCode::SERVICE_UNAVAILABLE,
"stt_unavailable: voice service failed; please use the buttons",
)
}
}
}

async fn root_fallback(State(state): State<SharedState>) -> Response {
// If the web client is built, this route is never reached for "/" —
// ServeDir handles it. This is the fallback message when it is absent.
let _ = state;
Json(serde_json::json!({
"status": "ok",
"message": "web client is not built yet",
"api": {
"health": "GET /api/health",
"create_session": "POST /api/sessions (Bearer token)",
"get_session": "GET /api/sessions/{id} (Bearer token)",
"turn": "POST /api/sessions/{id}/turns (Bearer token)",
"audio": "GET /api/audio/{beat}.wav (Bearer token)",
"stt": "POST /api/stt (Bearer token, audio_base64 + beat_id/session_id)"
}
}))
.into_response()
}

fn load_world(path: &str) -> World {
let data = std::fs::read_to_string(path).unwrap_or_else(|e| {
eprintln!("FATAL: cannot read world file {}: {}", path, e);
std::process::exit(1);
});
serde_json::from_str(&data).unwrap_or_else(|e| {
eprintln!("FATAL: cannot parse world file {}: {}", path, e);
std::process::exit(1);
})
}

#[tokio::main]
async fn main() {
let cli_args = cli::Cli::parse();
if let Some(cmd) = cli_args.command {
// CLI mode: token / parent-password management, no server.
match cli::run_cli(cmd).await {
Ok(()) => std::process::exit(0),
Err(e) => {
eprintln!("error: {}", e);
std::process::exit(1);
}
}
}
run_server().await;
}

async fn run_server() {
tracing_subscriber::fmt()
.with_env_filter(
std::env::var("RUST_LOG").unwrap_or_else(|_| "wusong_story_server=info".to_string()),
)
.init();

let world_path =
std::env::var("WORLD_PATH").unwrap_or_else(|_| "../content/world.json".to_string());
let audio_dir =
std::env::var("AUDIO_DIR").unwrap_or_else(|_| "../content/audio/".to_string());
let web_dir =
std::env::var("WEB_DIR").unwrap_or_else(|_| "../clients/web/".to_string());
let port: u16 = std::env::var("PORT")
.ok()
.and_then(|p| p.parse().ok())
.unwrap_or(8080);
// Slice D1: Piper TTS sidecar URL + per-turn audio cache dir.
let tts_url = std::env::var("TTS_SIDECAR_URL")
.unwrap_or_else(|_| "http://127.0.0.1:8766".to_string());
let tts_cache_dir = std::env::var("TTS_CACHE_DIR")
.unwrap_or_else(|_| "data/tts-cache".to_string());
// Voice selection: optional ViiTorVoice clone voices from a JSON file;
// without it the picker offers Piper xiao_ya only.
let viitor_url = std::env::var("VIITORVOICE_URL")
.unwrap_or_else(|_| "http://100.72.217.1:17861".to_string());
let clone_voices = match std::env::var("TTS_VOICES_FILE") {
Ok(path) if !path.is_empty() => match tts::load_voices_file(&path) {
Ok(v) => v,
Err(e) => {
eprintln!("FATAL: {}", e);
std::process::exit(1);
}
},
_ => Vec::new(),
};
let emotion_tag = match std::env::var("VIITORVOICE_EMOTION_TAG") {
Ok(t) if t.is_empty() => None,
Ok(t) => Some(t),
Err(_) => None, // default off since 2026-12-13 audit: emotion tag shifted clone pitch away from the reference voice
};
let emotion_scale: f64 = std::env::var("VIITORVOICE_EMOTION_SCALE")
.ok()
.and_then(|s| s.parse().ok())
.unwrap_or(6.0);

let world = load_world(&world_path);
let qwen_config = QwenConfig::from_env();
if!qwen_config.has_key() {
warn!("QWEN_API_KEY is not set — turns will use world-file fallback narration until it is set");
}

// Slice 3: open SQLite + apply forward-only migrations, then record
// this world-file version (path + SHA-256 of file bytes).
let pool = db::open_and_migrate().await.unwrap_or_else(|e| {
eprintln!("FATAL: cannot open database: {}", e);
std::process::exit(1);
});
let world_bytes = std::fs::read(&world_path).unwrap_or_default();
let world_hash = auth::sha256_hex_bytes(&world_bytes);
if let Err(e) = db::record_story_version(&pool, &world.version, &world_path, &world_hash).await
{
eprintln!("FATAL: cannot record story version: {}", e);
std::process::exit(1);
}
info!(
world = %world_path,
story = %world.story_id,
version = %world.version,
beats = world.beats.len(),
audio_dir = %audio_dir,
web_dir = %web_dir,
db = %db::db_path(),
world_sha256 = %world_hash,
qwen_base = %qwen_config.base_url,
qwen_model = %qwen_config.model,
qwen_proxy = %qwen_config.proxy_log,
qwen_diag_log = %qwen_config.diag_log.as_deref().unwrap_or("(file logging disabled)"),
tts_url = %tts_url,
tts_cache_dir = %tts_cache_dir,
"starting server"
);
let qwen = match QwenClient::new(qwen_config) {
Ok(c) => c,
Err(e) => {
eprintln!("FATAL: cannot build Qwen HTTP client: {}", e);
std::process::exit(1);
}
};
// Slice C: STT sidecar client. Localhost only, no proxy (an egress proxy
// must never see raw child audio), 60 s timeout — small-model CPU
// transcription of a short clip takes a few seconds.
let stt_url = std::env::var("STT_SIDECAR_URL")
.unwrap_or_else(|_| "http://127.0.0.1:8765".to_string());
let stt_client = reqwest::Client::builder()
.no_proxy()
.timeout(std::time::Duration::from_secs(60))
.build()
.unwrap_or_else(|e| {
eprintln!("FATAL: cannot build STT HTTP client: {}", e);
std::process::exit(1);
});
// Slice D1: Piper TTS sidecar client + per-turn audio cache dir.
if let Err(e) = tokio::fs::create_dir_all(&tts_cache_dir).await {
eprintln!("FATAL: cannot create TTS cache dir {}: {}", tts_cache_dir, e);
std::process::exit(1);
}
let tts = match TtsClient::new(tts_url.clone(), viitor_url, clone_voices, emotion_tag, emotion_scale) {
Ok(c) => c,
Err(e) => {
eprintln!("FATAL: cannot build TTS HTTP client: {}", e);
std::process::exit(1);
}
};
let state = Arc::new(AppState {
world,
audio_dir,
qwen,
db: pool,
sessions: RwLock::new(HashMap::new()),
stt_url,
stt_client,
tts,
tts_cache_dir,
});

let web_index = std::path::Path::new(&web_dir).join("index.html");
let web_present = web_index.exists();

// Protected routes: every session/turn/audio endpoint requires a
// device token. /api/health and static files stay public.
let protected = Router::new()
.route("/api/voices", get(list_voices))
.route("/api/voices/{id}/preview", get(voice_preview))
.route("/api/sessions", post(create_session))
.route("/api/sessions/{id}", get(get_session))
.route("/api/sessions/{id}/turns", post(post_turn))
.route("/api/audio/{beat}", get(serve_audio))
.route("/api/audio/tts/{name}", get(serve_tts_audio))
.route("/api/stt", post(post_stt))
.layer(middleware::from_fn_with_state(
state.clone(),
require_token,
));

let mut router = Router::new()
.route("/api/health", get(health))
.merge(protected);
if!web_present {
// No web client built: "/" answers with a JSON message (stateful
// handler, so it must be registered before with_state supplies state).
router = router.route("/", get(root_fallback));
info!(web_dir = %web_dir, "web client not built yet; / returns a JSON message");
}
let mut app: Router<()> = router.layer(CorsLayer::permissive()).with_state(state);
if web_present {
// Serve the built web client (index.html at /, assets below it).
// API routes above take precedence; this only catches other paths.
// no-cache: browsers must revalidate index/app.js/styles so a
// deployed client update is never masked by heuristic caching.
app = app.fallback_service(ServeDir::new(&web_dir)).layer(
tower_http::set_header::SetResponseHeaderLayer::if_not_present(
axum::http::header::CACHE_CONTROL,
axum::http::HeaderValue::from_static("no-cache"),
),
);
info!(web_dir = %web_dir, "serving web client static files");
}

let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
.await
.unwrap_or_else(|e| {
eprintln!("FATAL: cannot bind 0.0.0.0:{}: {}", port, e);
std::process::exit(1);
});
info!("listening on 0.0.0.0:{}", port);
axum::serve(listener, app)
.with_graceful_shutdown(shutdown_signal())
.await
.unwrap_or_else(|e| {
eprintln!("server error: {}", e);
std::process::exit(1);
});
}

async fn shutdown_signal() {
tokio::signal::ctrl_c()
.await
.expect("failed to install Ctrl+C handler");
info!("shutdown signal received");
}

#[cfg(test)]
mod stt_tests {
use super::*;

#[test]
fn stt_format_gate() {
assert!(stt_format_valid("wav"));
assert!(stt_format_valid("webm"));
assert!(stt_format_valid("mp3"));
assert!(!stt_format_valid("exe"));
assert!(!stt_format_valid(""));
}

#[test]
fn stt_audio_size_gate() {
assert_eq!(MAX_STT_AUDIO_BYTES, 2_000_000);
assert_eq!(B64.decode("aGVsbG8=").unwrap().len(), 5);
assert!(B64.decode("!!!not-base64!!!").is_err());
}
}
