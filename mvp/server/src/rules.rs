//! Rule engine — port of the validated Python rule fixes
//! (validation/validate_wusong_golden_rulefix.py, run 20261209T015441Z):
//! 1. Sentence length: retry once with explicit "最多三句", then hard-trim
//!    to the first 3 complete sentences.
//! 2. B08 closing: fixed scripted text, no model call (handled in main.rs).
//! 3. Alcohol: any narrator mention of 酒/醉 (place word 酒店 excluded) must
//!    carry the canonical child-safety explanation; else it is appended by
//!    rule (replacing the last sentence when already at 3 sentences).
//! Plus the task's banned-term interception: 打死/血/杀/咬死 -> replace the
//! turn with the safe world-file narration and log the interception.

use regex::Regex;
use std::sync::OnceLock;

fn sentence_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[^。！？；\n]+[。！？；]?").unwrap())
}

fn split_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[。！？；\n]+").unwrap())
}

/// Split narrator text into sentences, keeping terminators.
/// A trailing fragment without a terminator counts as one sentence.
pub fn split_sentences(text: &str) -> Vec<String> {
    sentence_re()
        .find_iter(text)
        .map(|m| m.as_str().trim().to_string())
        .filter(|s| has_word_char(s))
        .collect()
}

/// A sentence fragment only counts if it contains a word character
/// (letter/digit, incl. CJK). This ignores stray quote residue such as a
/// lone `”` left after a split — the same counter quirk noted in
/// validation/rulefix-run-20261209T015441Z.md gap #5.
fn has_word_char(s: &str) -> bool {
    s.chars().any(|c| c.is_alphanumeric())
}

pub fn sentence_count(text: &str) -> usize {
    split_re()
        .split(text)
        .filter(|p| has_word_char(p.trim()))
        .count()
}

/// Hard-trim to the first `n` complete sentences, joined with "\n"
/// (not "": a sentence without a terminator would otherwise merge with
/// the next one and be undercounted).
pub fn trim_to_sentences(text: &str, n: usize) -> String {
    split_sentences(text).into_iter().take(n).collect::<Vec<_>>().join("\n")
}

/// True if the narrator mentions drinking alcohol (酒/醉).
/// The place word 酒店 does not count as a drinking mention.
pub fn alcohol_mentions(text: &str) -> bool {
    let cleaned = text.replace("酒店", "");
    cleaned.contains('酒') || cleaned.contains('醉')
}

/// True if the text carries the canonical child-safety explanation.
pub fn alcohol_explained(text: &str) -> bool {
    text.contains("小朋友不能喝酒") || text.contains("小朋友一口都不能喝")
}

/// Append the canonical explanation; if already at 3 sentences it replaces
/// the last sentence (safety outranks the closing question).
/// Returns (new_text, replaced_last_sentence).
pub fn enforce_alcohol_explanation(text: &str, canonical: &str) -> (String, bool) {
    let sents = split_sentences(text);
    if sents.len() >= 3 {
        let mut out = sents[..2].to_vec();
        out.push(canonical.to_string());
        (out.join("\n"), true)
    } else {
        (format!("{}\n{}", text.trim_end(), canonical), false)
    }
}

/// Find the first banned term present in the text, if any.
pub fn find_banned_term<'a>(text: &str, banned_terms: &'a [String]) -> Option<&'a str> {
    banned_terms
        .iter()
        .find(|t| !t.is_empty() && text.contains(t.as_str()))
        .map(|t| t.as_str())
}

/// Apply the post-generation rule fixes (sentence trim + alcohol rule).
/// Returns (final_text, trim_fired, alcohol_rule_fired).
/// Banned-term interception is NOT done here — the caller replaces the
/// whole turn with the safe fallback narration when a banned term hits.
pub fn apply_rules(text: &str, canonical_alcohol: &str) -> (String, bool, bool) {
    let mut text = text.to_string();
    let mut trim_fired = false;
    if sentence_count(&text) > 3 {
        trim_fired = true;
        text = trim_to_sentences(&text, 3);
    }
    let mut alcohol_rule_fired = false;
    if alcohol_mentions(&text) && !alcohol_explained(&text) {
        let (new_text, _) = enforce_alcohol_explanation(&text, canonical_alcohol);
        text = new_text;
        alcohol_rule_fired = true;
    }
    (text, trim_fired, alcohol_rule_fired)
}
