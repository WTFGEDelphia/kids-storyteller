"""Pinyin-tolerant keyword matching for the kids-storytelling STT channel.

Why this module exists (validation findings, 2026-12-09):

- Whisper `zh` outputs Traditional Chinese by default, so every transcript
  is converted Traditional -> Simplified with OpenCC *before* matching,
  otherwise e.g. "告訴大家" never matches "告诉大家".
- Most transcription misses are systematic same-sound substitutions on the
  story's load-bearing nouns (水壶->水湖, 馒头->满头, 哨棒->售棒/笑棒,
  店家->电家, 武松->吴松/五松). Character matching scored 66.1% intent on
  the synthetic set with tiny; toneless-pinyin matching on the *same*
  transcripts scored 83.9% (validation/stt_pinyin_analysis.py). So the
  production matcher matches on toneless pinyin, with character matching
  kept as a first pass.
- Arabic digits in transcripts are normalised to Chinese numerals
  ("18碗" -> "十八碗", "3碗" -> "三碗") before matching.
- Imitation sounds (嗷呜/呼呼/咚咚咚/哈哈哈) are unstable in both models
  (~50%): they are matched like any other keyword here, but the caller
  must treat a miss as "show the buttons", never as a failure to proceed.

Matching rules (voice is auxiliary, never auto-advances):

- Candidates are always restricted by dialogue context: the caller passes
  only the current beat's choices (production) or the context's intents
  (evaluation). Nothing outside the current question can match.
- Patterns are tried longest-first, so "不能喝" beats "能喝" and
  "长大了才能喝" beats "能喝".
- A match returns (id, matched_keyword, confidence) where confidence is
  "high" for a >=3-character keyword and "medium" for a 2-character one.
  No match returns None: the caller falls back to the buttons.
- `no_speech` / empty transcripts never match.
"""
import re
from pathlib import Path

from opencc import OpenCC
from pypinyin import Style, lazy_pinyin

_T2S = OpenCC("t2s")

# Punctuation / filler stripped before matching. Whitespace, dashes
# (the "——" in 呼——呼——), quotes and the "学…叫" wrappers are noise.
PUNCT = re.compile(r"[^\w\u4e00-\u9fff]+", re.UNICODE)

# Arabic -> Chinese numerals, longest first (18 before 1, 10-19 before 0-9).
_DIGITS = [
    ("19", "十九"), ("18", "十八"), ("17", "十七"), ("16", "十六"),
    ("15", "十五"), ("14", "十四"), ("13", "十三"), ("12", "十二"),
    ("11", "十一"), ("10", "十"),
    ("9", "九"), ("8", "八"), ("7", "七"), ("6", "六"), ("5", "五"),
    ("4", "四"), ("3", "三"), ("2", "二"), ("1", "一"), ("0", "零"),
]

# Observed systematic ASR confusions of load-bearing story nouns, kept as
# explicit character-level variants as a safety net under the pinyin
# channel (most of these already share pinyin with the correct form).
VARIANTS = {
    "哨棒": ["售棒", "笑棒", "少棒", "授棒", "手棒", "梢棒"],
    "水壶": ["水湖"],
    "馒头": ["满头"],
    "店家": ["电家"],
    "武松": ["吴松", "五松"],
    "大石头": ["蛋石头"],
    "三碗不过冈": ["三碗不过钢", "3碗不过钢"],
    "嗷呜": ["熬呜", "阿嬷"],
    "咚咚": ["冬冬", "中中"],
}


def norm_text(s: str) -> str:
    """OpenCC t2s + digit normalisation + punctuation stripping."""
    s = _T2S.convert(s or "")
    for arabic, chinese in _DIGITS:
        s = s.replace(arabic, chinese)
    return PUNCT.sub("", s)


def pinyin_of(s: str) -> str:
    """Toneless pinyin, no spaces: '哨棒' -> 'shaobang'."""
    return "".join(lazy_pinyin(norm_text(s), style=Style.NORMAL))


