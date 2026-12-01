"""`glitchwall demo` (piece 2c of docs/native-plan.md), in live (the scripted session), ambient and art mode, with a
fresh state folder whose settings.json changes the theme and a slider: the demo takes the look from the settings plus
what it is given (--rain stars) and everything else from the defaults. What it should say is saved in
fixtures/demo.json, recorded from the Python demo (git tag python-last) when it was retired (piece 6c); the fake
keys in it carry the invisible marker of tools/fixture_text.py, taken out here. Needs GW_FEED_EXE."""
import http.client
import json
import os
import re
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
WALLPAPER = HERE.parent / "wallpaper"
FX = json.loads((HERE / "fixtures" / "demo.json").read_text(encoding="utf-8").replace("", ""))
KINDS = {"$", "PS>", "read", "edit", "write", "find", "web", "agent"}
SAVED = FX["saved"]
FAKE_SECRETS = ("live_51HdemoNotARealKey", "demoDemoDemoDemoDemo", "hunter2")


@unittest.skipUnless(os.environ.get("GW_FEED_EXE"), "set GW_FEED_EXE to the glitchwall exe to check the demo")
class DemoChecks:
    MODE = "live"
    PORT = 0

    @classmethod
    def setUpClass(cls):
        cls.home = Path(tempfile.mkdtemp(prefix="gw-demo-"))
        (cls.home / "settings.json").write_text(json.dumps(SAVED), encoding="utf-8")
        cls.proc = subprocess.Popen([os.environ["GW_FEED_EXE"], "demo", "--port", str(cls.PORT), "--pace", "0.02",
                                     "--mode", cls.MODE, "--rain", "stars", "--wallpaper", str(WALLPAPER)],
                                    env={**os.environ, "GLITCHWALL_HOME": str(cls.home)},
                                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        body = b""
        for _ in range(100):
            try:
                st, body = cls.get("/config.js")
                if st == 200:
                    break
            except OSError:
                pass
            time.sleep(0.05)
        cls.config = body.decode()
        cls.key = json.loads(re.fullmatch(r"window\.FEED = (\{.*\});\n", cls.config).group(1))["key"]

    @classmethod
    def tearDownClass(cls):
        cls.proc.kill()
        cls.proc.wait(5)

    @classmethod
    def get(cls, path, headers=None, method="GET", body=None):
        c = http.client.HTTPConnection("127.0.0.1", cls.PORT, timeout=5)
        c.putrequest(method, path, skip_host=True)
        for k, v in (headers or {"Host": f"127.0.0.1:{cls.PORT}"}).items():
            c.putheader(k, v)
        if body is not None:
            c.putheader("Content-Length", str(len(body)))
        c.endheaders(body)
        r = c.getresponse()
        data = r.read()
        c.close()
        return r.status, data

    def feed(self):
        st, body = self.get(f"/feed?key={self.key}")
        self.assertEqual(st, 200)
        return json.loads(body), body.decode()

    def label(self):
        return FX[self.MODE]["label"]

    def test_config_js(self):
        d = json.loads(re.fullmatch(r"window\.FEED = (\{.*\});\n", self.config).group(1))
        self.assertEqual(list(d), ["port", "key", "label"])
        self.assertEqual((d["port"], d["label"]), (self.PORT, self.label() + "  [demo]"))
        self.assertRegex(d["key"], r"^[A-Za-z0-9_-]{32}$")   # random per run

    def test_feed(self):
        d, raw = self.feed()
        self.assertEqual(d["mode"], self.MODE)
        self.assertEqual(d["label"], self.label() + "  [demo]" if self.label() else "")
        self.assertEqual(d["look"], FX[self.MODE]["look"])
        self.assertEqual((d["tune"], d["opts"], d["paused"]), (FX["tune"], FX["opts"], False))
        evs = []
        for _ in range(60):
            time.sleep(0.05)
            d, raw = self.feed()
            evs = d["events"]
            if len(evs) >= 12 or self.MODE == "art":
                break
        if self.MODE == "art":
            self.assertEqual(evs, [])
            return
        self.assertGreaterEqual(len(evs), 4)
        for e in evs:
            self.assertIn(e["kind"], KINDS | {"out", "err"})
            self.assertIn(e["proj"], FX["ambient_projects"] if self.MODE == "ambient" else FX["demo_projects"])
        if self.MODE == "live":
            script = {t for _, text, out in FX["script"] for t in (text, out)}
            for e in evs:
                if "••••" not in e["text"]:
                    self.assertIn(e["text"], script)
            self.assertEqual([e["text"] for e in evs[:2]], [FX["script"][0][1], FX["script"][0][2]])
        for s in FAKE_SECRETS:
            self.assertNotIn(s, raw)

    def test_page_and_no_settings_window(self):
        st, body = self.get("/")
        self.assertEqual((st, body), (200, (WALLPAPER / "index.html").read_bytes()))
        self.assertEqual(self.get(f"/settings?key={self.key}")[0], 404)
        hd = {"Host": f"127.0.0.1:{self.PORT}", "Origin": f"http://127.0.0.1:{self.PORT}", "Content-Type": "application/json"}
        self.assertEqual(self.get(f"/settings?key={self.key}", hd, "POST", b'{"paused": true}')[0], 404)
        self.assertEqual(json.loads((self.home / "settings.json").read_text(encoding="utf-8")), SAVED)   # left alone

    def test_refusals(self):
        p = self.PORT
        for path, headers in ((f"/feed?key={'x' * 32}", {"Host": f"127.0.0.1:{p}"}),
                              (f"/feed?key={self.key}", {"Host": f"127.0.0.1:{p}", "Origin": "https://evil.example"}),
                              (f"/feed?key={self.key}", {"Host": f"evil.example:{p}"}),
                              ("/index.html", {"Host": f"evil.example:{p}"})):
            with self.subTest(path=path, headers=headers):
                self.assertEqual(self.get(path, headers), (403, b""))


class TestDemoLive(DemoChecks, unittest.TestCase):
    PORT, MODE = 47924, "live"


class TestDemoAmbient(DemoChecks, unittest.TestCase):
    PORT, MODE = 47925, "ambient"


class TestDemoArt(DemoChecks, unittest.TestCase):
    PORT, MODE = 47926, "art"


if __name__ == "__main__":
    unittest.main()
