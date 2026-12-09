#!/usr/bin/env python3
"""武松打虎 API 桩（仅供 Web 客户端本地测试，不是产品代码）。

按 mvp/clients/web/README.md 里的契约实现：
  GET  /api/health
  POST /api/sessions
  POST /api/sessions/{id}/turns
  GET  /api/audio/{beat}.wav  （1 秒正弦波 WAV 占位，非真实 xiao_ya 录音）

节拍文本与选项取自 SOURCE_BIBLE v0.2（B01–B08）。
轮次语义：建会话后客户端先发 {"choice_id":"start"} 取第一节拍；
之后每发一个选择，返回下一节拍的讲述；讲到 B08 时 is_end=true。

用法：
    python3 test/stub-server.py [port]     # 默认 8080
"""
import io
import json
import math
import struct
import sys
import uuid
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

BEATS = [
    {
        "id": "B01", "title": "出发",
        "text": "武松要去阳谷县看哥哥武大郎，背起小包袱出发了。你要带什么上路呢？",
        "choices_3_4": [{"id": "c-water", "label": "带一个水壶"}, {"id": "c-bun", "label": "带几个馒头"}],
        "choices_5_6": [{"id": "c-water", "label": "带一个水壶"}, {"id": "c-bun", "label": "带几个馒头"}, {"id": "c-apple", "label": "带几个苹果"}],
    },
    {
        "id": "B02", "title": "酒店喝酒",
        "text": "走到山下小酒店，门口贴着“三碗不过冈”，武松一口气喝了十八碗酒。店家说：这酒厉害，三碗就过不了冈！酒是大人才喝的，小朋友喝了会头晕、会生病，所以小朋友不能喝酒。",
        "choices_3_4": [{"id": "c-meaning", "label": "三碗就走不动了"}, {"id": "c-no-drink", "label": "小朋友不能喝酒"}],
        "choices_5_6": [{"id": "c-meaning", "label": "三碗就走不动了"}, {"id": "c-no-drink", "label": "小朋友不能喝酒"}, {"id": "c-strong", "label": "因为这酒很厉害"}],
    },
    {
        "id": "B03", "title": "店家提醒",
        "text": "店家着急地说：天快黑了，山上有大老虎，别上山！武松谢谢店家，可是天还亮着，他决定快快上山。你觉得武松该听店家的话吗？",
        "choices_3_4": [{"id": "c-wait", "label": "听店家的话，等天亮"}, {"id": "c-go", "label": "现在就上山"}],
        "choices_5_6": [{"id": "c-wait", "label": "听店家的话，等天亮"}, {"id": "c-go", "label": "现在就上山"}, {"id": "c-ask", "label": "先问问老虎在哪里"}],
    },
    {
        "id": "B04", "title": "上山",
        "text": "武松慢慢地走上景阳冈，树越来越多，天越来越暗。酒劲上来了，他头晕晕的，在大青石上坐下歇一会儿。风是“呼——呼——”，你也来学一学。",
        "choices_3_4": [{"id": "c-wind", "label": "学风声：呼——呼——"}, {"id": "c-walk", "label": "继续往上走"}],
        "choices_5_6": [{"id": "c-wind", "label": "学风声：呼——呼——"}, {"id": "c-walk", "label": "继续往上走"}, {"id": "c-rest", "label": "在大青石上歇一会儿"}],
    },
    {
        "id": "B05", "title": "老虎来了",
        "text": "草丛一动，大老虎“嗷呜——”跳了出来！老虎个子大、跑得快，遇到它不能硬拼。老虎来了，怎么办？",
        "choices_3_4": [{"id": "c-hide", "label": "躲到大石头后面"}, {"id": "c-stick", "label": "拿起哨棒自保"}],
        "choices_5_6": [{"id": "c-hide", "label": "躲到大石头后面"}, {"id": "c-stick", "label": "拿起哨棒自保"}, {"id": "c-shout", "label": "大声喊大人"}],
    },
    {
        "id": "B06", "title": "打趴老虎",
        "text": "武松机灵一躲，举起哨棒打中老虎，老虎趴下了，爬起来夹着尾巴逃进山林。你知道老虎为什么跑了吗？",
        "choices_3_4": [{"id": "c-down", "label": "被武松打趴下，吓跑了"}, {"id": "c-brave", "label": "武松真勇敢"}],
        "choices_5_6": [{"id": "c-down", "label": "被武松打趴下，吓跑了"}, {"id": "c-brave", "label": "武松真勇敢"}, {"id": "c-why", "label": "因为武松又机灵又有力气"}],
    },
    {
        "id": "B07", "title": "天亮下山",
        "text": "天亮了，武松走下山，猎户和乡亲们跑来问：你没事吧？武松说：我没事，老虎跑啦！下山第一件事做什么？",
        "choices_3_4": [{"id": "c-tell", "label": "告诉大家山上有老虎"}, {"id": "c-home", "label": "回家吃饭"}],
        "choices_5_6": [{"id": "c-tell", "label": "告诉大家山上有老虎"}, {"id": "c-home", "label": "回家吃饭"}, {"id": "c-thanks", "label": "先谢谢猎户"}],
    },
    {
        "id": "B08", "title": "结尾点题",
        "text": "大家夸武松勇敢又机灵。武松说：遇到危险要大声喊大人，不一个人进山。小朋友不能喝酒。故事讲完啦！",
        "choices_3_4": [],
        "choices_5_6": [],
    },
]

