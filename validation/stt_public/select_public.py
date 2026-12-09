"""Select >=50 short utterances from ChildMandarin dev split, ages 3-4 only."""
import json, glob, random, shutil
from pathlib import Path
from collections import Counter

HERE = Path(__file__).resolve().parent
DL = HERE / "_dl" / "dev"
OUT = HERE / "audio"
OUT.mkdir(exist_ok=True)
random.seed(20261209)

cands = []
for j in sorted(glob.glob(str(DL / "*/*.json"))):
    d = json.load(open(j, encoding="utf-8"))
    text = d.get("text", "").strip()
    # short child utterances only; drop empty / very long / latin-heavy
    if d.get("age") not in (3, 4):
        continue
    if not (3 <= len(text) <= 12):
        continue
    if any(c.isascii() and c.isalpha() for c in text):
        continue
    cands.append(d)

print("candidates age 3-4, 3-12 chars:", len(cands),
      "age3:", sum(1 for c in cands if c["age"] == 3),
      "age4:", sum(1 for c in cands if c["age"] == 4))
# spread across speakers: max 3 per speaker, prefer age 3 first
random.shuffle(cands)
cands.sort(key=lambda c: (c["age"], random.random()))
picked, per_spk = [], Counter()
for c in cands:
    if per_spk[c["speaker_id"]] >= 4:
        continue
    picked.append(c)
    per_spk[c["speaker_id"]] += 1
    if len(picked) >= 60:
        break

manifest = []
for i, c in enumerate(picked, 1):
    src = DL / c["speaker_id"] / (c["id"] + ".wav")
    dst = OUT / f"cm_{i:03d}.wav"
    shutil.copyfile(src, dst)
    manifest.append({
        "id": f"cm_{i:03d}", "source_id": c["id"],
        "text": c["text"], "age": c["age"], "gender": c["gender"],
        "speaker_id": c["speaker_id"], "accent": c.get("accent"),
        "location": c.get("location"), "device": c.get("device"),
        "file": f"audio/cm_{i:03d}.wav",
    })
(HERE / "manifest.json").write_text(
    json.dumps({"source": "BAAI/ChildMandarin dev split (via ModelScope)",
                "licence": "CC BY-NC-SA 4.0",
                "n": len(manifest),
                "age3": sum(1 for m in manifest if m["age"] == 3),
                "age4": sum(1 for m in manifest if m["age"] == 4),
                "speakers": len({m['speaker_id'] for m in manifest}),
                "items": manifest}, ensure_ascii=False, indent=2),
    encoding="utf-8")
print("picked:", len(manifest),
      "age3:", sum(1 for m in manifest if m["age"] == 3),
      "age4:", sum(1 for m in manifest if m["age"] == 4),
      "speakers:", len({m['speaker_id'] for m in manifest}))
for m in manifest[:10]:
    print(m["id"], m["age"], m["text"])
