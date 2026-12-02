//! What the settings window needs from Windows and from the feed, apart from drawing (piece 7g): where the window
//! goes and how big it is, that the feed answering on the port is glitchwall's own (before the feed key is
//! used), starting the feed when it isn't running, the window's icon, and the feedback page. These lived in the
//! WebView2 window (settingswin.rs, removed in 7g); the native window (settingsface.rs) kept using them.
use crate::desk::Rect;
use windows::core::{HSTRING, w};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// the window with its frame, in logical px (the page, about 1000 tall, fits at zoom 1)
pub const WIN_W: f64 = 560.0;
pub const WIN_H: f64 = 1050.0;
/// bring_settings_forward finds the window by this title
#[allow(dead_code)]
pub const TITLE: &str = "glitchwall settings";

/// the one page the window may open outside itself: the feedback forms
pub const FEEDBACK_URL: &str = "https://github.com/marklesterb28/glitchwall/issues/new/choose";

/// every listener on `port` is one of the `ours` processes (rows: local port, owning pid), and there is one
pub fn only_listener(rows: &[(u16, u32)], port: u16, ours: &[u32]) -> bool {
    let mut any = false;
    for &(_, owner) in rows.iter().filter(|r| r.0 == port) {
        if !ours.contains(&owner) { return false; }
        any = true;
    }
    any
}

/// `pid` and the processes it started (the Rust feed's `run` keeps its `host`, which holds the port, as a child)
fn family(pid: u32) -> Vec<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = vec![pid];
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            if e.th32ParentProcessID == pid { out.push(e.th32ProcessID); }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// the machine's TCP listeners as (port, pid), from Windows' own table
fn listeners() -> Vec<(u16, u32)> {
    use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER};
    let mut size = 0u32;
    let mut buf: Vec<u8> = Vec::new();
    for _ in 0..4 {   // the table can grow between the two calls
        let r = unsafe { GetExtendedTcpTable(if buf.is_empty() { None } else { Some(buf.as_mut_ptr().cast()) }, &mut size, false, 2, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if r == 0 {
            let t = buf.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
            let rows = unsafe { std::slice::from_raw_parts((*t).table.as_ptr(), (*t).dwNumEntries as usize) };
            return rows.iter().map(|r| (u16::from_be(r.dwLocalPort as u16), r.dwOwningPid)).collect();
        }
        if r != 122 { break; }   // ERROR_INSUFFICIENT_BUFFER: size now says how much
        buf = vec![0u8; size as usize];
    }
    Vec::new()
}

/// Whether the feed on this port is glitchwall's own: the process in feed.pid (or one it started) is what listens,
/// and nothing else listens there. Without this, any program that grabbed the port would be handed the feed key.
/// (Nothing is sent to find out: the key never goes to a peer that hasn't been identified.)
pub(crate) fn feed_is_ours(port: u16) -> bool {
    crate::cli::running_pid().is_some_and(|pid| only_listener(&listeners(), port, &family(pid)))
}

/// cli.cmd_settings: the feed must answer first; start it (the way it was last started) when it doesn't
pub(crate) fn feed_up(schema: &crate::settings::Schema, port: u16) -> Result<(), String> {
    if crate::cli::port_open(port) {
        if feed_is_ours(port) { return Ok(()); }
        return Err(format!("port {port} answers, but not from glitchwall's own feed (see feed.pid): not opening the settings window, it would hand over the feed key"));
    }
    if crate::cli::running_pid().is_some() {   // a feed that doesn't answer: start it again
        crate::cli::stop();
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if crate::cli::start(schema) != 0 || !crate::cli::port_open(port) || !feed_is_ours(port) {
        return Err(format!("the feed on port {port} does not answer the settings window; run `glitchwall status`"));
    }
    Ok(())
}

pub(crate) fn feedback() {
    unsafe { windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &HSTRING::from(FEEDBACK_URL), None, None, SW_SHOWNORMAL); }
}

/// The window's size and place, in real pixels: one fixed size (logical px times the screen's scale); on a screen
/// too short for it the whole window shrinks in proportion rather than changing shape; centred on that screen's
/// work area, all of it on screen. Returns x, y, width, height.
pub fn place(work: Rect, scale: f64) -> (i32, i32, i32, i32) {
    let k = (((work.h as f64) / scale - 40.0) / WIN_H).min(1.0);
    let (ww, wh) = ((WIN_W * k).trunc(), (WIN_H * k).trunc());
    let x = ((work.x as f64) / scale + ((work.w as f64) / scale - ww) / 2.0).trunc();
    let y = ((work.y as f64) / scale + (((work.h as f64) / scale - wh) / 2.0).max(0.0)).trunc();
    ((x * scale).round() as i32, (y * scale).round() as i32, (ww * scale).round() as i32, (wh * scale).round() as i32)
}

/// the work area and scale of the screen under the mouse
pub fn screen_at_cursor() -> (Rect, f64) {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let m = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let r = if GetMonitorInfoW(m, &mut mi).as_bool() { mi.rcWork } else { RECT { left: 0, top: 0, right: 1600, bottom: 900 } };
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }, dx.max(1) as f64 / 96.0)
    }
}

