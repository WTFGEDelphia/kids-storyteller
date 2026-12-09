#!/usr/bin/env python3
"""Run the full 20-round golden standard with patched params/endpoint.

Usage: QWEN_API_KEY=... python3 run_full20.py <temp> <top_p> <top_k>
Reuses validate_wusong_golden.py (thinking ON, max_tokens 800) but points
it at the new default endpoint http://100.72.217.1:18000/v1, model qwen4-35b-a3b.
Key only from env var; never printed/logged/written.
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import validate_wusong_golden as V

temp, top_p, top_k = float(sys.argv[1]), float(sys.argv[2]), int(sys.argv[3])
V.BASE_URL = "http://100.72.217.1:18000/v1"
V.MODEL = "qwen4-35b-a3b"
V.TEMPERATURE, V.TOP_P, V.TOP_K = temp, top_p, top_k
sys.argv = ["validate_wusong_golden.py", "--rounds", "20",
            "--out-dir", os.path.dirname(os.path.abspath(__file__))]
print(f"FULL20 temp={temp} top_p={top_p} top_k={top_k} model={V.MODEL} endpoint={V.BASE_URL}", flush=True)
raise SystemExit(V.main())
