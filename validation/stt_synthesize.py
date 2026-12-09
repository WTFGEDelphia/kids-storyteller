"""STT baseline synthesis helper: Edge TTS via the egress proxy with the
egress CA bundle. The stock edge-tts CLI cannot pass a custom SSL context,
so this drives the library directly (connector + proxy from env)."""
import asyncio
import os
import ssl

import aiohttp
import edge_tts
import edge_tts.communicate
import edge_tts.network
import edge_tts.voices

# edge-tts hardcodes SSL_CTX from certifi (imported by name into
# communicate.py and voices.py); the egress proxy MITMs with the Hatch
# Egress CA, so patch every module-level binding to trust that bundle.
_ctx = ssl.create_default_context(cafile=os.environ["SSL_CERT_FILE"])
edge_tts.network.SSL_CTX = _ctx
edge_tts.communicate.SSL_CTX = _ctx
edge_tts.voices.SSL_CTX = _ctx


def make_connector():
    ctx = ssl.create_default_context(cafile=os.environ["SSL_CERT_FILE"])
    return aiohttp.TCPConnector(ssl=ctx)


async def list_zh_voices():
    connector = make_connector()
    try:
        voices = await edge_tts.list_voices(
            proxy=os.environ.get("HTTPS_PROXY"), connector=connector
        )
        for v in voices:
            if v["Locale"].startswith("zh"):
                print(v["ShortName"], "|", v.get("Gender"), "|",
                      v.get("VoiceTag", {}).get("ContentCategories"))
    finally:
        await connector.close()


async def synth(text, voice, out_path, rate="+0%"):
    connector = make_connector()
    try:
        comm = edge_tts.Communicate(
            text, voice, rate=rate,
            proxy=os.environ.get("HTTPS_PROXY"), connector=connector,
        )
        await comm.save(out_path)
    finally:
        await connector.close()


if __name__ == "__main__":
    import sys
    if len(sys.argv) > 1 and sys.argv[1] == "voices":
        asyncio.run(list_zh_voices())
    else:
        asyncio.run(synth("武松带了水壶和哨子。", "zh-CN-YunxiaNeural",
                          "/tmp/stt_test_voice.mp3"))
        print("saved /tmp/stt_test_voice.mp3")
