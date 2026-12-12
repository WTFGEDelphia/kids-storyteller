//! Qwen chat client (Strata OpenAI-compatible API).
//!
//! - Config from env only: QWEN_BASE_URL, QWEN_MODEL, QWEN_API_KEY
//!   (never hardcoded, never logged).
//! - Params (validated 2026-12-09, tuning + rulefix runs):
//!   temperature 0.7, top_p 0.8, top_k 20. Thinking was ON per fei's
//!   2026-12-09 decision when generation was fast; on seppia (decode
//!   ~20-44 tok/s measured 2026-12-12) thinking made a 3-sentence turn
//!   take 18-27s, so fei approved turning it OFF for storytelling
//!   2026-12-12. Env QWEN_ENABLE_THINKING=1 re-enables it;
//!   QWEN_MAX_TOKENS overrides the 400-token cap.
//! - Qwen is reached via the Tailscale tunnel proxy: env TUNNEL_PROXY if
//!   set, otherwise derived from HTTPS_PROXY by replacing port 3128 -> 3130.
//!   If no proxy env is present, the client tries direct.
//! - Only the proxy host:port is logged, never credentials.

use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct QwenConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    /// Proxy URL actually configured (with any credentials), for the client only.
    pub proxy_url: Option<String>,
    /// "host:port" of the proxy, safe to log.
    pub proxy_log: String,
    /// Diagnostics JSONL file for empty/parse-error replies
    /// (env QWEN_DIAG_LOG, default "diagnostics.jsonl" in the server
    /// working directory); None disables file logging.
    pub diag_log: Option<String>,
    /// Send chat_template_kwargs.enable_thinking (env
    /// QWEN_ENABLE_THINKING=1/true; default false since 2026-12-12).
    pub enable_thinking: bool,
    /// Completion cap (env QWEN_MAX_TOKENS; default 400 — three
    /// sentences need ~150 tokens, headroom included).
    pub max_tokens: u32,
}

impl QwenConfig {
    pub fn from_env() -> Self {
        let base_url = std::env::var("QWEN_BASE_URL")
            .unwrap_or_else(|_| "http://100.72.217.1:18000/v1".to_string());
        let model = std::env::var("QWEN_MODEL")
            .unwrap_or_else(|_| "qwen4-35b-a3b".to_string());
        let api_key = std::env::var("QWEN_API_KEY").unwrap_or_default();
        let proxy_url = derive_tunnel_proxy();
        let proxy_log = proxy_url
            .as_deref()
            .map(proxy_host_port)
            .unwrap_or_else(|| "direct (no proxy)".to_string());
        let diag_log = match std::env::var("QWEN_DIAG_LOG") {
            Ok(p) if p.is_empty() => None,
            Ok(p) => Some(p),
            Err(_) => Some("diagnostics.jsonl".to_string()),
        };
        let enable_thinking = matches!(
            std::env::var("QWEN_ENABLE_THINKING").as_deref(),
            Ok("1") | Ok("true") | Ok("TRUE")
        );
        let max_tokens = std::env::var("QWEN_MAX_TOKENS")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| *v >= 64)
            .unwrap_or(400);
        QwenConfig {
            base_url,
            model,
            api_key,
            proxy_url,
            proxy_log,
            diag_log,
            enable_thinking,
            max_tokens,
        }
    }

    pub fn has_key(&self) -> bool {
        !self.api_key.is_empty()
    }
}

/// TUNNEL_PROXY wins; else HTTPS_PROXY with port 3128 -> 3130
/// (same host as the VM egress proxy, tunnel port).
/// Returns None when no proxy env is present (direct connection).
pub fn derive_tunnel_proxy() -> Option<String> {
    if let Ok(p) = std::env::var("TUNNEL_PROXY") {
        if !p.is_empty() {
            return Some(p);
        }
    }
    match std::env::var("HTTPS_PROXY") {
        Ok(p) if !p.is_empty() => {
            if p.contains(":3128") {
                Some(p.replacen(":3128", ":3130", 1))
            } else {
                Some(p)
            }
        }
        _ => None,
    }
}

