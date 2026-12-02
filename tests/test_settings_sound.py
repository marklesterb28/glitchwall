"""Piece 7f: the native settings window's sounds. `glitchwall settings --sounds DIR` writes the seven recordings
as WAV files; no speaker needed. Checks that each is a short, audible, unclipped 16-bit mono file and that two
runs write the same bytes. Needs GW_FEED_EXE."""
import array
import os
import subprocess
import sys
import tempfile
import unittest
import wave
from pathlib import Path

EXE = os.environ.get("GW_FEED_EXE")
NAMES = ["drum", "offair", "onair", "clack", "tick", "click", "thunk"]


@unittest.skipUnless(EXE and sys.platform == "win32", "needs GW_FEED_EXE on Windows")
class SettingsSound(unittest.TestCase):
    def write(self, d):
        r = subprocess.run([EXE, "settings", "--sounds", d], capture_output=True, text=True, timeout=30)
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_each_sound_is_a_short_audible_wav(self):
        with tempfile.TemporaryDirectory() as d:
            self.write(d)
            for n in NAMES:
                with wave.open(str(Path(d) / f"{n}.wav")) as w:
                    self.assertEqual((w.getnchannels(), w.getsampwidth()), (1, 2), n)
                    secs = w.getnframes() / w.getframerate()
                    self.assertTrue(0.01 < secs < 0.5, f"{n} lasts {secs}s")
                    s = array.array("h", w.readframes(w.getnframes()))
                self.assertTrue(600 < max(abs(x) for x in s) < 32000, n)

    def test_same_bytes_every_time(self):
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            self.write(a)
            self.write(b)
            for n in NAMES:
                self.assertEqual((Path(a) / f"{n}.wav").read_bytes(), (Path(b) / f"{n}.wav").read_bytes(), n)


if __name__ == "__main__":
    unittest.main()
