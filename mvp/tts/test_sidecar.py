#!/usr/bin/env python3
"""Unit tests for the TTS sidecar (no model, no audio, no server).

Run: python3 -m unittest discover -s mvp/tts -p "test_*.py"
"""
import io
import os
import sys
import unittest
import wave
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import sidecar  # noqa: E402


class FakeVoice:
    """Stand-in for PiperVoice: writes one silent WAV frame per char."""

    def __init__(self):
        self.calls = []

    def synthesize_wav(self, text, wav_file):
        self.calls.append(text)
        wav_file.setnchannels(1)
        wav_file.setsampwidth(2)
        wav_file.setframerate(22050)
        wav_file.writeframes(b"\x00\x00" * max(1, len(text)))


class TestSynthesizeWavBytes(unittest.TestCase):
    def test_wav_bytes_valid(self):
        data = sidecar.synthesize_wav_bytes(FakeVoice(), "武松出发了。")
        with wave.open(io.BytesIO(data), "rb") as w:
            self.assertEqual(w.getframerate(), 22050)
            self.assertEqual(w.getnchannels(), 1)
            self.assertGreater(w.getnframes(), 0)

    def test_newlines_become_spaces(self):
        voice = FakeVoice()
        sidecar.synthesize_wav_bytes(voice, "第一句。\n第二句。\n第三句。")
        self.assertEqual(voice.calls, ["第一句。 第二句。 第三句。"])

    def test_empty_text_raises(self):
        with self.assertRaises(ValueError):
            sidecar.synthesize_wav_bytes(FakeVoice(), "   \n  ")

    def test_long_text_not_truncated_here(self):
        # Length gating lives in the HTTP handler (400 over 500 chars);
        # the pure function synthesizes whatever it is given.
        voice = FakeVoice()
        data = sidecar.synthesize_wav_bytes(voice, "啊" * 600)
        self.assertGreater(len(data), 0)


class TestLimits(unittest.TestCase):
    def test_max_text_chars(self):
        self.assertEqual(sidecar.MAX_TEXT_CHARS, 500)


if __name__ == "__main__":
    unittest.main()
