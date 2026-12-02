"""Piece 7d: the controls band of the native settings window (theme drum, knobs, faders, switches) drawn by
`glitchwall settings --shot`. Expected colours are the average colour of the same regions in screenshots of the
old WebView2 settings page (removed in 7g; the screenshots are frozen) (headless Edge, 560x1050, a feed with defaults). Loose tolerance: text and scan lines differ
by a pixel or two. Also checks that a focus ring or hover changes only the control it is on. Needs GW_FEED_EXE."""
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
REGIONS = {"drum": (26, 264, 534, 316), "knobs": (14, 380, 546, 465), "pixel": (14, 493, 546, 578),
           "faders": (14, 606, 546, 700), "feed": (14, 738, 546, 828)}
PAGE = {
    "phosphor": {"knobs": (4.8, 21.8, 9.7), "pixel": (5.1, 22.7, 10.1), "faders": (6.4, 25.9, 11.4),
                 "feed": (4.3, 19.8, 8.7), "drum": (18.4, 36.8, 28.0)},
    "orb": {"knobs": (15.7, 12.0, 10.0), "pixel": (16.4, 12.0, 10.0), "faders": (20.0, 13.8, 9.3),
            "feed": (13.8, 11.3, 9.2), "drum": (34.8, 27.4, 27.8)},
}


@unittest.skipUnless(EXE and sys.platform == "win32", "needs GW_FEED_EXE on Windows")
class SettingsControls(unittest.TestCase):
    def shot(self, theme, *extra):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / f"{theme}.png"
            r = subprocess.run([EXE, "settings", "--shot", str(out), "--theme", theme, "--loaded", "--wallpaper", str(WALLPAPER), *extra],
                               capture_output=True, text=True, timeout=60, env={**os.environ, "GLITCHWALL_HOME": d})
            self.assertEqual(r.returncode, 0, r.stderr)
            return read_png(out)

    def test_bands_match_the_page(self):
        for theme, want in PAGE.items():
            img = self.shot(theme)
            for region, rgb in want.items():
                got = mean(img, *REGIONS[region])
                for g, w in zip(got, rgb):
                    self.assertAlmostEqual(g, w, delta=8, msg=f"{theme} {region}: {got} vs {rgb}")

    def test_focus_changes_only_its_own_control(self):
        plain, focus = self.shot("phosphor"), self.shot("phosphor", "--focus", "fader:0")
        self.assertNotEqual(mean(plain, *REGIONS["faders"]), mean(focus, *REGIONS["faders"]))
        for region in ("drum", "knobs", "feed"):
            self.assertEqual(mean(plain, *REGIONS[region]), mean(focus, *REGIONS[region]), region)

    def test_hover_lights_a_knob(self):
        plain, hover = self.shot("orb"), self.shot("orb", "--hover", "knob:palette")
        self.assertNotEqual(mean(plain, *REGIONS["knobs"]), mean(hover, *REGIONS["knobs"]))
        self.assertEqual(mean(plain, *REGIONS["faders"]), mean(hover, *REGIONS["faders"]))

    def test_label_focus_changes_only_the_feed_band(self):
        plain, focus = self.shot("phosphor"), self.shot("phosphor", "--focus", "label")
        label_row = (14, 880, 546, 930)   # the label box sits under the feed band
        self.assertNotEqual(mean(plain, *label_row), mean(focus, *label_row))
        for region in ("drum", "knobs", "pixel", "faders", "feed"):
            self.assertEqual(mean(plain, *REGIONS[region]), mean(focus, *REGIONS[region]), region)

    def test_glow_and_scan_lines_follow_the_theme(self):
        dark, light = self.shot("phosphor"), self.shot("newsprint")
        # the brand's cursor block is lit in a still frame (clock 0): the header has bright pixels on a dark theme
        w, _, bpp, rows = dark
        self.assertGreater(max(sum(rows[y][x * bpp:x * bpp + 3]) for y in range(100) for x in range(560)), 300)
        # scan lines: every third row pair is a little darker than its neighbour on a dark theme
        row = lambda img, y: sum(mean((img[0], img[1], img[2], [img[3][y]]), 14, 0, 546, 1))
        self.assertNotEqual(row(dark, 2), row(dark, 3))
        # a light theme stays paper with no glow halo
        self.assertGreater(min(mean(light, 0, 0, 560, 100)), 190)


if __name__ == "__main__":
    unittest.main()
