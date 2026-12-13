//! Free-conversation progress tracker ("自由聊故事").
//!
//! In free mode the model narrates inside a story framework instead of a
//! fixed script, so the server needs a rule-based guardrail that keeps it
//! on the eight-beat line. This module never calls the model — it only
//! reads the model's reply and decides whether the story moved forward,
//! stayed on the same beat, skipped ahead, or spoiled the ending.
//!
//! Detection is keyword-based, with the lists derived from the world.json
//! v0.2 narration text. Two subtleties matter:
//! - Overlapping substrings: "别上山" (B03) contains "上山", so "上山"
//!   is NOT a B04 keyword — B04 is detected by 景阳冈/大青石/头晕晕/
//!   风呼呼/歇一会儿 instead. Same for "喊大人" (safety line, echoed in
//!   any beat) — it is NOT a B05 keyword.
//! - The spoiler check only fires while B05 is not covered yet: once the
//!   tiger has appeared, talking about it being knocked down is the
//!   story itself, not a spoiler.

use serde::{Deserialize, Serialize};

pub const BEAT_IDS: [&str; 8] = ["B01", "B02", "B03", "B04", "B05", "B06", "B07", "B08"];

pub fn beat_index(id: &str) -> Option<usize> {
    BEAT_IDS.iter().position(|b| *b == id)
}

/// Per-beat keyword lists, derived from the world.json v0.2 narration text.
/// A reply "covers" a beat when it contains any of that beat's keywords.
pub const BEAT_KEYWORDS: [&[&str]; 8] = [
    &["出发", "阳谷县", "武大郎", "小包袱", "看哥哥"] as &[&str], // B01
    &["酒店", "三碗不过冈", "十八碗", "喝酒"] as &[&str], // B02
    &["店家", "天快黑", "别上山", "天还亮"] as &[&str], // B03
    &["景阳冈", "大青石", "头晕晕", "风呼呼", "歇一会儿"] as &[&str], // B04
    &["老虎来了", "草丛", "嗷呜", "大石头后面"] as &[&str], // B05
    &["打趴", "哨棒打", "打中老虎", "逃进山", "夹着尾巴", "老虎趴下"] as &[&str], // B06
    &["天亮", "下山", "猎户", "乡亲", "没事吧", "老虎跑"] as &[&str], // B07
    &["再讲一遍", "勇敢又机灵"] as &[&str], // B08
];

/// Spoiler keywords: the B06 outcome and the B08 ending. Mentioning them
/// before B05 is covered spoils the story (SOURCE_BIBLE §8).
pub const SPOILER_KEYWORDS: &[&str] = &[
    "打趴", "哨棒打", "打中老虎", "逃进山", "夹着尾巴", "老虎趴下", "再讲一遍", "勇敢又机灵",
];

/// Free-mode progress, persisted as JSON in sessions.free_state.
/// `covered` is kept sorted in beat order.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FreeState {
    #[serde(default)]
    pub covered: Vec<String>,
    #[serde(default)]
    pub current: String,
    #[serde(default)]
    pub same_beat_streak: u32,
}

impl FreeState {
    pub fn new() -> Self {
        FreeState {
            covered: Vec::new(),
            current: "B01".to_string(),
            same_beat_streak: 0,
        }
    }

