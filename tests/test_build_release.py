"""Piece 6b: tools/build_release.py puts exactly glitchwall.exe, WebView2Loader.dll and wallpaper/** in the zip."""
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import build_release  # noqa: E402


class TestBuildZip(unittest.TestCase):
    def test_zip_holds_the_three_things_at_the_top(self):
        t = Path(tempfile.mkdtemp(prefix="gw-zip-"))
        (t / "wp" / "fonts").mkdir(parents=True)
        (t / "wp" / "__pycache__").mkdir()
        for f in ("wp/looks.js", "wp/fonts/a.woff2", "wp/config.js", "wp/__pycache__/x.pyc"):
            (t / f).write_text("x")
        (t / "g.exe").write_bytes(b"exe")
        (t / "w.dll").write_bytes(b"dll")
        build_release.build_zip(t / "g.exe", t / "w.dll", t / "wp", t / "out" / "g.zip")
        with zipfile.ZipFile(t / "out" / "g.zip") as z:
            self.assertEqual(sorted(z.namelist()),
                             ["WebView2Loader.dll", "glitchwall.exe", "wallpaper/fonts/a.woff2", "wallpaper/looks.js"])
            self.assertEqual(z.read("glitchwall.exe"), b"exe")

    def test_version_comes_from_cargo(self):
        self.assertRegex(build_release.version(), r"^\d+\.\d+\.\d+$")


if __name__ == "__main__":
    unittest.main()
