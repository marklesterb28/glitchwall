"""`glitchwall feed`, `host` and `run`: the feed alone, the feed and the windows in one process, and the supervisor
that keeps `host` going. Ending with a parent, restarts, giving up. Needs GW_FEED_EXE."""
import http.client
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

KEY = "k" * 43
WALLPAPER = Path(__file__).resolve().parent.parent / "wallpaper"
EXE = os.environ.get("GW_FEED_EXE")


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def children(pid):
    out = subprocess.run(["powershell", "-NoProfile", "-Command",
                          f"(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}').ProcessId"],
                         capture_output=True, text=True, timeout=30).stdout
    return [int(x) for x in out.split()]


class Base(unittest.TestCase):
    def setUp(self):
        self.home = Path(tempfile.mkdtemp(prefix="gw-host-"))
        (self.home / "key").write_text(KEY, encoding="utf-8")
        self.env = {**os.environ, "GLITCHWALL_HOME": str(self.home)}
        self.port = free_port()

    def fetch(self):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        c.request("GET", f"/feed?key={KEY}", headers={"Host": f"127.0.0.1:{self.port}"})
        d = json.loads(c.getresponse().read())
        c.close()
        return d

    def up(self):
        for _ in range(80):
            try:
                return self.fetch()
            except OSError:
                time.sleep(0.1)
        self.fail("it never answered")


@unittest.skipUnless(EXE and sys.platform == "win32", "set GW_FEED_EXE to the glitchwall exe")
class TestFeedAndHost(Base):
    def test_feed_ends_with_its_parent(self):
        parent = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(30)"])
        child = subprocess.Popen([EXE, "feed", "--port", str(self.port), "--parent", str(parent.pid), "--wallpaper", str(WALLPAPER)],
                                 env=self.env)
        try:
            self.assertEqual(self.up()["mode"], "live")
            self.assertIsNone(child.poll())
            parent.kill()
            child.wait(6)   # it looks every 2 s
        finally:
            parent.kill()
            child.kill()

    def test_host_serves_and_ends_with_its_parent(self):
        """`host`: the feed and the windows in one process, no children. --peek: a small window, not the desktop, and
        no hot corner or tray icon."""
        parent = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(30)"])
        child = subprocess.Popen([EXE, "host", "--port", str(self.port), "--parent", str(parent.pid), "--peek",
                                  "--wallpaper", str(WALLPAPER)], env=self.env)
        try:
            self.assertEqual(self.up()["mode"], "live")
            c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
            c.request("GET", "/feed?key=wrong", headers={"Host": f"127.0.0.1:{self.port}"})
            self.assertEqual(c.getresponse().status, 403)
            c.close()
            self.assertIsNone(child.poll())
            parent.kill()
            child.wait(6)   # it looks every 2 s
        finally:
            parent.kill()
            child.kill()


@unittest.skipUnless(EXE and sys.platform == "win32", "set GW_FEED_EXE to the glitchwall exe")
class TestRunKeepsHostGoing(Base):
    def test_notes_its_pid_restarts_host_and_ends_it(self):
        sup = subprocess.Popen([EXE, "run", "--port", str(self.port), "--peek", "--wallpaper", str(WALLPAPER)], env=self.env)
        try:
            self.assertEqual(self.up()["mode"], "live")
            self.assertEqual((self.home / "feed.pid").read_text().strip(), str(sup.pid))   # where stop and status look
            first = children(sup.pid)
            self.assertEqual(len(first), 1)
            subprocess.run(["taskkill", "/F", "/PID", str(first[0])], capture_output=True)   # it crashes: started again
            time.sleep(1)
            self.up()
            again = children(sup.pid)
            self.assertEqual(len(again), 1)
            self.assertNotEqual(again, first)
            sup.kill()   # glitchwall stop: the host goes with it (it looks every 2 s)
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline and subprocess.run(["tasklist", "/FI", f"PID eq {again[0]}", "/NH"],
                                                                  capture_output=True, text=True).stdout.count("glitchwall"):
                time.sleep(0.5)
            self.assertLess(time.monotonic(), deadline)
        finally:
            sup.kill()

    def test_gives_up_when_host_cannot_run(self):
        taken = socket.socket()
        taken.bind(("127.0.0.1", self.port))   # bound, not listening: host can't have the port and exits
        try:
            sup = subprocess.Popen([EXE, "run", "--port", str(self.port), "--peek", "--wallpaper", str(WALLPAPER)], env=self.env)
            self.assertEqual(sup.wait(30), 1)   # three starts within a minute, then it ends
            self.assertFalse((self.home / "feed.pid").exists())   # and forgets its pid
            self.assertIn("host kept ending", (self.home / "render.log").read_text(encoding="utf-8"))
        finally:
            taken.close()


if __name__ == "__main__":
    unittest.main()