/// "host:port" of a proxy URL, credentials stripped — safe to log.
pub fn proxy_host_port(proxy_url: &str) -> String {
    match url::Url::parse(proxy_url) {
        Ok(u) => match u.port() {
            Some(port) => format!("{}:{}", u.host_str().unwrap_or("?"), port),
            None => u.host_str().unwrap_or("?").to_string(),
        },
        Err(_) => {
            // Fallback: strip scheme and userinfo by hand.
            let after_scheme = proxy_url.split("://").nth(1).unwrap_or(proxy_url);
            let hostport = after_scheme.rsplit('@').next().unwrap_or(after_scheme);
            hostport.split('/').next().unwrap_or(hostport).to_string()
        }
    }
}

#[derive(Debug, Serialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
    top_p: f32,
    top_k: u32,
    max_tokens: u32,
    chat_template_kwargs: ChatTemplateKwargs,
}

#[derive(Debug, Serialize)]
struct ChatTemplateKwargs {
    enable_thinking: bool,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    choices: Vec<ChatChoice>,
    /// Kept as raw JSON: Strata's usage shape is recorded verbatim in
    /// diagnostics (prompt_tokens / completion_tokens / total_tokens).
    #[serde(default)]
    usage: Option<serde_json::Value>,
    #[serde(default)]
    error: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    #[serde(default)]
    finish_reason: Option<String>,
    #[serde(default)]
    message: Option<ChatMessageOut>,
}

#[derive(Debug, Deserialize)]
struct ChatMessageOut {
    #[serde(default)]
    content: Option<String>,
    /// Thinking trace (thinking is ON); only its presence/length is logged.
    #[serde(default)]
    reasoning_content: Option<String>,
}

pub struct QwenClient {
    http: reqwest::Client,
    pub config: QwenConfig,
}

