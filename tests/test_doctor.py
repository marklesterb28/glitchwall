"""`glitchwall doctor` prints the checks (Windows build, .NET Framework, the WebView2 runtime, Claude Code's logs) and
`glitchwall demo` refuses a port in use. Read-only: the checks only read the registry and look for the Claude logs
folder. Needs GW_FEED_EXE."""
import json
import os
import socket
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

EXE = os.environ.get("GW_FEED_EXE")
WALLPAPER = Path(__file__).resolve().parent.parent / "wallpaper"


@unittest.skipUnless(EXE and sys.platform == "win32", "set GW_FEED_EXE to the glitchwall exe")
class TestDoctor(unittest.TestCase):
    def run_exe(self, args, settings=None, env=None):
        h = Path(tempfile.mkdtemp(prefix="gw-doctor-"))
        if settings:
            (h / "settings.json").write_text(json.dumps(settings), encoding="utf-8")
        p = subprocess.run([EXE, *args, "--wallpaper", str(WALLPAPER)], capture_output=True, timeout=60,
                           env={**os.environ, **(env or {}), "GLITCHWALL_HOME": str(h)})
        return p.returncode, p.stdout.decode("utf-8").splitlines()

    def test_doctor_live(self):
        _, lines = self.run_exe(["doctor"])
        self.assertEqual(lines[0], "checking what glitchwall needs:")
        self.assertTrue(any(l.startswith("  ok  WebView2 runtime: ") for l in lines))
        self.assertTrue(any(l.startswith("  ok  Windows:") for l in lines))
        self.assertFalse(any("Python" in l or "pywebview" in l for l in lines))

    def test_doctor_no_claude_logs(self):
        empty = tempfile.mkdtemp(prefix="gw-noclaude-")
        _, lines = self.run_exe(["doctor"], env={"CLAUDE_CONFIG_DIR": empty})
        self.assertTrue(any(l.startswith("  --  Claude Code logs: not found") for l in lines))

    def test_doctor_ambient_skips_the_logs(self):
        _, lines = self.run_exe(["doctor"], {"mode": "ambient"})
        self.assertFalse(any("Claude Code logs" in l for l in lines))

    def test_demo_port_in_use(self):
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            s.listen()
            port = str(s.getsockname()[1])
            self.assertEqual(self.run_exe(["demo", "--port", port]), (1, [f"port {port} is in use; try --port N"]))


if __name__ == "__main__":
    unittest.main()