/// the window's icon, big and small, from glitchwall.ico beside the wallpaper
pub fn set_icon(hwnd: HWND, ico: &std::path::Path) {
    unsafe {
        for (which, cx, cy) in [(ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)] {
            if let Ok(i) = LoadImageW(None, &HSTRING::from(ico.as_os_str()), IMAGE_ICON, GetSystemMetrics(cx), GetSystemMetrics(cy), LR_LOADFROMFILE) {
                SendMessageW(hwnd, WM_SETICON, WPARAM(which as usize), LPARAM(i.0 as isize));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the placement arithmetic, done by hand for the same inputs (it matches the Python window's)
    fn py_place(x0: i32, y0: i32, x1: i32, y1: i32, scale: f64) -> (i32, i32, i32, i32) {
        let k = (((y1 - y0) as f64 / scale - 40.0) / WIN_H).min(1.0);
        let (ww, wh) = ((WIN_W * k) as i32, (WIN_H * k) as i32);
        let x = (x0 as f64 / scale + ((x1 - x0) as f64 / scale - ww as f64) / 2.0) as i32;
        let y = (y0 as f64 / scale + (((y1 - y0) as f64 / scale - wh as f64) / 2.0).max(0.0)) as i32;
        ((x as f64 * scale).round() as i32, (y as f64 * scale).round() as i32, (ww as f64 * scale).round() as i32, (wh as f64 * scale).round() as i32)
    }

    #[test]
    fn only_our_own_process_may_listen_on_the_feeds_port() {
        let ours = [4242, 4243];   // the feed process and its host
        assert!(only_listener(&[(47833, 4243)], 47833, &ours));
        assert!(only_listener(&[(80, 7), (47833, 4242), (47833, 4243), (9, 1)], 47833, &ours));   // both stacks, ours
        assert!(!only_listener(&[(47833, 999)], 47833, &ours));                                  // someone else holds it
        assert!(!only_listener(&[(47833, 4242), (47833, 999)], 47833, &ours));                   // a squatter beside us
        assert!(!only_listener(&[(80, 4242)], 47833, &ours));                                    // nobody listens there
        assert!(!only_listener(&[], 47833, &ours));
    }

    #[test]
    fn the_listener_table_and_family_see_real_processes() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let me = std::process::id();
        assert!(only_listener(&listeners(), port, &family(me)));
        assert!(!only_listener(&listeners(), port, &[me + 1]));
        // a child is part of its parent's family
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 3 127.0.0.1 >nul"]).spawn().unwrap();
        assert!(family(me).contains(&child.id()));
        let _ = child.kill();
    }

    #[test]
    fn full_size_on_a_tall_screen_centred() {
        let work = Rect { x: 0, y: 0, w: 2560, h: 1400 };
        assert_eq!(place(work, 1.0), (1000, 175, 560, 1050));
        assert_eq!(place(work, 1.0), py_place(0, 0, 2560, 1400, 1.0));
    }

    #[test]
    fn shrinks_in_proportion_on_a_short_screen() {
        let (x, y, w, h) = place(Rect { x: 0, y: 0, w: 1920, h: 1040 }, 1.0);   // 1080p minus the taskbar
        assert_eq!((w, h), (533, 1000));   // k = (1040 - 40) / 1050
        assert!(y >= 0 && y + h <= 1040 && x + w <= 1920);
        assert!(((w as f64 / h as f64) - WIN_W / WIN_H).abs() < 0.01);
    }

    #[test]
    fn scaled_and_second_screen_match_python() {
        for (x0, y0, x1, y1, s) in [(0, 0, 3840, 2100, 1.5), (-1920, 0, 0, 1040, 1.0), (2560, -200, 5120, 1240, 1.25), (0, 0, 3840, 2160, 2.0)] {
            assert_eq!(place(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, s), py_place(x0, y0, x1, y1, s), "{x0},{y0} {s}");
            let (x, y, w, h) = place(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, s);
            assert!(x >= x0 && y >= y0 && x + w <= x1 + 1 && y + h <= y1 + 1, "on screen: {x0},{y0} {s}");
        }
    }
}
