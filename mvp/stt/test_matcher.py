"""Unit tests for mvp/stt/matcher.py — stdlib unittest, no model, no audio.

Run: python3 -m unittest discover -s mvp/stt -p "test_*.py"
(CI installs opencc-python-reimplemented + pypinyin first; the sidecar
venv already has both.)
"""
import unittest
from pathlib import Path

from matcher import match_choices, match_intent, norm_text, pinyin_of

HERE = Path(__file__).resolve().parent
WORLD = HERE.parent / "content" / "world.json"


def choices(beat, band="3-4"):
    import json

    world = json.loads(WORLD.read_text(encoding="utf-8"))
    for b in world["beats"]:
        if b["id"] == beat:
            key = "age_5_6" if band == "5-6" else "age_3_4"
            return [{"id": c["id"], "text": c["text"]}
                    for c in b["choices"][key]]
    raise KeyError(beat)


class TestNorm(unittest.TestCase):
    def test_traditional_to_simplified(self):
        self.assertEqual(norm_text("告訴大家"), "告诉大家")

    def test_digits(self):
        self.assertEqual(norm_text("喝了18碗"), "喝了十八碗")
        self.assertEqual(norm_text("3碗不过冈"), "三碗不过冈")

    def test_pinyin(self):
        self.assertEqual(pinyin_of("哨棒"), "shaobang")
        # 售 (shou) and 哨 (shao) do NOT share pinyin: 售棒 is recovered
        # by the explicit VARIANTS list, not by the pinyin channel.
        self.assertEqual(pinyin_of("售棒"), "shoubang")


class TestMatchChoices(unittest.TestCase):
    def test_exact(self):
        self.assertEqual(
            match_choices("带水壶", choices("B01"))["choice_id"], "bottle")

    def test_homophone_recovered_by_pinyin(self):
        # The systematic ASR errors from validation: 水壶->水湖,
        # 馒头->满头, 哨棒->售棒/笑棒, 店家->电家.
        self.assertEqual(
            match_choices("带水湖", choices("B01"))["choice_id"], "bottle")
        self.assertEqual(
            match_choices("带满头", choices("B01"))["choice_id"], "bun")
        self.assertEqual(
            match_choices("拿起售棒自保", choices("B05", "5-6"))["choice_id"],
            "stick")
        self.assertEqual(
            match_choices("听电家的话", choices("B03"))["choice_id"], "wait")

    def test_negation_beats_positive(self):
        # "不能喝" must not match the "能喝" choice via its substring.
        self.assertEqual(
            match_choices("不能喝", choices("B02"))["choice_id"], "no")
        self.assertEqual(
            match_choices("能喝", choices("B02"))["choice_id"], "yes")
        self.assertEqual(
            match_choices("长大了才能喝", choices("B02", "5-6"))["choice_id"],
            "grownup")

    def test_imitation(self):
        self.assertEqual(
            match_choices("呼呼", choices("B04"))["choice_id"], "wind")
        self.assertEqual(
            match_choices("嗷呜", choices("B04"))["choice_id"], "tiger")

    def test_no_match_is_none(self):
        self.assertIsNone(match_choices("我不知道", choices("B01")))
        self.assertIsNone(match_choices("", choices("B01")))
        self.assertIsNone(match_choices("今天天气很好", choices("B05")))

    def test_choice_extra_keywords(self):
        # Same intent, different function word: "躲在" vs label "躲到".
        self.assertEqual(
            match_choices("躲在大石头后面", choices("B05"))["choice_id"],
            "hide")
        self.assertEqual(
            match_choices("躲起来", choices("B05"))["choice_id"], "hide")

    def test_confidence(self):
        hit = match_choices("带水壶", choices("B01"))
        self.assertEqual(hit["confidence"], "high")
        hit = match_choices("呼呼", choices("B04"))
        self.assertEqual(hit["confidence"], "medium")


class TestMatchIntent(unittest.TestCase):
    def test_pinyin_intent(self):
        self.assertEqual(match_intent("带水湖", "B01"), "bring_water")
        self.assertEqual(match_intent("我带了售棒", "B01"), "bring_stick")

    def test_out_of_domain_falls_back(self):
        self.assertIsNone(match_intent("今天天气很好", "B01"))
        self.assertIsNone(match_intent("我想吃冰淇淋", "B05"))

    def test_replay_any_context(self):
        self.assertEqual(match_intent("再讲一遍", "B03"), "replay")


if __name__ == "__main__":
    unittest.main()