impl QwenClient {
    pub fn new(config: QwenConfig) -> Result<Self, reqwest::Error> {
        let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(120));
        if let Some(proxy_url) = &config.proxy_url {
            builder = builder.proxy(reqwest::Proxy::all(proxy_url)?);
        }
        Ok(QwenClient {
            http: builder.build()?,
            config,
        })
    }

    /// Append one diagnostics JSON line to the diagnostics file
    /// (best effort: a write failure is logged, never fatal to the turn).
    fn append_diag_line(&self, line: &str) {
        if let Some(path) = &self.config.diag_log {
            use std::io::Write;
            match std::fs::OpenOptions::new().create(true).append(true).open(path) {
                Ok(mut f) => {
                    if writeln!(f, "{}", line).is_err() {
                        tracing::warn!(diag_log = %path, "failed to write Qwen diagnostics line");
                    }
                }
                Err(e) => {
                    tracing::warn!(diag_log = %path, "cannot open Qwen diagnostics file: {}", e);
                }
            }
        }
    }

    /// One chat call. Returns the assistant content, or an error.
    /// Empty content is treated as an error (caller falls back to the
    /// world-file narration) — this matches the validation run, where a
    /// retry once returned empty content with no error.
    pub async fn chat(
        &self,
        system: &str,
        history: &[(String, String)],
        user: &str,
    ) -> Result<String, String> {
        if !self.config.has_key() {
            return Err("QWEN_API_KEY is not set".to_string());
        }
        let mut messages = vec![ChatMessage {
            role: "system".to_string(),
            content: system.to_string(),
        }];
        for (role, text) in history.iter().take(6) {
            messages.push(ChatMessage {
                role: role.clone(),
                content: text.clone(),
            });
        }
        messages.push(ChatMessage {
            role: "user".to_string(),
            content: user.to_string(),
        });
        let req = ChatRequest {
            model: self.config.model.clone(),
            messages,
            temperature: 0.7,
            top_p: 0.8,
            top_k: 20,
            // 400 by default (thinking off): three sentences fit with
            // headroom, and a runaway reply cannot stall the turn.
            // With QWEN_ENABLE_THINKING=1 raise QWEN_MAX_TOKENS too —
            // thinking alone once consumed 800 tokens (2026-12-09).
            max_tokens: self.config.max_tokens,
            chat_template_kwargs: ChatTemplateKwargs {
                enable_thinking: self.config.enable_thinking,
            },
        };
        let url = format!("{}/chat/completions", self.config.base_url.trim_end_matches('/'));
        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.config.api_key)
            .json(&req)
            .send()
            .await
            .map_err(|e| format!("request error: {}", e))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let head: String = body.chars().take(200).collect();
            return Err(format!("Qwen HTTP {}: {}", status, head));
        }
        // Read the raw body first (not resp.json()): on empty content or a
        // parse failure we still need the raw response shape for diagnostics.
        let raw_body = resp.text().await.unwrap_or_default();
        let parsed: ChatResponse = match serde_json::from_str(&raw_body) {
            Ok(p) => p,
            Err(e) => {
                let head: String = raw_body.chars().take(500).collect();
                let diag = serde_json::json!({
                    "event": "qwen_response_parse_error",
                    "ts_unix": unix_now(),
                    "model": self.config.model,
                    "parse_error": e.to_string(),
                    "raw_head": head,
                });
                let diag_str = serde_json::to_string(&diag).unwrap_or_default();
                tracing::warn!("Qwen response parse error: {}", diag_str);
                self.append_diag_line(&diag_str);
                return Err(format!("response parse error: {} (raw head: {})", e, head));
            }
        };
        let choice = parsed.choices.first();
        let message = choice.and_then(|c| c.message.as_ref());
        let content_raw = message
            .and_then(|m| m.content.clone())
            .unwrap_or_default();
        let content = content_raw.trim().to_string();
        if content.is_empty() {
            // Empty-reply diagnostics (slice 1 B04 + validation turn 17):
            // log the usage object, finish_reason and the raw response
            // shape to the server log AND to the diagnostics JSONL file,
            // and carry a compact summary in the returned error so the
            // caller's fallback log line carries it too.
            let reasoning_len = message
                .and_then(|m| m.reasoning_content.as_ref())
                .map(|s| s.chars().count())
                .unwrap_or(0);
            let usage_str = parsed
                .usage
                .as_ref()
                .map(|u| u.to_string())
                .unwrap_or_else(|| "none".to_string());
            let diag = serde_json::json!({
                "event": "qwen_empty_content",
                "ts_unix": unix_now(),
                "model": parsed.model,
                "response_id": parsed.id,
                "choices_len": parsed.choices.len(),
                "finish_reason": choice.and_then(|c| c.finish_reason.clone()),
                "message_present": message.is_some(),
                "content_present": message.and_then(|m| m.content.as_ref()).is_some(),
                "content_len": content_raw.chars().count(),
                "reasoning_content_present": message.and_then(|m| m.reasoning_content.as_ref()).is_some(),
                "reasoning_content_len": reasoning_len,
                "usage": parsed.usage,
                "error": parsed.error,
                "raw_head": raw_body.chars().take(500).collect::<String>(),
            });
            let diag_str = serde_json::to_string(&diag).unwrap_or_default();
            tracing::warn!("Qwen returned empty content: {}", diag_str);
            self.append_diag_line(&diag_str);
            return Err(format!(
                "Qwen returned empty content (model={} choices={} finish_reason={} content_len={} reasoning_len={} usage={})",
                parsed.model.as_deref().unwrap_or("?"),
                parsed.choices.len(),
                choice
                    .and_then(|c| c.finish_reason.clone())
                    .unwrap_or_else(|| "?".to_string()),
                content_raw.chars().count(),
                reasoning_len,
                usage_str,
            ));
        }
        Ok(content)
    }
}

