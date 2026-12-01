"""glitchwall's typed commands (config, themes, reset, export) and the lifecycle ones (start, stop, status, pause,
resume), run as the exe. Their expected output is saved in fixtures/cli.json, recorded from the Python program (git
tag python-last) when it was retired (docs/native-plan.md, piece 6c): the same lines, minus the `renderer` setting
that went with `renderer = web`. Every state folder and registry key is throwaway. Needs GW_FEED_EXE."""
import json
import os
import socket
import subprocess
import sys
import tempfile
import uuid
import unittest
from pathlib import Path

EXE = os.environ.get("GW_FEED_EXE")
WALLPAPER = Path(__file__).resolve().parent.parent / "wallpaper"
FIXTURES = json.loads((Path(__file__).resolve().parent / "fixtures" / "cli.json").read_text(encoding="utf-8"))
KEY = "k" * 43
RUN_PATH = r"Software\Microsoft\Windows\CurrentVersion\Run"


def home(settings: dict | None = None) -> Path:
    h = Path(tempfile.mkdtemp(prefix="gw-cli-"))
    (h / "key").write_text(KEY, encoding="utf-8")
    if settings is not None:
        (h / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
    return h


def saved(h: Path):
    f = h / "settings.json"
    return json.loads(f.read_text(encoding="utf-8")) if f.exists() else None


@unittest.skipUnless(EXE and sys.platform == "win32", "set GW_FEED_EXE to the glitchwall exe")
class TestCli(unittest.TestCase):
    def rust(self, args, h):
        p = subprocess.run([EXE, *args, "--wallpaper", str(WALLPAPER)], capture_output=True, timeout=60,
                           env={**os.environ, "GLITCHWALL_HOME": str(h)})
        out = p.stdout.decode("utf-8")
        return p.returncode, out.replace(str(h.resolve()), "H").replace(h.resolve().as_uri(), "U").replace(str(h), "H")

    def check(self, name, args):
        fx = FIXTURES[name]
        h = home(fx["settings"])
        code, out = self.rust(args, h)
        self.assertEqual([code, out], fx["result"])
        self.assertEqual(saved(h), fx["saved"])
        return h

    def test_config_lists_every_setting(self):
        self.check("config_defaults", ["config"])

    def test_config_changes(self):
        h = self.check("config_changes", FIXTURES["config_changes"]["args"])
        s = saved(h)
        self.assertEqual((s["mode"], s["linger"], s["agent_gemini"]), ("ambient", 9, True))

    def test_themes(self):
        self.check("themes", ["themes"])
        self.assertIn("* amber", FIXTURES["themes"]["result"][1])

    def test_reset_settings(self):
        # reset ends by starting glitchwall again, so the port is one this test holds: the start is refused, and
        # nothing real is ever launched
        fx = FIXTURES["reset"]
        with socket.socket() as srv:
            srv.bind(("127.0.0.1", 0))
            srv.listen(16)
            port = srv.getsockname()[1]
            h = home({**fx["settings"], "port": port})
            code, out = self.rust(["reset"], h)
        self.assertEqual(code, 1)
        self.assertTrue(out.startswith(fx["result"][1]), out)
        self.assertIn(f"port {port} is in use by another program", out)
        self.assertEqual(saved(h), {**fx["saved"], "port": port})

    def test_export(self):
        fx = FIXTURES["export"]
        h = home(fx["settings"])
        out = h / "out"
        code, text = self.rust(["export", str(out)], h)
        self.assertEqual([code, text], fx["result"])
        self.assertEqual(sorted(str(f.relative_to(out)) for f in out.rglob("*")), fx["files"])
        self.assertEqual((out / "config.js").read_text(encoding="utf-8"), fx["config_js"])

    def test_refuses_nonsense(self):
        code, _ = self.rust(["config", "--mode", "loud"], home())
        self.assertEqual(code, 2)

    def test_no_renderer_setting_any_more(self):
        h = home({"renderer": "web"})   # an old settings file: the key is dropped on the next save
        self.assertEqual(self.rust(["config", "--renderer", "web", "--linger", "9"], h)[0], 0)
        self.assertNotIn("renderer", saved(h) or {})


@unittest.skipUnless(EXE and sys.platform == "win32", "set GW_FEED_EXE to the glitchwall exe")
class TestLifecycle(unittest.TestCase):
    """start, stop, status, pause, resume. Every state folder and the registry key are throwaway: no real wallpaper
    is started, stopped or read, and autostart is looked up under a made-up HKCU key."""

    def setUp(self):
        import winreg
        self.winreg = winreg
        self.root = rf"Software\glitchwall-test-{uuid.uuid4().hex}"
        self.sleepers = []
        self.addCleanup(self.cleanup)

    def cleanup(self):
        for p in self.sleepers:
            p.kill()
        parts = RUN_PATH.split("\\")
        subs = [self.root + "\\" + "\\".join(parts[:i]) for i in range(len(parts), 0, -1)] + [self.root]
        for sub in subs:
            try:
                self.winreg.DeleteKey(self.winreg.HKEY_CURRENT_USER, sub)
            except OSError:
                pass

    def rust(self, args, h):
        p = subprocess.run([EXE, *args, "--wallpaper", str(WALLPAPER)], capture_output=True, timeout=60,
                           env={**os.environ, "GLITCHWALL_HOME": str(h), "GLITCHWALL_REG_ROOT": self.root})
        return p.returncode, p.stdout.decode("utf-8")

    def sleeper(self):
        # a process the exe will take for glitchwall's (it also counts a "python" one: an old install's feed)
        p = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(120)"])
        self.sleepers.append(p)
        return p

    def test_pause_and_resume(self):
        for cmd in ("pause", "resume"):
            fx = FIXTURES[cmd]
            h = home(fx["settings"])
            self.assertEqual(list(self.rust([cmd], h)), fx["result"])
            self.assertEqual(saved(h), fx["saved"])
            self.assertEqual(saved(h)["paused"], cmd == "pause")

    def test_stop_ends_the_feed_and_forgets_its_pid(self):
        h = home()
        s = self.sleeper()
        (h / "feed.pid").write_text(str(s.pid))
        self.assertEqual(self.rust(["stop"], h), (0, "feed stopped\n"))
        s.wait(10)
        self.assertFalse((h / "feed.pid").exists())

    def test_stop_when_nothing_runs(self):
        h = home()
        (h / "feed.pid").write_text("999999")
        self.assertEqual(self.rust(["stop"], h), (0, "feed was not running\n"))

    def test_start_says_so_when_it_is_already_running(self):
        h = home({"port": 47898})
        s = self.sleeper()
        (h / "feed.pid").write_text(str(s.pid))
        self.assertEqual(self.rust(["start"], h), (0, f"feed already running (pid {s.pid}) on 127.0.0.1:47898\n"))

    def test_start_refuses_a_port_in_use(self):
        with socket.socket() as srv:
            srv.bind(("127.0.0.1", 0))
            srv.listen(16)
            port = srv.getsockname()[1]
            code, out = self.rust(["start"], home({"port": port}))
        self.assertEqual(code, 1)
        self.assertIn(f"port {port} is in use by another program", out)

    def status(self, h):
        code, out = self.rust(["status"], h)
        lines = out.splitlines()
        self.assertTrue(lines[0].startswith("glitchwall "))   # the version line is the exe's own
        return code, [l.replace(str(h), "H") for l in lines[1:]]

    def test_status_stopped(self):
        fx = FIXTURES["status_stopped"]
        self.assertEqual(self.status(home(fx["settings"])), (fx["code"], fx["lines"]))
        self.assertIn("  feed        stopped (127.0.0.1:47897)", fx["lines"])
        self.assertIn("  autostart   off", fx["lines"])

    def test_status_running_with_autostart_and_a_refused_request(self):
        fx = FIXTURES["status_running"]
        key = self.winreg.CreateKey(self.winreg.HKEY_CURRENT_USER, rf"{self.root}\{RUN_PATH}")
        self.winreg.SetValueEx(key, "glitchwall", 0, self.winreg.REG_SZ, r'"C:\x y\glitchwall.exe" run --which all')
        key.Close()
        h = home(fx["settings"])
        s = self.sleeper()
        (h / "feed.pid").write_text(str(s.pid))
        (h / "last-refused.txt").write_text("GET /x: bad key\n", encoding="utf-8")
        code, lines = self.status(h)
        self.assertEqual((code, lines), (fx["code"], [l.replace("{pid}", str(s.pid)) for l in fx["lines"]]))
        self.assertIn(f"  feed        running, pid {s.pid} (127.0.0.1:47833)", lines)
        self.assertIn(r'  autostart   "C:\x y\glitchwall.exe" run --which all', lines)
        self.assertIn("  reads       no agent (live mode shows nothing)", lines)


if __name__ == "__main__":
    unittest.main()
