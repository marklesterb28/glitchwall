"""Piece 5e: `glitchwall-render settings` opens the settings window with the right title and size and loads the page
from the feed with the key. Runs on a throwaway GLITCHWALL_HOME and port (a feed with no wallpaper windows), and
closes the window itself. Needs GW_FEED_EXE and WebView2Loader.dll beside it. Also: cli.settings_exe picks the Rust
window only when the exe is new enough and the loader is there.

The window is looked at in its own process only: found by its owner's pid, drawn into a bitmap with PrintWindow
(never a screen capture), closed with WM_CLOSE. A test run from a background shell can't take the focus; none is needed."""
import ctypes
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from ctypes import wintypes
from pathlib import Path
from unittest import mock

EXE = os.environ.get("GW_FEED_EXE")
WALLPAPER = Path(__file__).resolve().parent.parent / "src" / "glitchwall" / "wallpaper"
WIN = sys.platform == "win32"
TITLE = "glitchwall settings"


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def windows_of(pid: int) -> list[int]:
    u32 = ctypes.windll.user32
    found: list[int] = []
    proc = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    def each(h, _):
        p = wintypes.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and u32.IsWindowVisible(h):
            n = u32.GetWindowTextLengthW(h)
            b = ctypes.create_unicode_buffer(n + 1)
            u32.GetWindowTextW(h, b, n + 1)
            if b.value == TITLE:
                found.append(h)
        return True
    u32.EnumWindows(proc(each), 0)
    return found