    /// Parse from the DB column; anything unparseable becomes a fresh state.
    /// A state with no valid current beat self-heals to B01.
    pub fn from_json(s: &str) -> Self {
        let mut st: FreeState = serde_json::from_str(s).unwrap_or_default();
        if beat_index(&st.current).is_none() {
            st.current = "B01".to_string();
        }
        st.covered.retain(|b| beat_index(b).is_some());
        st.sort_covered();
        st
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// Beats covered so far, in story order (for API responses).
    pub fn covered_sorted(&self) -> Vec<String> {
        let mut v = self.covered.clone();
        v.sort_by_key(|b| beat_index(b).unwrap_or(99));
        v.dedup();
        v
    }

    fn sort_covered(&mut self) {
        self.covered.sort_by_key(|b| beat_index(b).unwrap_or(99));
        self.covered.dedup();
    }

    /// Mark one beat covered without touching the streak (used by the
    /// start turn: the first B01 narration is not a "re-narration").
    pub fn mark_covered(&mut self, beat: &str) {
        if beat_index(beat).is_some() && !self.covered.contains(&beat.to_string()) {
            self.covered.push(beat.to_string());
            self.sort_covered();
        }
    }
}

/// Beats from B01 through `beat_id` inclusive, in story order.
/// Used for guided sessions, which have no tracker state.
pub fn covered_upto(beat_id: &str) -> Vec<String> {
    let end = beat_index(beat_id).unwrap_or(0);
    BEAT_IDS[..=end].iter().map(|s| s.to_string()).collect()
}

/// What a free-mode reply did to the story line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// Reply covers the current beat or earlier (or nothing new): stay.
    Stay,
    /// Reply covers the next beat: move current forward one beat.
    Advance(String),
    /// Reply jumps more than one beat ahead: regenerate once, else fallback.
    Skip,
    /// Reply reveals the B06 outcome / B08 ending before B05 is covered.
    Spoiler,
}

/// Highest beat (0-based) whose keywords appear in the text, if any.
pub fn highest_matched_beat(text: &str) -> Option<usize> {
    let mut found: Option<usize> = None;
    for (i, kws) in BEAT_KEYWORDS.iter().enumerate() {
        if kws.iter().any(|k| text.contains(k)) {
            found = Some(i);
        }
    }
    found
}

/// True when the reply spoils the tiger outcome / ending too early.
pub fn is_spoiler(text: &str, covered: &[String]) -> bool {
    if covered.iter().any(|b| b == "B05") {
        return false;
    }
    SPOILER_KEYWORDS.iter().any(|k| text.contains(k))
}

/// Assess one model reply against the current progress state.
pub fn assess(state: &FreeState, reply: &str) -> Progress {
    if is_spoiler(reply, &state.covered) {
        return Progress::Spoiler;
    }
    let cur = beat_index(&state.current).unwrap_or(0);
    match highest_matched_beat(reply) {
        None => Progress::Stay,
        Some(m) if m <= cur => Progress::Stay,
        Some(m) if m == cur + 1 => Progress::Advance(BEAT_IDS[m].to_string()),
        Some(_) => Progress::Skip,
    }
}

/// Apply the outcome of a CONTINUE turn (free-speech turns never move the
/// story, so they never call this). Stay increments the re-narration
/// streak; advancing resets it.
pub fn apply_outcome(state: &mut FreeState, outcome: &Progress) {
    match outcome {
        Progress::Advance(next) => {
            state.mark_covered(&state.current.clone());
            state.mark_covered(next);
            state.current = next.clone();
            state.same_beat_streak = 0;
        }
        Progress::Stay => {
            state.mark_covered(&state.current.clone());
            state.same_beat_streak += 1;
        }
        Progress::Skip | Progress::Spoiler => {
            // No progress is recorded; the reply is regenerated or
            // replaced with the next-beat world narration instead.
        }
    }
}

