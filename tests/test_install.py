"""`glitchwall install|uninstall`, run as the exe with --no-start. Nothing real is touched: it gets its own
GLITCHWALL_HOME, its own APPDATA (the Start menu shortcut) and its own throwaway HKCU key (GLITCHWALL_REG_ROOT),
deleted afterwards. Needs GW_FEED_EXE."""
import ctypes
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

EXE = os.environ.get("GW_FEED_EXE")
WALLPAPER = Path(__file__).resolve().parent.parent / "wallpaper"
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
MENU_KEY = r"Software\Classes\DesktopBackground\Shell\glitchwall"
ARGS = ["install", "--port", "47901", "--commands-only", "--mode", "ambient", "--screens", "primary"]


def reg_value(root: str, sub: str, name: str):
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, rf"{root}\{sub}") as k:
            return winreg.QueryValueEx(k, name)[0]
    except FileNotFoundError:
        return None


def lnk(path: Path) -> dict:
    ps = (f"$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{path}');"
          "@{t=$s.TargetPath;a=$s.Arguments;d=$s.Description;w=$s.WorkingDirectory;i=$s.IconLocation} | ConvertTo-Json")
    return json.loads(subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", ps],
                                     capture_output=True, text=True, timeout=60).stdout)


@unittest.skipUnless(EXE and sys.platform == "win32", "set GW_FEED_EXE to the glitchwall exe")
class TestInstall(unittest.TestCase):
    def setUp(self):
        t = Path(tempfile.mkdtemp(prefix="gw-install-"))
        self.env = {"GLITCHWALL_HOME": str(t / "home"), "APPDATA": str(t / "appdata"),
                    "GLITCHWALL_REG_ROOT": rf"Software\glitchwall-test-{os.getpid()}",
                    "UV_TOOL_DIR": str(t / "uvtools")}   # where an old uv-tool glitchwall would be: nothing, unless a test puts one
        self.home = Path(self.env["GLITCHWALL_HOME"])
        self.addCleanup(lambda: ctypes.windll.advapi32.RegDeleteTreeW(ctypes.c_void_p(0x80000001), self.env["GLITCHWALL_REG_ROOT"]))

    def rust(self, args, exe=None):
        extra = ["--no-start"] if args[0] == "install" else []
        p = subprocess.run([exe or EXE, *args, *extra, "--wallpaper", str(WALLPAPER)], capture_output=True, timeout=60,
                           env={**os.environ, **self.env})
        out = p.stdout.decode("utf-8").replace(str(self.home), "<HOME>")
        if args[0] == "install":   # the prerequisite check (test_doctor.py) prints indented lines in between
            self.assertIn("checking what glitchwall needs:\n", out)
            out = "".join(l for l in out.splitlines(True) if not (l.startswith("  ") or l.startswith("checking what")))
        return p.returncode, out

    def test_install_then_uninstall(self):
        rc, ro = self.rust(ARGS)
        self.assertEqual(rc, 0, ro)
        self.assertNotIn("installed with uv", ro)
        bin_exe, bin_wp = self.home / "bin" / "glitchwall.exe", self.home / "bin" / "wallpaper"
        dll = ["copied WebView2Loader.dll to <HOME>\\bin"] if (Path(EXE).parent / "WebView2Loader.dll").is_file() else []
        self.assertEqual(ro.splitlines()[:5], [
            "mode: ambient (made-up but realistic coding sessions; reads nothing, no agent needed)",
            "state dir: <HOME>",
            f"autostart: HKCU\\{RUN}\\glitchwall",
            "Start menu: glitchwall settings",
            "desktop right-click menu: glitchwall settings"])
        self.assertEqual(ro.splitlines()[5:], ["copied glitchwall.exe to <HOME>\\bin", *dll, "copied wallpaper to <HOME>\\bin"])
        s = json.loads((self.home / "settings.json").read_text(encoding="utf-8"))
        self.assertEqual((s["port"], s["commands_only"], s["mode"], s["screens"]), (47901, True, "ambient", "primary"))
        self.assertNotIn("renderer", s)
        self.assertGreaterEqual(len((self.home / "key").read_text(encoding="utf-8").strip()), 32)
        self.assertTrue(bin_exe.is_file() and (bin_wp / "looks.js").is_file())

        # autostart runs the installed exe's own `run`
        root = self.env["GLITCHWALL_REG_ROOT"]
        self.assertEqual(reg_value(root, RUN, "glitchwall"), subprocess.list2cmdline(
            [str(bin_exe), "run", "--which", "primary", "--wallpaper", str(bin_wp)]))
        # the desktop right-click entry and the Start menu shortcut open the installed exe's `settings`
        self.assertEqual(reg_value(root, MENU_KEY, ""), "glitchwall settings")
        self.assertEqual(reg_value(root, MENU_KEY + r"\command", ""), subprocess.list2cmdline([str(bin_exe), "settings"]))
        link = Path(self.env["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/glitchwall settings.lnk"
        got = lnk(link)
        self.assertEqual((got["t"], got["a"], got["d"]), (str(bin_exe), "settings", "glitchwall settings"))

        rc, ro = self.rust(["uninstall"])
        self.assertEqual(rc, 0)
        lines = ro.splitlines()
        self.assertEqual(lines[0:3], ["removed autostart entry", "removed the Start menu shortcut",
                                      "removed glitchwall settings from the desktop right-click menu"])
        self.assertEqual(lines[3:], ["deleted <HOME> (key, settings, logs, programs)", "Your agents' logs were never modified."])
        self.assertIsNone(reg_value(root, RUN, "glitchwall"))
        self.assertIsNone(reg_value(root, MENU_KEY, "MUIVerb"))
        self.assertFalse(link.exists() or self.home.exists())

    def test_install_from_an_unzipped_folder_replaces_an_older_copy(self):
        """The zip's three things (exe, loader DLL, wallpaper folder) are copied into <HOME>\\bin over an older
        install, and the 0.5.x name of the exe is removed."""
        unz = Path(tempfile.mkdtemp(prefix="gw-unzipped-"))
        shutil.copy2(EXE, unz / "glitchwall.exe")
        (unz / "WebView2Loader.dll").write_bytes(b"fake loader")
        shutil.copytree(WALLPAPER, unz / "wallpaper")
        (self.home / "bin" / "wallpaper").mkdir(parents=True)
        (self.home / "bin" / "glitchwall.exe").write_bytes(b"old")
        (self.home / "bin" / "glitchwall-render.exe").write_bytes(b"older")
        (self.home / "bin" / "wallpaper" / "stale.js").write_text("x")
        rc, out = self.rust(ARGS, exe=str(unz / "glitchwall.exe"))
        self.assertEqual(rc, 0, out)
        b = self.home / "bin"
        self.assertEqual((b / "glitchwall.exe").read_bytes(), (unz / "glitchwall.exe").read_bytes())
        self.assertEqual((b / "WebView2Loader.dll").read_bytes(), b"fake loader")
        self.assertTrue((b / "wallpaper" / "looks.js").is_file())
        self.assertFalse((b / "glitchwall-render.exe").exists() or (b / "wallpaper" / "stale.js").exists())
        self.assertIn("copied WebView2Loader.dll", out)
        self.assertIn("glitchwall.exe", reg_value(self.env["GLITCHWALL_REG_ROOT"], RUN, "glitchwall"))
        shutil.rmtree(unz, ignore_errors=True)

    def test_install_points_at_an_old_uv_install_and_leaves_it_alone(self):
        old = Path(self.env["UV_TOOL_DIR"]) / "glitchwall"
        old.mkdir(parents=True)
        (old / "keep.txt").write_text("x")
        rc, out = self.rust(ARGS)
        self.assertEqual(rc, 0, out)
        notice = [l for l in out.splitlines() if "installed with uv" in l]
        self.assertEqual(len(notice), 1)
        self.assertIn("uv tool uninstall glitchwall", notice[0])
        self.assertTrue((old / "keep.txt").is_file())
        rc, out = self.rust(["uninstall"])
        self.assertTrue((old / "keep.txt").is_file())   # uninstall leaves it too

    def test_uninstall_with_nothing_there(self):
        self.assertEqual(self.rust(["uninstall"]), (0, "nothing to remove\nYour agents' logs were never modified.\n"))

    def test_no_autostart(self):
        rc, ro = self.rust([*ARGS, "--no-autostart"])
        self.assertEqual(rc, 0, ro)
        self.assertEqual(ro.splitlines()[2], "autostart: skipped (--no-autostart)")
        self.assertIsNone(reg_value(self.env["GLITCHWALL_REG_ROOT"], RUN, "glitchwall"))


if __name__ == "__main__":
    unittest.main()
