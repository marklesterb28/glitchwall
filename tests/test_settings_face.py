"""Piece 7c: `glitchwall settings --shot FILE` draws the native settings window's look and frame (header, readout,
footer; no controls yet) to a PNG with no window. The expected colours are the average colour of the same regions in
screenshots of the old WebView2 settings page (removed in 7g; the screenshots are frozen) (headless Edge, 560x1050, a feed with defaults), taken side by side when the
frame was written. Loose tolerance: text and scan lines differ by a pixel or two. Needs GW_FEED_EXE."""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from png_util import mean, read_png  # noqa: E402

EXE = os.environ.get("GW_FEED_EXE")
WALLPAPER = Path(__file__).resolve().parent.parent / "wallpaper"
REGIONS = {"header": (0, 0, 560, 100), "readout": (14, 118, 546, 228), "footer": (0, 980, 560, 1050)}
# average RGB of each region in the old WebView2 page
PAGE = {
    "phosphor": {"header": (7.1, 26.0, 11.4), "readout": (4.1, 19.7, 8.3), "footer": (4.1, 16.3, 6.2)},
    "orb": {"header": (22.2, 8.9, 9.3), "readout": (15.1, 12.8, 8.6), "footer": (13.7, 5.7, 6.4)},
}


@unittest.skipUnless(EXE and sys.platform == "win32", "needs GW_FEED_EXE on Windows")
class SettingsFace(unittest.TestCase):
    def shot(self, theme, *extra):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / f"{theme}.png"
            r = subprocess.run([EXE, "settings", "--shot", str(out), "--theme", theme, "--loaded", "--wallpaper", str(WALLPAPER), *extra],
                               capture_output=True, text=True, timeout=60, env={**os.environ, "GLITCHWALL_HOME": d})
            self.assertEqual(r.returncode, 0, r.stderr)
            return read_png(out)

    def test_matches_the_page_for_dark_themes(self):
        for theme, want in PAGE.items():
            img = self.shot(theme)
            self.assertEqual(img[:2], (560, 1050))
            for region, rgb in want.items():
                got = mean(img, *REGIONS[region])
                for g, w in zip(got, rgb):
                    self.assertAlmostEqual(g, w, delta=6, msg=f"{theme} {region}: {got} vs {rgb}")

    def test_a_light_theme_is_paper(self):
        img = self.shot("newsprint")
        for region in REGIONS:
            self.assertGreater(min(mean(img, *REGIONS[region])), 190, region)

    def test_size_follows_width_height_and_scale(self):
        img = self.shot("phosphor", "--width", "400", "--height", "700", "--scale", "2")
        self.assertEqual(img[:2], (800, 1400))


if __name__ == "__main__":
    unittest.main()