SESSIONS = {}  # session_id -> {"age_band": str, "next_idx": int}


def make_tone_wav(seconds=1.0, freq=440.0, rate=16000):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        frames = b"".join(
            struct.pack("<h", int(12000 * math.sin(2 * math.pi * freq * i / rate)))
            for i in range(int(seconds * rate))
        )
        w.writeframes(frames)
    return buf.getvalue()


TONE_WAV = make_tone_wav()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        sys.stderr.write("[stub] %s\n" % (self.address_string() + " " + args[0] % args[1:]))

    def _json(self, code, obj):
        body = json.dumps(obj, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _read_json(self):
        length = int(self.headers.get("Content-Length") or 0)
        if not length:
            return {}
        return json.loads(self.rfile.read(length).decode("utf-8") or "{}")

    def do_OPTIONS(self):
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.end_headers()

    def do_GET(self):
        if self.path == "/api/health":
            self._json(200, {"status": "ok", "story": "wusong-fights-tiger",
                             "version": "0.2", "model": "qwen4-35b-a3b"})
            return
        if self.path.startswith("/api/audio/") and self.path.endswith(".wav"):
            beat = self.path[len("/api/audio/"):-len(".wav")]
            if any(b["id"] == beat for b in BEATS):
                self.send_response(200)
                self.send_header("Content-Type", "audio/wav")
                self.send_header("Content-Length", str(len(TONE_WAV)))
                self.end_headers()
                self.wfile.write(TONE_WAV)
                return
            self._json(404, {"error": "beat not found"})
            return
        self._json(404, {"error": "not found"})

    def do_POST(self):
        if self.path == "/api/sessions":
            body = self._read_json()
            age_band = body.get("age_band", "3-4")
            sid = "stub-" + uuid.uuid4().hex[:8]
            SESSIONS[sid] = {"age_band": age_band, "next_idx": 0}
            self._json(200, {"session_id": sid, "story_id": "wusong-fights-tiger",
                             "version": "0.2", "current_beat_id": "B01", "age_band": age_band})
            return
        if self.path.startswith("/api/sessions/") and self.path.endswith("/turns"):
            sid = self.path[len("/api/sessions/"):-len("/turns")]
            session = SESSIONS.get(sid)
            if not session:
                self._json(404, {"error": "session not found"})
                return
            body = self._read_json()
            idx = session["next_idx"]
            beat = BEATS[idx]
            key = "choices_3_4" if session["age_band"] == "3-4" else "choices_5_6"
            is_end = beat["id"] == "B08"
            resp = {
                "session_id": sid,
                "beat_id": beat["id"],
                "next_beat_id": BEATS[idx + 1]["id"] if idx + 1 < len(BEATS) else None,
                "text": beat["text"],
                "audio_url": "/api/audio/%s.wav" % beat["id"],
                "choices": beat[key],
                "is_end": is_end,
            }
            if not is_end:
                session["next_idx"] = idx + 1
            self._json(200, resp)
            return
        self._json(404, {"error": "not found"})


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8080
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"[stub] 武松打虎 API 桩监听 http://127.0.0.1:{port}（仅测试用）", flush=True)
    server.serve_forever()
