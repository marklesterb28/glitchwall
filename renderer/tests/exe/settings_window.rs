//! Piece 5e: `glitchwall settings` opens the settings window with the right title and size and loads from the feed
//! with the key. Runs on a throwaway GLITCHWALL_HOME and port (a feed with no wallpaper windows), and closes the
//! window itself. The window is looked at in its own process only: found by its owner's pid, drawn into a bitmap
//! with PrintWindow (never a screen capture), closed with WM_CLOSE. A test run from a background shell can't take
//! the focus; none is needed.

use crate::common::*;
use serde_json::json;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const TITLE: &str = "glitchwall settings";

struct Search { pid: u32, found: Vec<HWND> }

unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
    unsafe {
        let s = &mut *(lp.0 as *mut Search);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, Some(&mut p));
        if p == s.pid && IsWindowVisible(h).as_bool() {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(h, &mut buf);
            if String::from_utf16_lossy(&buf[..n as usize]) == TITLE { s.found.push(h); }
        }
        TRUE
    }
}

fn windows_of(pid: u32) -> Vec<HWND> {
    let mut s = Search { pid, found: Vec::new() };
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut Search as isize)); }
    s.found
}

/// how many pixels of the window (drawn into memory with PrintWindow) are not the window's #010401 background;
/// every 7th pixel is looked at
fn painted(hwnd: HWND, w: i32, h: i32) -> usize {
    unsafe {
        let dc = GetDC(hwnd);
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, w, h);
        let old = SelectObject(mem, bmp);
        // PW_CLIENTONLY | PW_RENDERFULLCONTENT: the inside, not the title bar
        let _ = windows::Win32::Storage::Xps::PrintWindow(hwnd, mem, windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(3));
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1,
                                          biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut bi, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        ReleaseDC(hwnd, dc);
        px.chunks(4 * 7).filter(|c| c.len() >= 3 && c[..3] != [1, 4, 1]).count()   // BGR
    }
}

/// the window's rule for the screen it is on: 560x1050 logical px, shrunk in proportion when the screen's work
/// area is shorter than that plus 40, times the screen's scale
fn expected_size(hwnd: HWND) -> (i32, i32) {
    unsafe {
        let m = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        let (mut dx, mut dy) = (0u32, 0u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let scale = dx as f64 / 96.0;
        let k = (((mi.rcWork.bottom - mi.rcWork.top) as f64 / scale - 40.0) / 1050.0).min(1.0);
        let round = |v: f64| v.round_ties_even() as i32;   // Python's round()
        (round((560.0 * k).trunc() * scale), round((1050.0 * k).trunc() * scale))
    }
}

#[test]
fn opens_titled_and_sized_and_loads_with_the_key() {
    if unsafe { FindWindowW(None, w!("glitchwall settings")) }.is_ok_and(|h| !h.is_invalid()) {
        eprintln!("skipped: a glitchwall settings window is already open (one at a time: it would just come forward)");
        return;
    }
    let home = home("gw-settingswin-", None);
    let port = free_port();
    std::fs::write(home.join("settings.json"), json!({"port": port}).to_string()).unwrap();
    let hs = s(&home);
    let mut feed = spawn(&["feed", "--port", &port.to_string()], &[("GLITCHWALL_HOME", &hs)]);
    // a real feed (`run`) notes its pid here; the window trusts only the process listed in it
    std::fs::write(home.join("feed.pid"), feed.pid().to_string()).unwrap();
    for _ in 0..50 {
        assert!(feed.alive(), "the feed did not start");
        if std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(200)).is_ok() { break; }
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut win = spawn(&["settings"], &[("GLITCHWALL_HOME", &hs)]);
    let mut hwnd = None;
    for _ in 0..100 {
        assert!(win.alive(), "settings ended early");
        if let Some(&h) = windows_of(win.pid()).first() { hwnd = Some(h); break; }
        std::thread::sleep(Duration::from_millis(100));
    }
    let hwnd = hwnd.expect("no window titled 'glitchwall settings'");
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }   // real pixels for this thread
    let (mut r, mut c) = (RECT::default(), RECT::default());
    unsafe { let _ = GetWindowRect(hwnd, &mut r); let _ = GetClientRect(hwnd, &mut c); }
    assert_eq!((r.right - r.left, r.bottom - r.top), expected_size(hwnd));
    let mut n = 0;
    for _ in 0..120 {   // the window draws once its first frame is up
        n = painted(hwnd, c.right, c.bottom);
        if n > 500 { break; }
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(n > 500, "the window never drew");
    let refused = std::fs::read_to_string(home.join("last-refused.txt")).unwrap_or_default();   // a wrong key would have been refused
    assert!(refused.trim().is_empty(), "the feed refused the window: {refused}");
    unsafe { let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)); }
    assert_eq!(win.wait(15.0), Some(0));
    feed.kill();
}
