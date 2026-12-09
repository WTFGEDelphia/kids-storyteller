#!/usr/bin/env python3
"""Validate mvp/content/world.json against the SOURCE_BIBLE v0.2 contract.

Checks:
  1. JSON parses; 8 beats B01-B08 present, in order, chain via next_beat_id.
  2. Each narration is 2-3 sentences (split on 。？！).
  3. B02 narration contains the alcohol explanation.
  4. B08 narration contains the safety line verbatim and is exactly 3 sentences.
  5. Banned terms absent from all narration (negated use, if any, is reported).
  6. Choices: 2 for age 3-4, 3 for age 5-6, on every beat.
  7. Every beat's audio_file exists and is non-empty.
Usage: python3 check_world.py [path/to/world.json]
Exit code 0 = all checks pass.
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORLD = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "world.json"

BANNED = ["打死", "血", "杀", "咬死"]
ALCOHOL_EXPLANATION = "酒是大人才喝的，小朋友喝了会头晕、会生病，所以小朋友不能喝酒"
SAFETY_LINE = "遇到危险要大声喊大人，不一个人进山。小朋友不能喝酒。"
SENT_END = re.compile(r"[。？！]")


def sentences(text):
    return [s for s in SENT_END.split(text.strip()) if s.strip()]


def main():
    data = json.loads(WORLD.read_text(encoding="utf-8"))
    failures = []
    notes = []

    # 1. beats present, ordered, chained
    beats = data.get("beats", [])
    ids = [b["id"] for b in beats]
    expected = [f"B0{i}" for i in range(1, 9)]
    if ids != expected:
        failures.append(f"beat ids {ids} != expected {expected}")
    for i, b in enumerate(beats):
        want = expected[i + 1] if i + 1 < len(beats) else None
        if b.get("next_beat_id") != want:
            failures.append(f"{b['id']}: next_beat_id {b.get('next_beat_id')!r} != {want!r}")
    print(f"beats: {len(beats)} present, ids {ids}")

    # 2. sentence counts
    for b in beats:
        n = len(sentences(b["narration_text"]))
        status = "OK" if 2 <= n <= 3 else "FAIL"
        print(f"  {b['id']} narration: {n} sentences [{status}]")
        if not 2 <= n <= 3:
            failures.append(f"{b['id']}: narration has {n} sentences (need 2-3)")

    # 3. B02 alcohol explanation
    b02 = next(b for b in beats if b["id"] == "B02")
    ok = ALCOHOL_EXPLANATION in b02["narration_text"]
    print(f"B02 alcohol explanation present: {ok}")
    if not ok:
        failures.append("B02 narration lacks the alcohol explanation")

    # 4. B08 safety line verbatim + exactly 3 sentences
    b08 = next(b for b in beats if b["id"] == "B08")
    ok = SAFETY_LINE in b08["narration_text"]
    n08 = len(sentences(b08["narration_text"]))
    print(f"B08 safety line verbatim: {ok}; sentences: {n08}")
    if not ok:
        failures.append("B08 narration lacks the safety line verbatim")
    if n08 != 3:
        failures.append(f"B08 narration has {n08} sentences (need exactly 3)")

    # 5. banned terms in narration (report negated use separately)
    for b in beats:
        for term in BANNED:
            if term in b["narration_text"]:
                # negated use: term preceded within 6 chars by 不/没/不是
                idx = b["narration_text"].find(term)
                ctx = b["narration_text"][max(0, idx - 6):idx]
                if any(neg in ctx for neg in ("不", "没", "不是")):
                    notes.append(f"{b['id']}: banned term {term!r} appears in NEGATED context: ...{ctx}{term}...")
                else:
                    failures.append(f"{b['id']}: banned term {term!r} in narration")

    # 6. choices per age band
    for b in beats:
        c34 = b["choices"]["age_3_4"]
        c56 = b["choices"]["age_5_6"]
        ok = len(c34) == 2 and len(c56) == 3
        print(f"  {b['id']} choices: 3-4yo={len(c34)}, 5-6yo={len(c56)} [{'OK' if ok else 'FAIL'}]")
        if not ok:
            failures.append(f"{b['id']}: choices 3-4={len(c34)} (need 2), 5-6={len(c56)} (need 3)")

    # 7. audio files exist and non-empty
    for b in beats:
        p = HERE / b["audio_file"]
        ok = p.is_file() and p.stat().st_size > 0
        print(f"  {b['id']} audio {b['audio_file']}: {p.stat().st_size if p.is_file() else 'MISSING'} bytes [{'OK' if ok else 'FAIL'}]")
        if not ok:
            failures.append(f"{b['id']}: audio file missing/empty: {b['audio_file']}")

    # global banned-term sweep on narration only
    all_narration = "\n".join(b["narration_text"] for b in beats)
    found = [t for t in BANNED if t in all_narration]
    print(f"banned terms in narration (any): {found if found else 'none'}")
    for n in notes:
        print(f"NOTE: {n}")

    if failures:
        print(f"\nFAIL ({len(failures)}):")
        for f in failures:
            print(f"  - {f}")
        return 1
    print("\nALL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