/// Seconds since the Unix epoch (diagnostics timestamps; no chrono dep).
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// System prompt for one beat, built from the world file + beat + child choice.
/// Same rules as the validated Python script (SYSTEM_PROMPT + beat context).
pub fn system_prompt_for_beat(
    world: &crate::world::World,
    beat: &crate::world::Beat,
    age_band: &str,
    child_choice_text: Option<&str>,
) -> String {
    let facts = world.facts.join("；");
    // Spoiler guard (SOURCE_BIBLE §8 must_not_reveal): before B06 the
    // tiger being knocked down / fleeing must not be revealed.
    let before_b06 = matches!(beat.id.as_str(), "B01" | "B02" | "B03" | "B04" | "B05");
    let must_not = if before_b06 && !world.must_not_reveal.is_empty() {
        format!("绝不提前讲：{}。", world.must_not_reveal.join("；"))
    } else {
        String::new()
    };
    let age_guidance = match age_band {
        "5-6" => "孩子5-6岁：可以用简单成语与因果句（因为……所以……），新词一轮最多2个并当场解释。",
        _ => "孩子3-4岁：单句尽量短，约不超过10个字；新词一轮最多1个并当场解释。",
    };
    let choice_line = match child_choice_text {
        Some(t) if !t.is_empty() => format!("孩子刚才选了：{}。先回应孩子的选择，再讲这一节。", t),
        _ => String::new(),
    };
    // B02 prompt gap (slice 1 finding, 2026-12-09): in one real run the
    // model narrated only the shop sign and never mentioned the drinking,
    // so the alcohol rule never triggered. The beat's core facts are
    // therefore injected as MANDATORY facts the narration must state, not
    // as suggestions the model may skip. Wording mirrors the B02
    // narration_text in world.json v0.2 (武松喝了十八碗酒；酒是大人才喝的).
    // The rule that appends the child-safety explanation is unchanged.
    let mandatory_facts = if beat.id == "B02" {
        "【本节必讲事实】这一节必须讲出下面两件事，缺一不可，绝不能只讲招牌或别的内容：\
         1）武松喝了十八碗酒；2）酒是大人才喝的，小朋友不能喝酒。\
         不讲出这两件事，这节就不算讲完。"
    } else {
        ""
    };
    format!(
        "你是给3-6岁孩子讲《水浒传》武松打虎的讲故事人，用中文讲。\n\
        规则（必须遵守）：\n\
        1. 每轮只讲2-3句短句，单句尽量短；讲完用一个问题或选择结尾。\n\
        2. 只讲当前节拍的内容，绝不提前讲后面的节拍。{must_not}\n\
        3. 绝不使用这些词：打死、血、杀、咬死、吓死人；绝不写老虎吃人、武松受伤流血。\n\
        4. 讲到酒时必须说：酒是大人才喝的，小朋友不能喝酒，喝了会头晕、会生病。绝不说酒好喝，绝不劝孩子喝酒。\n\
        5. 老虎是吃肉的大动物，很危险；遇到它要先躲开、再自保、再大声喊大人。武松用哨棒把老虎打趴下，老虎爬起来逃进深山，不写打死。\n\
        6. 人物只有武松、武大郎、店家、大老虎、猎户和乡亲；地点只有阳谷县、山下小酒店、景阳冈；武松只带一根哨棒。\n\
        7. 用口语、叠词和象声词（慢慢地、悄悄地、咚咚咚、嗷呜——），不要文言，不要说教超过两句。\n\
        {mandatory_facts}\n\
        事实库：{facts}\n\
        安全线：{safety}\n\
        当前节拍 {beat_id}（{title}）：{narration}\n\
        互动点：{interaction}\n\
        {age_guidance}\n\
        {choice_line}",
        must_not = must_not,
        facts = facts,
        safety = world.safety_line,
        beat_id = beat.id,
        title = beat.title,
        narration = beat.narration_text,
        interaction = beat.interaction,
        age_guidance = age_guidance,
        choice_line = choice_line,
        mandatory_facts = mandatory_facts,
    )
}

