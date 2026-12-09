#!/usr/bin/env python3
"""Generate B01-B08 narration with each available Piper zh voice.
Identical text per voice. Logs per-clip synthesis wall time.
Usage: venv/bin/python generate.py
"""
import json, subprocess, sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
VOICES = {
    "piper-huayan": HERE / "voices" / "zh_CN-huayan-medium.onnx",
    "piper-chaowen": HERE / "voices" / "zh_CN-chaowen-medium.onnx",
    "piper-xiao_ya": HERE / "voices" / "zh_CN-xiao_ya-medium.onnx",
}
LINES = json.loads((HERE / "lines-b01-b08.json").read_text(encoding="utf-8"))["beats"]
OUT = HERE / "audio"
OUT.mkdir(exist_ok=True)
PIPER = HERE / "venv" / "bin" / "piper"

log = []
for vname, model in VOICES.items():
    assert model.exists(), f"missing model {model}"
    for beat in LINES:
        out = OUT / f"{beat['beat']}-{vname}.wav"
        t0 = time.time()
        p = subprocess.run(
            [str(PIPER), "--model", str(model), "--output_file", str(out)],
            input=beat["text"].encode("utf-8"),
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )
        dt = time.time() - t0
        ok = p.returncode == 0 and out.exists() and out.stat().st_size > 1000
        log.append({"voice": vname, "beat": beat["beat"], "ok": ok,
                    "synth_seconds": round(dt, 2), "bytes": out.stat().st_size if out.exists() else 0,
                    "stderr": p.stderr.decode(errors="replace")[-300:] if not ok else ""})
        print(f"{beat['beat']} {vname}: {'OK' if ok else 'FAIL'} {dt:.1f}s {out.stat().st_size if out.exists() else 0}B",
              flush=True)
        if not ok:
            print(p.stderr.decode(errors="replace")[-500:], file=sys.stderr)
(HERE / "generate-log.json").write_text(json.dumps(log, ensure_ascii=False, indent=2), encoding="utf-8")
print("done:", sum(1 for r in log if r["ok"]), "/", len(log), "clips OK")