def painted(hwnd: int, w: int, h: int) -> int:
    """How many pixels of the window (drawn into memory with PrintWindow) are not the window's #010401 background."""
    u32, g32 = ctypes.windll.user32, ctypes.windll.gdi32
    u32.GetDC.restype, u32.GetDC.argtypes = wintypes.HDC, [wintypes.HWND]
    u32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
    u32.PrintWindow.argtypes = [wintypes.HWND, wintypes.HDC, wintypes.UINT]
    g32.CreateCompatibleDC.restype, g32.CreateCompatibleDC.argtypes = wintypes.HDC, [wintypes.HDC]
    g32.CreateCompatibleBitmap.restype, g32.CreateCompatibleBitmap.argtypes = wintypes.HBITMAP, [wintypes.HDC, ctypes.c_int, ctypes.c_int]
    g32.SelectObject.argtypes = [wintypes.HDC, wintypes.HGDIOBJ]
    g32.GetDIBits.argtypes = [wintypes.HDC, wintypes.HBITMAP, wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT]
    g32.DeleteObject.argtypes = [wintypes.HGDIOBJ]
    g32.DeleteDC.argtypes = [wintypes.HDC]
    dc = u32.GetDC(hwnd)
    mem = g32.CreateCompatibleDC(dc)
    bmp = g32.CreateCompatibleBitmap(dc, w, h)
    g32.SelectObject(mem, bmp)
    u32.PrintWindow(hwnd, mem, 3)   # PW_CLIENTONLY | PW_RENDERFULLCONTENT: the page, not the title bar
    class BIH(ctypes.Structure):
        _fields_ = [("size", wintypes.DWORD), ("w", wintypes.LONG), ("h", wintypes.LONG), ("planes", wintypes.WORD),
                    ("bits", wintypes.WORD), ("comp", wintypes.DWORD), ("img", wintypes.DWORD), ("x", wintypes.LONG),
                    ("y", wintypes.LONG), ("used", wintypes.DWORD), ("imp", wintypes.DWORD)]
    bi = BIH(ctypes.sizeof(BIH), w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    buf = (ctypes.c_ubyte * (w * h * 4))()
    g32.GetDIBits(mem, bmp, 0, h, buf, ctypes.byref(bi), 0)
    g32.DeleteObject(bmp)
    g32.DeleteDC(mem)
    u32.ReleaseDC(hwnd, dc)
    px = bytes(buf)
    return sum(1 for i in range(0, len(px), 4 * 7) if px[i:i + 3] != b"\x01\x04\x01")   # BGR; every 7th pixel


def expected_size(hwnd: int) -> tuple[int, int]:
    """settingswin.Settings.open's rule for the screen the window is on: 560x1050 logical px, shrunk in proportion
    when the screen's work area is shorter than that plus 40, times the screen's scale."""
    u32 = ctypes.windll.user32
    class MI(ctypes.Structure):
        _fields_ = [("size", wintypes.DWORD), ("mon", wintypes.RECT), ("work", wintypes.RECT), ("flags", wintypes.DWORD)]
    m = u32.MonitorFromWindow(hwnd, 2)
    mi = MI(ctypes.sizeof(MI))
    u32.GetMonitorInfoW(m, ctypes.byref(mi))
    dx, dy = wintypes.UINT(), wintypes.UINT()
    ctypes.windll.shcore.GetDpiForMonitor(m, 0, ctypes.byref(dx), ctypes.byref(dy))
    scale = dx.value / 96
    k = min(1.0, ((mi.work.bottom - mi.work.top) / scale - 40) / 1050)
    return round(int(560 * k) * scale), round(int(1050 * k) * scale)


@unittest.skipUnless(EXE and WIN and (Path(EXE).parent / "WebView2Loader.dll").is_file(),
                     "set GW_FEED_EXE to the glitchwall-render exe, with WebView2Loader.dll beside it")
class TestSettingsWindow(unittest.TestCase):
    def test_opens_titled_and_sized_and_loads_the_page_with_the_key(self):
        if ctypes.windll.user32.FindWindowW(None, TITLE):   # one settings window at a time: it would just come forward
            self.skipTest("a glitchwall settings window is already open")
        home = Path(tempfile.mkdtemp(prefix="gw-settingswin-"))
        port = free_port()
        key = "k" * 43
        (home / "key").write_text(key, encoding="utf-8")
        (home / "settings.json").write_text(json.dumps({"port": port}), encoding="utf-8")
        env = {**os.environ, "GLITCHWALL_HOME": str(home)}
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        feed = subprocess.Popen([EXE, "feed", "--port", str(port), "--wallpaper", str(WALLPAPER)], env=env,
                                creationflags=flags, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        # a real feed (`run`) notes its pid here; the window trusts only the process listed in it
        (home / "feed.pid").write_text(str(feed.pid), encoding="utf-8")
        win = None
        try:
            for _ in range(50):
                if feed.poll() is not None:
                    self.fail("the feed did not start")
                with socket.socket() as s:
                    s.settimeout(0.2)
                    if s.connect_ex(("127.0.0.1", port)) == 0:
                        break
                time.sleep(0.1)
            win = subprocess.Popen([EXE, "settings", "--wallpaper", str(WALLPAPER)], env=env, creationflags=flags,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            hwnd = None
            for _ in range(100):
                if win.poll() is not None:
                    self.fail(f"settings ended early: {win.stderr.read().decode(errors='replace')}")
                found = windows_of(win.pid)
                if found:
                    hwnd = found[0]
                    break
                time.sleep(0.1)
            self.assertIsNotNone(hwnd, "no window titled 'glitchwall settings'")
            ctypes.windll.user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))   # real pixels for this thread
            r = wintypes.RECT()
            ctypes.windll.user32.GetWindowRect(hwnd, ctypes.byref(r))
            self.assertEqual((r.right - r.left, r.bottom - r.top), expected_size(hwnd))
            c = wintypes.RECT()
            ctypes.windll.user32.GetClientRect(hwnd, ctypes.byref(c))
            n = 0
            for _ in range(120):   # the page draws once WebView2 has started and loaded it
                n = painted(hwnd, c.right, c.bottom)
                if n > 500:
                    break
                time.sleep(0.25)
            self.assertGreater(n, 500, "the page never drew")
            refused = home / "last-refused.txt"   # a page opened without the right key would have been refused
            self.assertFalse(refused.exists() and refused.read_text(encoding="utf-8").strip(), "the feed refused the page")
            ctypes.windll.user32.PostMessageW(hwnd, 0x0010, 0, 0)   # WM_CLOSE
            self.assertEqual(win.wait(timeout=15), 0)
        finally:
            for p in (win, feed):
                if p is not None and p.poll() is None:
                    p.kill()
                if p is not None:
                    p.wait()


class TestSettingsExe(unittest.TestCase):
    def make(self, protocol: bytes, loader: bool) -> Path:
        d = Path(tempfile.mkdtemp(prefix="gw-exe-"))
        exe = d / "glitchwall-render.exe"
        exe.write_bytes(b"MZ.." + b"glitchwall-feed-protocol:" + protocol + b"\x00")
        if loader:
            (d / "WebView2Loader.dll").write_bytes(b"MZ")
        return exe

    def pick(self, exe: Path, env: dict | None = None):
        from glitchwall import cli, platforms, winhost
        with mock.patch.object(platforms, "WIN", True), mock.patch.object(winhost, "render_exe", return_value=exe), \
                mock.patch.dict(os.environ, env or {}):
            os.environ.pop("GLITCHWALL_PYTHON_SETTINGS", None) if not env else None
            return cli.settings_exe()

    def test_needs_a_new_exe_and_the_loader(self):
        self.assertIsNotNone(self.pick(self.make(b"6", True)))
        self.assertIsNone(self.pick(self.make(b"5", True)))      # an exe from before the window
        self.assertIsNone(self.pick(self.make(b"6", False)))     # WebView2Loader.dll missing: the Python window

    def test_the_python_window_can_be_asked_for(self):
        self.assertIsNone(self.pick(self.make(b"6", True), {"GLITCHWALL_PYTHON_SETTINGS": "1"}))


if __name__ == "__main__":
    unittest.main()