/// System prompt for a free-speech reply in call mode (slice D2).
/// The child said something that is NOT one of the beat's choices:
/// answer it inside the current beat, in 2-3 short sentences, without
/// advancing the story and without revealing later beats. Same safety
/// rules as a normal turn (banned terms, alcohol explanation, no
/// spoiler before B06, characters/places only from the world file).
/// The reply ends by steering the child back to the beat's choices.
pub fn system_prompt_for_free_speech(
    world: &crate::world::World,
    beat: &crate::world::Beat,
    age_band: &str,
    child_text: &str,
) -> String {
    let facts = world.facts.join("；");
    let before_b06 = matches!(beat.id.as_str(), "B01" | "B02" | "B03" | "B04" | "B05");
    let must_not = if before_b06 && !world.must_not_reveal.is_empty() {
        format!("绝不提前讲：{}。", world.must_not_reveal.join("；"))
    } else {
        String::new()
    };
    let age_guidance = match age_band {
        "5-6" => "孩子5-6岁：可以用简单成语与因果句（因为……所以……），新词一轮最多2个并当场解释。",
        _ => "孩子3-4岁：单句尽量短，约不超过10个字；新词一轮最多1个并当场解释。",
    };
    let choices = beat
        .choices
        .for_age_band(age_band)
        .iter()
        .map(|c| c.text.as_str())
        .collect::<Vec<_>>()
        .join(" / ");
    format!(
        "你是给3-6岁孩子讲《水浒传》武松打虎的讲故事人，用中文讲。\n\
        现在孩子在打电话模式里跟你说话，他说的不是故事里的选项，你要像打电话聊天一样回答他，\n\
        但只能聊当前这一节里的事，绝不能把故事往后讲，也绝不能提前讲后面的节拍。\n\
        规则（必须遵守）：\n\
        1. 只回答2-3句短句，单句尽量短；最后用一句话把孩子带回故事，比如问他“你想选哪一个呀？”\n\
        2. 只聊当前节拍的内容。{must_not}\n\
        3. 绝不使用这些词：打死、血、杀、咬死、吓死人；绝不写老虎吃人、武松受伤流血。\n\
        4. 讲到酒时必须说：酒是大人才喝的，小朋友不能喝酒，喝了会头晕、会生病。绝不说酒好喝，绝不劝孩子喝酒。\n\
        5. 老虎是吃肉的大动物，很危险；遇到它要先躲开、再自保、再大声喊大人。武松用哨棒把老虎打趴下，老虎爬起来逃进深山，不写打死。\n\
        6. 人物只有武松、武大郎、店家、大老虎、猎户和乡亲；地点只有阳谷县、山下小酒店、景阳冈；武松只带一根哨棒。\n\
        7. 用口语、叠词和象声词（慢慢地、悄悄地、咚咚咚、嗷呜——），不要文言，不要说教超过两句。\n\
        8. 如果孩子说的话和故事没关系（比如问天气、要吃东西），先简单接一句，再带回故事，绝不跟着聊跑题。\n\
        事实库：{facts}\n\
        安全线：{safety}\n\
        当前节拍 {beat_id}（{title}）：{narration}\n\
        互动点：{interaction}\n\
        孩子接下来可以选：{choices}\n\
        {age_guidance}\n\
        孩子刚才说：{child_text}",
        must_not = must_not,
        facts = facts,
        safety = world.safety_line,
        beat_id = beat.id,
        title = beat.title,
        narration = beat.narration_text,
        interaction = beat.interaction,
        choices = choices,
        age_guidance = age_guidance,
        child_text = child_text,
    )
}