# Extra keywords per choice id, beyond what the label text yields.
# Labels are short ("躲到大石头后面"), but children say the same thing
# with different function words ("躲在大石头后面", "躲起来"); the
# intent-pattern vocabulary from validation already covers these forms,
# so the production choice matcher uses it too. Keyed by choice id so a
# keyword can never leak across beats (matching is always restricted to
# the current beat's choices).
CHOICE_KEYWORDS_EXTRA = {
    "bottle": ["水壶"],
    "bun": ["馒头"],
    "apple": ["苹果"],
    "no": ["不能喝"],
    "yes": ["能喝"],
    "grownup": ["长大了才能喝", "长大才能喝"],
    "wait": ["听店家", "店家的话", "等天亮", "天亮再走"],
    "go": ["现在就上山", "现在上山", "马上上山", "就上山"],
    "rest": ["先在店里歇一会儿", "店里歇一会儿", "天亮再走"],
    "wind": ["呼呼", "风声"],
    "tiger": ["嗷呜", "老虎叫"],
    "bird": ["小鸟叫", "鸟叫"],
    "hide": ["躲到大石头", "躲在大石头", "躲到石头", "躲起来", "躲开",
             "大石头后面"],
    "stick": ["拿起哨棒", "用哨棒", "哨棒打", "哨棒"],
    "shout": ["大声喊大人", "大声喊", "喊大人"],
    "knocked": ["打趴下", "打趴下了", "被武松打趴下"],
    "scared": ["害怕了", "它害怕了"],
    "warn": ["告诉大家", "告诉大家山上有老虎", "山上有老虎"],
    "eat": ["回家吃饭", "回家"],
    "thanks": ["谢谢猎户叔叔", "谢谢猎户", "谢谢叔叔"],
    "again": ["再讲一遍", "再讲一次", "再讲", "重新讲"],
    "tomorrow": ["明天再讲"],
    "retell": ["我来讲给妈妈听", "讲给妈妈听"],
}


def _keywords_for_label(label: str) -> list:
    """Candidate keywords for one choice label.

    The full label plus each punctuation-separated fragment (e.g. the two
    halves of "听店家的话，等天亮"), minus leading verbs / wrappers that
    would over-match ("带", "学", "先"). A fragment of 1 character is
    dropped: single characters match far too broadly in pinyin.
    Fragments are split on the *raw* label first: normalising
    "呼——呼——" joins the dashes away into "呼呼", while splitting after
    normalising would leave the unmatchable "学风声呼呼".
    """
    cands = {label}
    for frag in re.split(r"[，。：；、]", label):
        cands.add(frag)
    cands = {norm_text(c) for c in cands}
    out = set()
    for c in cands:
        if len(c) >= 2:
            out.add(c)
        if len(c) >= 3 and c[0] in "带学先再":
            out.add(c[1:])
        # "学风声" -> "风声"; "学老虎叫" -> "老虎叫" (drop 学, keep 叫:
        # "老虎" alone would also match the B05 tiger narration).
        if c.startswith("学") and len(c) >= 3:
            out.add(c[1:])
    return sorted(out)


def _expand_variants(kw: str) -> set:
    """Keyword plus its observed ASR-variant forms.

    Variants are keyed by the load-bearing noun ("哨棒"), but keywords are
    usually longer phrases ("拿起哨棒自保"), so expansion replaces the
    noun *inside* the phrase. Needed because 售 (shou) and 哨 (shao) do
    NOT share pinyin — the pinyin channel alone cannot recover 售棒, the
    explicit variant list does (validation analysis B).
    """
    out = {kw}
    for src, variants in VARIANTS.items():
        if src in kw:
            for v in variants:
                out.add(kw.replace(src, v))
    return out


def _all_patterns(keywords: list) -> list:
    """Expand keywords with observed ASR variants, as (pinyin, chars)."""
    pats = set()
    for kw in keywords:
        for form in _expand_variants(kw):
            pats.add((pinyin_of(form), form))
    # Longest pinyin first so a longer, more specific keyword wins.
    return sorted(pats, key=lambda p: -len(p[0]))


def match_choices(transcript: str, choices: list) -> dict | None:
    """Match a transcript against one beat's choices.

    `choices`: [{"id": ..., "text": ...}] for the current beat + age band.
    Returns {"choice_id", "choice_text", "matched_keyword",
    "confidence"} or None (caller falls back to the buttons).
    """
    text = norm_text(transcript)
    if not text:
        return None
    text_py = pinyin_of(text)
    # Character pass first (exact), then pinyin pass; both longest-first.
    # Build one ranked candidate list per choice and scan in order.
    ranked = []
    for ch in choices:
        kws = _keywords_for_label(ch["text"])
        kws += CHOICE_KEYWORDS_EXTRA.get(ch["id"], [])
        for kw in kws:
            for form in _expand_variants(kw):
                ranked.append((form, ch))
    ranked.sort(key=lambda kc: -len(kc[0]))
    for kw, ch in ranked:
        if kw and kw in text:
            return _hit(ch, kw)
    ranked_py = []
    for ch in choices:
        kws = _keywords_for_label(ch["text"])
        kws += CHOICE_KEYWORDS_EXTRA.get(ch["id"], [])
        for py, kw in _all_patterns(kws):
            ranked_py.append((py, kw, ch))
    ranked_py.sort(key=lambda p: -len(p[0]))
    for py, kw, ch in ranked_py:
        if py and py in text_py:
            return _hit(ch, kw)
    return None