/// Whether a continue turn must force-advance to the next beat: the
/// story has already stayed on this beat twice. The streak counts every
/// Stay, free-speech answers included, so two questions about B01 plus
/// a "继续讲" click also force the next continue turn forward. Free
/// speech itself never forces: a child can keep asking about the
/// current beat for as long as they like.
pub fn should_force_advance(state: &FreeState, free_speech: bool) -> bool {
    !free_speech && state.same_beat_streak >= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_at(current: &str, covered: &[&str]) -> FreeState {
        FreeState {
            covered: covered.iter().map(|s| s.to_string()).collect(),
            current: current.to_string(),
            same_beat_streak: 0,
        }
    }

    #[test]
    fn stay_when_reply_covers_current_beat() {
        let st = state_at("B01", &[]);
        assert_eq!(
            assess(&st, "武松背起小包袱，拿起哨棒，高高兴兴出发啦。你想带什么上路？"),
            Progress::Stay
        );
    }

    #[test]
    fn advance_when_reply_covers_next_beat() {
        let st = state_at("B01", &["B01"]);
        assert_eq!(
            assess(&st, "走到山下小酒店，门口贴着三碗不过冈。武松喝了十八碗酒。你想数一数吗？"),
            Progress::Advance("B02".to_string())
        );
    }

    #[test]
    fn skip_when_reply_jumps_more_than_one_beat() {
        let st = state_at("B01", &["B01"]);
        assert_eq!(
            assess(&st, "武松慢慢走上景阳冈，天越来越暗，风呼呼地吹。你怕不怕？"),
            Progress::Skip
        );
    }

    #[test]
    fn spoiler_before_b05_covered() {
        let st = state_at("B02", &["B01", "B02"]);
        assert_eq!(
            assess(&st, "别怕，武松用哨棒把老虎打趴下，老虎逃进深山啦。"),
            Progress::Spoiler
        );
    }

    #[test]
    fn same_words_not_spoiler_after_b05_covered() {
        let st = state_at("B06", &["B01", "B02", "B03", "B04", "B05"]);
        assert_eq!(
            assess(&st, "武松机灵一躲，举起哨棒打中老虎。老虎趴下了，逃进山林里去啦。"),
            Progress::Stay
        );
    }

    #[test]
    fn safety_line_echo_is_not_a_skip() {
        // The safety line ("遇到危险要大声喊大人") is in every prompt; if
        // the model echoes it early it must NOT look like B05 progress.
        let st = state_at("B01", &[]);
        assert_eq!(
            assess(&st, "武松出发啦。遇到危险要大声喊大人，不一个人进山。你想带什么？"),
            Progress::Stay
        );
    }

    #[test]
    fn b03_reply_with_bie_shangshan_is_not_b04() {
        // "别上山" contains "上山" — B04 must not match on that substring.
        let st = state_at("B03", &["B01", "B02"]);
        assert_eq!(
            assess(&st, "店家着急地说，天快黑了，山上有大老虎，别上山。你听店家的话吗？"),
            Progress::Stay
        );
    }

    #[test]
    fn apply_advance_marks_covered_and_resets_streak() {
        let mut st = state_at("B01", &["B01"]);
        st.same_beat_streak = 2;
        apply_outcome(&mut st, &Progress::Advance("B02".to_string()));
        assert_eq!(st.current, "B02");
        assert_eq!(st.covered_sorted(), vec!["B01", "B02"]);
        assert_eq!(st.same_beat_streak, 0);
    }

    #[test]
    fn apply_stay_increments_streak() {
        let mut st = state_at("B02", &["B01", "B02"]);
        apply_outcome(&mut st, &Progress::Stay);
        assert_eq!(st.current, "B02");
        assert_eq!(st.same_beat_streak, 1);
    }

    #[test]
    fn covered_upto_lists_beats_in_order() {
        assert_eq!(covered_upto("B01"), vec!["B01"]);
        assert_eq!(covered_upto("B04"), vec!["B01", "B02", "B03", "B04"]);
        assert_eq!(covered_upto("B08").len(), 8);
        assert_eq!(covered_upto("B99"), vec!["B01"]);
    }

    #[test]
    fn force_advance_after_two_stays() {
        let mut st = state_at("B01", &["B01"]);
        st.same_beat_streak = 0;
        assert!(!should_force_advance(&st, false));
        st.same_beat_streak = 1;
        assert!(should_force_advance(&st, false));
        st.same_beat_streak = 2;
        assert!(should_force_advance(&st, false));
        st.same_beat_streak = 3;
        assert!(should_force_advance(&st, false));
    }

    #[test]
    fn no_force_advance_for_free_speech() {
        let mut st = state_at("B01", &["B01"]);
        st.same_beat_streak = 5;
        assert!(!should_force_advance(&st, true));
    }

    #[test]
    fn free_state_json_roundtrip_and_heal() {
        let st = FreeState::from_json("{}");
        assert_eq!(st.current, "B01");
        let st = state_at("B03", &["B02", "B01"]);
        assert_eq!(st.covered_sorted(), vec!["B01", "B02"]);
        let back = FreeState::from_json(&st.to_json());
        assert_eq!(back.current, "B03");
        assert_eq!(back.covered_sorted(), vec!["B01", "B02"]);
        let bad = FreeState::from_json("not json at all");
        assert_eq!(bad.current, "B01");
    }
}