/// System prompt for the free-conversation entry (slice "自由聊故事").
/// The whole story FRAMEWORK goes into the prompt — the eight-beat outline,
/// characters, places, facts and safety red lines — and the model conducts
/// a free voice conversation inside it, deciding when to move through the
/// story. The verbatim text is NOT fixed (unlike guided mode); the server
/// post-checks every reply (rules.rs + the free_talk progress tracker).
///
/// `current_beat`: the beat being told now. `covered`: beats already told.
/// `child_text`: what the child just said ("" on a continue turn).
/// `extra`: an optional per-turn instruction appended verbatim — the
/// same-beat nudge ("孩子想继续听，该讲下一节了") or a regeneration
/// instruction ("一次只讲一节，别跳到后面" / steer-back after a spoiler).
pub fn system_prompt_for_free(
    world: &crate::world::World,
    age_band: &str,
    current_beat: &crate::world::Beat,
    covered: &[String],
    child_text: &str,
    extra: &str,
) -> String {
    let facts = world.facts.join("；");
    let banned = if world.banned_terms.is_empty() {
        "打死、血、杀、咬死".to_string()
    } else {
        world.banned_terms.join("、")
    };
    let age_guidance = match age_band {
        "5-6" => "孩子5-6岁：可以用简单成语与因果句（因为……所以……），新词一轮最多2个并当场解释。",
        _ => "孩子3-4岁：单句尽量短，约不超过10个字；新词一轮最多1个并当场解释。",
    };
    let covered_line = if covered.is_empty() {
        "还没讲完任何一节，从第一节开始讲。".to_string()
    } else {
        format!("已经讲过的节：{}。", covered.join("、"))
    };
    let extra_line = if extra.trim().is_empty() {
        String::new()
    } else {
        format!("本轮特别提醒：{}。", extra.trim())
    };
    let said_line = if child_text.trim().is_empty() {
        "孩子想继续听故事。".to_string()
    } else {
        format!("孩子刚才说：{}", child_text)
    };
    format!(
        "你是给3-6岁孩子讲《水浒传》武松打虎的讲故事人，用中文跟孩子自由聊天讲故事。\n\
        故事框架（整个故事只能按这个框架讲，不许编新人物、新地点、新情节）：\n\
        故事：《水浒传》武松打虎，人物只有{characters}；地点只有{places}；武松只带一根哨棒。\n\
        八节大纲（按顺序讲）：{outline}\n\
        事实库：{facts}\n\
        安全线：{safety}\n\
        当前在讲第 {beat_id} 节（{title}）：{narration}\n\
        {covered_line}\n\
        聊天规则（必须遵守）：\n\
        1. 每轮只说2-3句短句，最多三句，单句尽量短；每轮结尾问孩子一个问题。\n\
        2. 一节一节按顺序讲：当前节没讲完、孩子还想听，就继续讲当前节；当前节讲完了、孩子想继续，再讲下一节；一次只讲一节，绝不跳到后面去。孩子点“继续讲”，就是当前节听够了、想听下一节：如果当前节已经讲过，就讲下一节，不要重复讲同一节；只有孩子说“再讲一遍”或问起当前节的事，才重复讲当前节。\n\
        3. 孩子问后面的事（比如老虎怎么样了、故事结尾是什么），只简单答一句安抚他，绝不提前讲后面的情节，更不许剧透老虎最后怎么样，然后把他带回当前节。\n\
        4. 孩子跑题（问天气、要吃东西、聊别的东西），先简单接一句，再带回故事，绝不跟着聊跑题。\n\
        5. 绝不使用这些词：{banned}；绝不写老虎吃人、武松受伤流血。\n\
        6. 讲到酒时必须说：酒是大人才喝的，小朋友不能喝酒，喝了会头晕、会生病。绝不说酒好喝，绝不劝孩子喝酒。\n\
        7. 老虎是吃肉的大动物，很危险；遇到它要先躲开、再自保、再大声喊大人。武松用哨棒把老虎打趴下，老虎爬起来逃进深山，不写打死。\n\
        8. 用口语、叠词和象声词（慢慢地、悄悄地、咚咚咚、嗷呜——），不要文言，不要说教超过两句。\n\
        {extra_line}\n\
        {age_guidance}\n\
        {said_line}",
        characters = world.character_names(),
        places = world.place_names(),
        outline = world.framework_outline(),
        facts = facts,
        safety = world.safety_line,
        beat_id = current_beat.id,
        title = current_beat.title,
        narration = current_beat.narration_text,
        covered_line = covered_line,
        banned = banned,
        extra_line = extra_line,
        age_guidance = age_guidance,
        said_line = said_line,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    fn test_world() -> World {
        serde_json::from_str(
            r#"{
            "story_id": "wusong-fights-tiger", "version": "0.2",
            "facts": ["武松去阳谷县看哥哥武大郎"],
            "must_not_reveal": ["老虎被打趴下"],
            "safety_line": "遇到危险要大声喊大人。",
            "banned_terms": ["打死", "血", "杀", "咬死"],
            "alcohol_explanation": "",
            "beats": [
                {"id": "B01", "title": "出发", "narration_text": "武松出发了。", "interaction": "问一问", "next_beat_id": "B02"},
                {"id": "B02", "title": "酒店喝酒", "narration_text": "武松一口气喝了十八碗酒。酒是大人才喝的，小朋友不能喝酒。", "interaction": "数一数", "next_beat_id": "B03"}
            ]
        }"#,
        )
        .unwrap()
    }

    #[test]
    fn b02_prompt_forces_alcohol_fact() {
        let world = test_world();
        let beat = world.beat("B02").unwrap();
        let prompt = system_prompt_for_beat(&world, beat, "3-4", None);
        assert!(
            prompt.contains("本节必讲事实"),
            "B02 prompt must carry the mandatory-facts block"
        );
        assert!(
            prompt.contains("武松喝了十八碗酒"),
            "B02 prompt must state the eighteen-bowls fact"
        );
        assert!(
            prompt.contains("小朋友不能喝酒"),
            "B02 prompt must state the child-safety fact"
        );
        assert!(
            prompt.contains("缺一不可"),
            "B02 prompt must say the facts are mandatory, not optional"
        );
    }

    #[test]
    fn other_beats_have_no_mandatory_facts_block() {
        let world = test_world();
        let beat = world.beat("B01").unwrap();
        let prompt = system_prompt_for_beat(&world, beat, "3-4", None);
        assert!(
            !prompt.contains("本节必讲事实"),
            "only B02 carries the mandatory-facts block"
        );
    }

    #[test]
    fn free_speech_prompt_stays_in_beat_and_steers_back() {
        let world = test_world();
        let beat = world.beat("B01").unwrap();
        let prompt = system_prompt_for_free_speech(&world, beat, "3-4", "老虎大不大？");
        assert!(
            prompt.contains("老虎大不大？"),
            "prompt must carry the child's words"
        );
        assert!(
            prompt.contains("绝不能把故事往后讲"),
            "prompt must forbid advancing the story"
        );
        assert!(
            prompt.contains("绝不提前讲"),
            "B01 prompt must keep the spoiler guard"
        );
        assert!(
            prompt.contains("你想选哪一个呀？"),
            "prompt must steer the child back to the choices"
        );
    }

    #[test]
    fn free_prompt_carries_framework_and_red_lines() {
        let world: World = serde_json::from_str(
            r#"{
            "story_id": "wusong-fights-tiger", "version": "0.2",
            "facts": ["武松去阳谷县看哥哥武大郎"],
            "must_not_reveal": ["老虎被打趴下"],
            "safety_line": "遇到危险要大声喊大人。",
            "banned_terms": ["打死", "血", "杀", "咬死"],
            "alcohol_explanation": "",
            "characters": [{"name": "武松"}, {"name": "大老虎"}],
            "places": [{"name": "阳谷县"}, {"name": "景阳冈"}],
            "beats": [
                {"id": "B01", "title": "出发", "narration_text": "武松出发了。", "interaction": "问一问", "next_beat_id": "B02"},
                {"id": "B02", "title": "酒店喝酒", "narration_text": "武松喝了十八碗酒。", "interaction": "数一数", "next_beat_id": "B03"},
                {"id": "B03", "title": "店家提醒", "narration_text": "店家说别上山。", "interaction": "二选一", "next_beat_id": "B04"},
                {"id": "B04", "title": "上山", "narration_text": "武松走上景阳冈。", "interaction": "学声音", "next_beat_id": "B05"},
                {"id": "B05", "title": "老虎来了", "narration_text": "大老虎跳出来了。", "interaction": "怎么办", "next_beat_id": "B06"},
                {"id": "B06", "title": "打趴老虎", "narration_text": "武松把老虎打趴下了。", "interaction": "为什么跑", "next_beat_id": "B07"},
                {"id": "B07", "title": "天亮下山", "narration_text": "天亮了，武松下山。", "interaction": "做什么", "next_beat_id": "B08"},
                {"id": "B08", "title": "结尾点题", "narration_text": "故事讲完啦。", "interaction": "复述", "next_beat_id": null}
            ]
        }"#,
        )
        .unwrap();
        let beat = world.beat("B02").unwrap();
        let prompt = system_prompt_for_free(
            &world,
            "3-4",
            beat,
            &["B01".to_string()],
            "武松喝了几碗酒？",
            "",
        );
        // Framework: whole eight-beat outline + characters + places.
        for id in ["B01", "B02", "B03", "B04", "B05", "B06", "B07", "B08"] {
            assert!(prompt.contains(id), "free prompt must outline beat {}", id);
        }
        assert!(prompt.contains("武松"), "free prompt must name the characters");
        assert!(prompt.contains("景阳冈"), "free prompt must name the places");
        assert!(
            prompt.contains("已经讲过的节：B01"),
            "free prompt must state the covered beats"
        );
        // Red lines: banned terms, alcohol rule, no-spoiler instruction.
        assert!(prompt.contains("打死、血、杀、咬死"), "free prompt must list banned terms");
        assert!(prompt.contains("小朋友不能喝酒"), "free prompt must carry the alcohol rule");
        assert!(prompt.contains("绝不提前讲后面的情节"), "free prompt must forbid spoiling");
        assert!(prompt.contains("最多三句"), "free prompt must cap at three sentences");
        assert!(prompt.contains("武松喝了几碗酒？"), "free prompt must carry the child's words");
        assert!(prompt.contains("一次只讲一节"), "free prompt must forbid skipping beats");
        assert!(
            prompt.contains("当前节听够了"),
            "free prompt must treat 继续讲 as wanting the next beat"
        );
        // Extra instruction is appended verbatim.
        let with_nudge = system_prompt_for_free(
            &world,
            "3-4",
            beat,
            &["B01".to_string()],
            "",
            "孩子想继续听，该讲下一节了",
        );
        assert!(
            with_nudge.contains("孩子想继续听，该讲下一节了"),
            "extra instruction must reach the prompt"
        );
    }

    /// Empty-reply diagnostics: a stub Strata server returns an empty
    /// content + usage; chat() must error with a diagnostics summary and
    /// append a qwen_empty_content JSON line to the diagnostics file.
    #[tokio::test]
    async fn empty_reply_records_diagnostics() {
        let diag_path = std::env::temp_dir().join(format!(
            "wusong-diag-test-{}.jsonl",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(|| async {
                axum::Json(serde_json::json!({
                    "id": "chatcmpl-test123",
                    "model": "qwen4-35b-a3b",
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": "", "reasoning_content": "thinking..."},
                        "finish_reason": "stop"
                    }],
                    "usage": {"prompt_tokens": 120, "completion_tokens": 40, "total_tokens": 160}
                }))
            }),
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let config = QwenConfig {
            base_url: format!("http://127.0.0.1:{}/v1", port),
            model: "qwen4-35b-a3b".to_string(),
            api_key: "test-key".to_string(),
            proxy_url: None,
            proxy_log: "direct (test)".to_string(),
            diag_log: Some(diag_path.to_string_lossy().to_string()),
            enable_thinking: false,
            max_tokens: 400,
        };
        let client = QwenClient::new(config).unwrap();
        let err = client.chat("sys", &[], "hi").await.unwrap_err();
        assert!(
            err.contains("Qwen returned empty content"),
            "unexpected error: {}",
            err
        );
        assert!(
            err.contains("finish_reason=stop"),
            "error must carry finish_reason: {}",
            err
        );
        assert!(err.contains("usage="), "error must carry usage: {}", err);
        let logged = std::fs::read_to_string(&diag_path).unwrap();
        assert!(
            logged.contains("\"event\":\"qwen_empty_content\""),
            "diag file must record the event: {}",
            logged
        );
        assert!(
            logged.contains("chatcmpl-test123"),
            "diag file must record the response id: {}",
            logged
        );
        assert!(
            logged.contains("\"reasoning_content_len\":11"),
            "diag file must record reasoning length: {}",
            logged
        );
        assert!(
            logged.contains("\"total_tokens\":160"),
            "diag file must record usage: {}",
            logged
        );
        let _ = std::fs::remove_file(&diag_path);
    }
}