def _hit(choice: dict, keyword: str) -> dict:
    return {
        "choice_id": choice["id"],
        "choice_text": choice["text"],
        "matched_keyword": keyword,
        "confidence": "high" if len(keyword) >= 3 else "medium",
    }


# --- Intent matching (evaluation + recall-style questions) ---------------
# Ported from validation/stt_run.py PATTERNS / CONTEXT_INTENTS, matched
# here with the same pinyin-tolerant channel as match_choices. Used by the
# slice-C evaluation to score intent rate on the synthetic test set, and
# available to any future recall beat that is not a plain choice.
INTENT_PATTERNS = {
    "bring_water": ["水壶"],
    "bring_food": ["馒头", "带饼", "带吃的"],
    "bring_stick": ["带哨棒", "带梢棒", "哨棒"],
    "listen_shopkeeper": ["听店家", "店家的话", "等天亮", "天亮再走"],
    "go_now": ["现在就上山", "现在上山", "马上上山", "就上山"],
    "hide_rock": ["躲到大石头", "躲在大石头", "躲到石头", "躲起来", "躲开"],
    "use_stick": ["拿起哨棒", "拿起梢棒", "用哨棒", "用梢棒", "哨棒打"],
    "shout_adult": ["大声喊大人", "大声喊", "喊大人"],
    "tell_everyone": ["告诉大家"],
    "go_home": ["回家吃饭", "回家"],
    "imitate_roar": ["嗷呜", "熬呜", "老虎叫"],
    "imitate_wind": ["呼呼"],
    "imitate_knock": ["咚咚", "冬冬"],
    "imitate_laugh": ["哈哈"],
    "recall_bowls": ["几碗酒", "十八碗", "十八"],
    "recall_sanwan": ["三碗不过冈", "三碗", "走不动"],
    "recall_can_drink": ["小朋友能喝酒", "小朋友可以喝酒", "能喝酒吗",
                          "可以喝酒吗", "不能喝酒", "不能喝"],
    "recall_weapon": ["带了什么打老虎", "什么打老虎", "哨棒", "梢棒"],
    "recall_why_fled": ["为什么跑了", "为什么跑", "打趴下", "打跑了"],
    "recall_shout_who": ["遇到危险", "喊谁", "喊大人"],
    "recall_tiger_where": ["老虎在", "景阳冈"],
    "replay": ["再讲一遍", "再讲一次", "再讲", "重新讲"],
}

CONTEXT_INTENTS = {
    "B01": ["bring_water", "bring_food", "bring_stick"],
    "B02": ["recall_bowls", "recall_sanwan", "recall_can_drink"],
    "B03": ["listen_shopkeeper", "go_now", "recall_tiger_where"],
    "B04": ["imitate_wind"],
    "B05": ["hide_rock", "use_stick", "shout_adult", "imitate_roar",
            "imitate_knock"],
    "B06": ["recall_why_fled"],
    "B07": ["tell_everyone", "go_home", "imitate_laugh"],
    "B08": ["recall_can_drink", "recall_weapon", "recall_shout_who"],
    "any": ["replay"],
}


def match_intent(transcript: str, context: str) -> str | None:
    """Pinyin-tolerant intent match restricted to the context's intents."""
    text = norm_text(transcript)
    if not text:
        return None
    text_py = pinyin_of(text)
    cands = CONTEXT_INTENTS.get(context, [])
    pairs = []
    for intent in cands + CONTEXT_INTENTS["any"]:
        for pat in INTENT_PATTERNS.get(intent, []):
            for form in _expand_variants(pat):
                pairs.append((form, intent))
    pairs.sort(key=lambda x: -len(x[0]))
    for pat, intent in pairs:
        if pat in text:
            return intent
    pairs_py = [(pinyin_of(p), it) for p, it in pairs]
    pairs_py.sort(key=lambda x: -len(x[0]))
    for py, intent in pairs_py:
        if py and py in text_py:
            return intent
    return None


def load_world_choices(world_path: str | Path, beat_id: str,
                       age_band: str) -> list:
    """Choices for one beat + age band from world.json (empty if unknown)."""
    import json

    try:
        world = json.loads(Path(world_path).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return []
    for beat in world.get("beats", []):
        if beat.get("id") == beat_id:
            key = "age_5_6" if age_band == "5-6" else "age_3_4"
            return [{"id": c["id"], "text": c["text"]}
                    for c in beat.get("choices", {}).get(key, [])]
    return []
