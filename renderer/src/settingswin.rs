//! `glitchwall settings` (piece 5, the settings window in Rust): settings.html from the running feed in
//! WebView2, through the webview2-com crate. 5a was the spike; 5b gives it settingswin.py's window rules (size,
//! place, title, icon, taskbar button, private profile, one at a time, the feed started first). Not yet: the
//! page's fade/keep/feedback calls, docking, switching glitchwall over to it (5c-5e).
//! WebView2Loader.dll (Microsoft's, beside the exe) is loaded only here, when the window opens: under the GNU
//! toolchain the loader can only be linked as that DLL, and a load-time link would stop the whole exe (the
//! wallpaper too) from starting where it is missing.
use crate::desk::Rect;
use crate::server::state_dir;
use std::cell::RefCell;
use std::sync::mpsc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::CreateCoreWebView2EnvironmentCompletedHandler;
use webview2_com::CreateCoreWebView2ControllerCompletedHandler;
use windows::core::{HSTRING, Interface, PCWSTR, w};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::WindowsAndMessaging::*;

type CreateEnv = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut core::ffi::c_void, *mut core::ffi::c_void) -> windows::core::HRESULT;

/// the window with its frame, in logical px (the page, about 1000 tall, fits at zoom 1): settingswin.WIN_W/WIN_H
pub const WIN_W: f64 = 560.0;
pub const WIN_H: f64 = 1050.0;
/// bring_settings_forward finds the window by this title
pub const TITLE: &str = "glitchwall settings";

/// the one page the window may open outside itself: the feedback forms (settingswin.FEEDBACK_URL)
pub const FEEDBACK_URL: &str = "https://github.com/marklesterb28/glitchwall/issues/new/choose";

/// posted to the window by the thread that watches the feed's port (5e)
const WM_RELOAD: u32 = WM_APP + 1;

/// Watches the feed's port; when it was gone and answers again (a restart, which gives the page nothing to talk to),
/// asks the window to reload its page. Ends with the process.
fn watch_feed(hwnd: isize, port: u16) {
    std::thread::spawn(move || {
        let mut was_down = false;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let up = crate::cli::port_open(port);
            // only glitchwall's own feed gets the page (and the key in its address) again
            if up && was_down && feed_is_ours(port) { unsafe { let _ = PostMessageW(HWND(hwnd as *mut _), WM_RELOAD, WPARAM(0), LPARAM(0)); } }
            was_down = !up;
        }
    });
}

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
/// and nothing else listens there. Without this, any program that grabbed the port would be handed the page's address
/// with the feed key in it. (Nothing is sent to find out: the key never goes to a peer that hasn't been identified.)
pub(crate) fn feed_is_ours(port: u16) -> bool {
    crate::cli::running_pid().is_some_and(|pid| only_listener(&listeners(), port, &family(pid)))
}

thread_local! {
    static CONTROLLER: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
    static FADE: RefCell<Fade> = const { RefCell::new(Fade { alpha: 1.0, start: 1.0, to: 1.0, step: 0, steps: 0 }) };
    /// the page says: don't slide away now (typing in the label); read by docking (5d)
    static KEEP: RefCell<bool> = const { RefCell::new(false) };
}

// ---------------------------------------------------------------- what the page may ask (5c)
/// settings.html calls window.pywebview.api.fade / keep / feedback; this script supplies that object (only on the
/// feed's own page) and passes each call to the window as a message. settings.html itself doesn't change.
fn bridge(origin: &str) -> String {
    format!(r#"(() => {{
  if (location.origin !== {origin:?}) return;
  const post = m => {{ try {{ window.chrome.webview.postMessage(JSON.stringify(m)); }} catch {{}} return Promise.resolve(true); }};
  window.pywebview = {{ api: {{
    fade: (to, ms) => post({{ call: 'fade', to: Number(to), ms: ms === undefined ? 260 : Number(ms) }}),
    keep: on => post({{ call: 'keep', on: !!on }}),
    feedback: () => post({{ call: 'feedback' }}),
  }} }};
}})();"#)
}

/// a call from the page, checked: anything else is refused
#[derive(Debug, PartialEq)]
pub enum Call { Fade { to: f64, ms: u32 }, Keep(bool), Feedback }

pub fn call(msg: &str) -> Option<Call> {
    let j = crate::json::Json::parse(msg).ok()?;
    match j.get("call").str()? {
        "fade" => {
            let to = j.get("to").num().filter(|t| t.is_finite())?.clamp(0.0, 1.0);
            let ms = j.get("ms").num().filter(|m| m.is_finite())?.clamp(0.0, 5000.0) as u32;
            Some(Call::Fade { to, ms })
        }
        "keep" => match j.get("on") { crate::json::Json::Bool(b) => Some(Call::Keep(*b)), _ => None },
        "feedback" => Some(Call::Feedback),
        _ => None,
    }
}

/// a page address inside the feed's own origin (http://127.0.0.1:PORT): the only place the window may go
pub fn allowed(uri: &str, origin: &str) -> bool {
    uri.strip_prefix(origin).is_some_and(|rest| rest.starts_with('/') || rest.starts_with('#') || rest.starts_with('?'))
}

/// the window fading in steps of 16 ms, a newer fade taking over (settingswin.fade)
struct Fade { alpha: f64, start: f64, to: f64, step: u32, steps: u32 }

const FADE_TIMER: usize = 1;

fn fade(hwnd: HWND, to: f64, ms: u32) {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE};
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if ex & WS_EX_LAYERED.0 as isize == 0 {   // the window can be see-through from now on
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
            let a = FADE.with(|f| f.borrow().alpha);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (a * 255.0) as u8, LWA_ALPHA);
        }
    }
    FADE.with(|f| { let mut f = f.borrow_mut(); f.start = f.alpha; f.to = to; f.step = 0; f.steps = (ms / 16).max(1); });
    fade_step(hwnd);
}

fn fade_step(hwnd: HWND) {
    let (alpha, done) = FADE.with(|f| {
        let mut f = f.borrow_mut();
        f.step += 1;
        f.alpha = f.start + (f.to - f.start) * f.step as f64 / f.steps as f64;
        (f.alpha, f.step >= f.steps)
    });
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (alpha * 255.0) as u8, LWA_ALPHA);
        if done { let _ = KillTimer(hwnd, FADE_TIMER); } else { SetTimer(hwnd, FADE_TIMER, 16, None); }
    }
}

// ---------------------------------------------------------------- docking (5d, settingswin._dock_loop)
/// px from an edge that docks; px left showing; seconds idle before hiding
const DOCK_NEAR: i32 = 28;
const STRIP: i32 = 6;
const IDLE_HIDE: f64 = 3.0;
const DOCK_TIMER: usize = 2;
const SLIDE_TIMER: usize = 3;

/// left, top, right, bottom
pub type R4 = (i32, i32, i32, i32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge { Left, Right, Top }

/// what docking asks the window to do
#[derive(Debug, PartialEq)]
pub enum Act { Dock(i32, i32), Slide(i32, i32, u32), Undock }

/// one look at the window: r as Windows places it, v as you see it (without the invisible resize borders), wa
/// the work area of its screen, down a move by the title bar in progress (the window's own WM_ENTERSIZEMOVE /
/// WM_EXITSIZEMOVE), beyond: another screen past the left, right, top edge
pub struct Seen { pub r: R4, pub v: R4, pub wa: R4, pub down: bool, pub cursor: (i32, i32), pub fg: bool, pub keep: bool, pub alpha: f64, pub beyond: [bool; 3] }

pub struct Dock { edge: Option<Edge>, hidden: bool, last_in: f64, was_down: bool, moved: bool, prev: Option<R4>, was_fg: bool }

impl Dock {
    pub fn new(now: f64) -> Self { Dock { edge: None, hidden: false, last_in: now, was_down: false, moved: false, prev: None, was_fg: false } }

    /// settingswin._dock_loop's body, one pass (every 80 ms)
    pub fn tick(&mut self, s: &Seen, now: f64) -> Vec<Act> {
        let (r, v, wa) = (s.r, s.v, s.wa);
        let pad = (v.0 - r.0, v.1 - r.1);
        let (vw, vh) = (v.2 - v.0, v.3 - v.1);
        let inside = r.0 <= s.cursor.0 && s.cursor.0 < r.2 && r.1 <= s.cursor.1 && s.cursor.1 < r.3;
        let came_forward = s.fg && !self.was_fg;   // alt-tab or the taskbar brought it forward just now
        self.was_fg = s.fg;
        if s.down && self.prev.is_some_and(|p| p != r) { self.moved = true; }   // being dragged
        let mut acts = Vec::new();
        let shown_at = |e: Edge| -> (i32, i32) {
            match e { Edge::Left => (wa.0 - pad.0, r.1), Edge::Right => (wa.2 - vw - pad.0, r.1), Edge::Top => (r.0, wa.1 - pad.1) }
        };
        match self.edge {
            None => if self.was_down && !s.down && self.moved {   // a drag just ended: near an edge?
                let e = if (v.0 - wa.0).abs() < DOCK_NEAR && !s.beyond[0] { Some(Edge::Left) }
                    else if (v.2 - wa.2).abs() < DOCK_NEAR && !s.beyond[1] { Some(Edge::Right) }
                    else if (v.1 - wa.1).abs() < DOCK_NEAR && !s.beyond[2] { Some(Edge::Top) } else { None };
                if let Some(e) = e {
                    self.edge = Some(e);
                    self.last_in = now;
                    let x = shown_at(e).0;
                    let y = if e == Edge::Top { wa.1 - pad.1 } else { r.1.max(wa.1 - pad.1).min(wa.3 - vh - pad.1) };
                    acts.push(Act::Dock(x, y));
                }
            },
            Some(edge) => {
                if inside || s.keep || (came_forward && self.hidden && !s.down) {
                    self.last_in = now;
                    if self.hidden {   // touched the strip: slide back in
                        self.hidden = false;
                        let (x, y) = shown_at(edge);
                        acts.push(Act::Slide(x, y, 140));
                    }
                }
                if !self.hidden && s.down && self.moved {   // dragged away from the edge: undock
                    let flush = match edge { Edge::Left => (v.0 - wa.0).abs() < 3, Edge::Right => (v.2 - wa.2).abs() < 3, Edge::Top => (v.1 - wa.1).abs() < 3 };
                    if !flush { self.edge = None; acts.push(Act::Undock); }
                } else if !self.hidden && !s.down && s.alpha > 0.99 && now - self.last_in > IDLE_HIDE {
                    // (not while faded: a control is being held, maybe with the mouse outside the window)
                    self.hidden = true;   // idle: slide away, a strip stays at the edge
                    let (x, y) = match edge {
                        Edge::Left => (wa.0 - vw - pad.0 + STRIP, r.1),
                        Edge::Right => (wa.2 - STRIP - pad.0, r.1),
                        Edge::Top => (r.0, wa.1 - vh - pad.1 + STRIP),
                    };
                    acts.push(Act::Slide(x, y, 180));
                }
            }
        }
        if !s.down { self.moved = false; }
        self.was_down = s.down;
        self.prev = Some(r);
        acts
    }
}

thread_local! {
    static DOCK: RefCell<Option<(Dock, std::time::Instant)>> = const { RefCell::new(None) };
    static DRAGGING: RefCell<bool> = const { RefCell::new(false) };
    /// a slide in progress: from, to, step, steps (the dock pass waits for it, as the Python loop did)
    static SLIDE: RefCell<Option<Slide>> = const { RefCell::new(None) };
}

/// from, to, step, steps
type Slide = ((i32, i32), (i32, i32), u32, u32);

fn rect(h: HWND) -> R4 {
    let mut r = RECT::default();
    unsafe { let _ = GetWindowRect(h, &mut r); }
    (r.left, r.top, r.right, r.bottom)
}

fn visible_rect(h: HWND) -> R4 {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    let mut r = RECT::default();
    let ok = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32) }.is_ok();
    if ok { (r.left, r.top, r.right, r.bottom) } else { rect(h) }
}

fn screen_beyond(x: i32, y: i32) -> bool {
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};
    !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid()
}

fn dock_pass(h: HWND) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    if SLIDE.with(|s| s.borrow().is_some()) { return; }
    let (r, v) = (rect(h), visible_rect(h));
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi); }
    let wa = (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom);
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }
    let (midy, midx) = ((v.1 + v.3).div_euclid(2), (v.0 + v.2).div_euclid(2));
    let seen = Seen {
        r, v, wa, down: DRAGGING.with(|d| *d.borrow()), cursor: (pt.x, pt.y), fg: unsafe { GetForegroundWindow() } == h,
        keep: KEEP.with(|k| *k.borrow()), alpha: FADE.with(|f| f.borrow().alpha),
        beyond: [screen_beyond(wa.0 - 2, midy), screen_beyond(wa.2 + 1, midy), screen_beyond(midx, wa.1 - 2)],
    };
    let acts = DOCK.with(|d| d.borrow_mut().as_mut().map(|(dock, t0)| dock.tick(&seen, t0.elapsed().as_secs_f64())).unwrap_or_default());
    for a in acts {
        unsafe {
            match a {
                Act::Dock(x, y) => { let _ = SetWindowPos(h, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
                Act::Undock => { let _ = SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE); }
                Act::Slide(x, y, ms) => {
                    let from = (rect(h).0, rect(h).1);
                    SLIDE.with(|s| *s.borrow_mut() = Some((from, (x, y), 0, (ms / 16).max(1))));
                    slide_step(h);
                }
            }
        }
    }
}

fn slide_step(h: HWND) {
    let Some((from, to, step, steps)) = SLIDE.with(|s| *s.borrow()) else { return };
    let step = step + 1;
    let at = |a: i32, b: i32| (a as f64 + (b - a) as f64 * step as f64 / steps as f64).round() as i32;
    unsafe {
        let _ = SetWindowPos(h, None, at(from.0, to.0), at(from.1, to.1), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if step >= steps { SLIDE.with(|s| *s.borrow_mut() = None); let _ = KillTimer(h, SLIDE_TIMER); }
        else { SLIDE.with(|s| *s.borrow_mut() = Some((from, to, step, steps))); SetTimer(h, SLIDE_TIMER, 16, None); }
    }
}

pub(crate) fn feedback() {
    unsafe { windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &HSTRING::from(FEEDBACK_URL), None, None, SW_SHOWNORMAL); }
}

/// wire the page's calls, and keep the window on the feed's own pages
unsafe fn guard(view: &ICoreWebView2, hwnd: HWND, origin: &str) -> Result<(), String> {
    use webview2_com::{DownloadStartingEventHandler, NavigationStartingEventHandler,
                       NewWindowRequestedEventHandler, PermissionRequestedEventHandler, WebMessageReceivedEventHandler};
    let mut token = Default::default();
    unsafe {
        let o = origin.to_string();
        view.add_WebMessageReceived(&WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut src = windows::core::PWSTR::null();
            args.Source(&mut src)?;
            if !allowed(&webview2_com::take_pwstr(src), &o) { return Ok(()); }
            let mut msg = windows::core::PWSTR::null();
            if args.TryGetWebMessageAsString(&mut msg).is_err() { return Ok(()); }
            match call(&webview2_com::take_pwstr(msg)) {
                Some(Call::Fade { to, ms }) => fade(hwnd, to, ms),
                Some(Call::Keep(on)) => KEEP.with(|k| *k.borrow_mut() = on),
                Some(Call::Feedback) => feedback(),
                None => {}
            }
            Ok(())
        })), &mut token).map_err(|e| e.to_string())?;
        let o = origin.to_string();
        view.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut uri = windows::core::PWSTR::null();
            args.Uri(&mut uri)?;
            if !allowed(&webview2_com::take_pwstr(uri), &o) { args.SetCancel(true)?; }
            Ok(())
        })), &mut token).map_err(|e| e.to_string())?;
        // new windows (target=_blank, window.open) are refused: handled, with no window given
        view.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args { args.SetHandled(true)?; }
            Ok(())
        })), &mut token).map_err(|e| e.to_string())?;
        // frames inside the page stay on the feed's own origin too
        let o = origin.to_string();
        view.add_FrameNavigationStarting(&NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut uri = windows::core::PWSTR::null();
            args.Uri(&mut uri)?;
            if !allowed(&webview2_com::take_pwstr(uri), &o) { args.SetCancel(true)?; }
            Ok(())
        })), &mut token).map_err(|e| e.to_string())?;
        // no downloads, and every permission asked for (camera, location, clipboard...) is denied
        if let Ok(v4) = view.cast::<ICoreWebView2_4>() {
            v4.add_DownloadStarting(&DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args { args.SetCancel(true)?; }
                Ok(())
            })), &mut token).map_err(|e| e.to_string())?;
        }
        view.add_PermissionRequested(&PermissionRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?; }
            Ok(())
        })), &mut token).map_err(|e| e.to_string())?;
        // no developer tools (F12 would show the key in the address) and no right-click menu, as pywebview without debug
        let settings = view.Settings().map_err(|e| e.to_string())?;
        settings.SetAreDevToolsEnabled(false).map_err(|e| e.to_string())?;
        settings.SetAreDefaultContextMenusEnabled(false).map_err(|e| e.to_string())?;
        view.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(bridge(origin)), None).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// settingswin.Settings.open's rule, in real pixels: one fixed size (logical px times the screen's scale); on a
/// screen too short for it the whole window shrinks in proportion rather than changing shape; centred on that
/// screen's work area, all of it on screen. Returns x, y, width, height.
pub fn place(work: Rect, scale: f64) -> (i32, i32, i32, i32) {
    let k = (((work.h as f64) / scale - 40.0) / WIN_H).min(1.0);
    let (ww, wh) = ((WIN_W * k).trunc(), (WIN_H * k).trunc());
    let x = ((work.x as f64) / scale + ((work.w as f64) / scale - ww) / 2.0).trunc();
    let y = ((work.y as f64) / scale + (((work.h as f64) / scale - wh) / 2.0).max(0.0)).trunc();
    ((x * scale).round() as i32, (y * scale).round() as i32, (ww * scale).round() as i32, (wh * scale).round() as i32)
}

/// the work area and scale of the screen under the mouse (settingswin.work_area_at_cursor)
fn screen_at_cursor() -> (Rect, f64) {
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

fn fit(hwnd: HWND) {
    let mut r = RECT::default();
    unsafe { let _ = GetClientRect(hwnd, &mut r); }
    CONTROLLER.with(|c| if let Some(c) = c.borrow().as_ref() { unsafe { let _ = c.SetBounds(r); } });
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => { fit(h); LRESULT(0) }
        WM_DPICHANGED => {   // moved to a screen with another scale: take the size Windows suggests for it
            let r = unsafe { &*(l.0 as *const RECT) };
            unsafe { let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); }
            LRESULT(0)
        }
        WM_RELOAD => {   // the feed came back after a restart: load the page again (it would stay black)
            fade(h, 1.0, 0);
            // Reload, not Navigate: the same address with the same #key is only a fragment jump, not a new load
            CONTROLLER.with(|c| {
                if let Some(Ok(v)) = c.borrow().as_ref().map(|c| unsafe { c.CoreWebView2() }) { unsafe { let _ = v.Reload(); } }
            });
            LRESULT(0)
        }
        WM_TIMER if w.0 == FADE_TIMER => { fade_step(h); LRESULT(0) }
        WM_TIMER if w.0 == DOCK_TIMER => { dock_pass(h); LRESULT(0) }
        WM_TIMER if w.0 == SLIDE_TIMER => { slide_step(h); LRESULT(0) }
        // a move by the title bar, known from the window's own messages: nothing outside it is read
        WM_ENTERSIZEMOVE => { DRAGGING.with(|d| *d.borrow_mut() = true); LRESULT(0) }
        WM_EXITSIZEMOVE => { DRAGGING.with(|d| *d.borrow_mut() = false); LRESULT(0) }
        WM_DESTROY => { unsafe { PostQuitMessage(0) }; LRESULT(0) }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

fn loader() -> Result<CreateEnv, String> {
    let dir = std::env::current_exe().map_err(|e| e.to_string())?.parent().map(|d| d.join("WebView2Loader.dll")).unwrap_or_default();
    unsafe {
        // by full path, and what that DLL loads in turn comes from its own folder or System32 only
        let m = LoadLibraryExW(&HSTRING::from(dir.as_os_str()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)
            .map_err(|_| format!("{} is missing", dir.display()))?;
        let f = GetProcAddress(m, windows::core::s!("CreateCoreWebView2EnvironmentWithOptions")).ok_or("WebView2Loader.dll has no CreateCoreWebView2EnvironmentWithOptions")?;
        Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnv>(f))
    }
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

/// the window's icon, big and small, from glitchwall.ico beside the wallpaper
fn set_icon(hwnd: HWND, ico: &std::path::Path) {
    unsafe {
        for (which, cx, cy) in [(ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)] {
            if let Ok(i) = LoadImageW(None, &HSTRING::from(ico.as_os_str()), IMAGE_ICON, GetSystemMetrics(cx), GetSystemMetrics(cy), LR_LOADFROMFILE) {
                SendMessageW(hwnd, WM_SETICON, WPARAM(which as usize), LPARAM(i.0 as isize));
            }
        }
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    if crate::corner::bring_settings_forward() { return Ok(()); }   // one window at a time
    let create = loader()?;
    let wallpaper = crate::server::wallpaper_dir(args);
    let schema = crate::settings::Schema::from_file(&wallpaper.join("looks.js"))?;
    let port = crate::cli::load(&schema).get("port").num().unwrap_or(crate::settings::DEFAULT_PORT as f64) as u16;
    let key = crate::cli::make_key().ok_or("could not make the feed key")?;
    feed_up(&schema, port)?;
    let url = format!("http://127.0.0.1:{port}/settings.html#key={key}");
    // no calls home from WebView2, as winhost.quiet_webview
    unsafe { std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--disable-features=ElasticOverscroll --disable-background-networking --disable-component-update --disable-sync --no-pings"); }
    crate::desk::dpi_aware();
    unsafe {
        // its own taskbar button with its own icon, as the Python window
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!("glitchwall.settings"));
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let class = w!("glitchwall-settings");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                             hbrBackground: windows::Win32::Graphics::Gdi::CreateSolidBrush(COLORREF(0x00010401)), ..Default::default() };
        RegisterClassW(&wc);
        let (work, scale) = screen_at_cursor();
        let (x, y, ww, wh) = place(work, scale);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;   // no resizing or maximizing
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE::default(), class, &HSTRING::from(TITLE), style, x, y, ww, wh,
                                   HWND::default(), HMENU::default(), inst, None).map_err(|e| e.to_string())?;
        set_icon(hwnd, &wallpaper.join("glitchwall.ico"));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);   // in front, as pywebview's window opens
        DOCK.with(|d| *d.borrow_mut() = Some((Dock::new(0.0), std::time::Instant::now())));
        SetTimer(hwnd, DOCK_TIMER, 80, None);

        let data = HSTRING::from(state_dir().join("webview-settings").as_os_str());
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |h| create(PCWSTR::null(), PCWSTR(data.as_ptr()), std::ptr::null_mut(), h.as_raw()).ok().map_err(webview2_com::Error::WindowsError)),
            Box::new(move |e, env| { e?; tx.send(env.ok_or_else(|| windows::core::Error::from(E_POINTER))).ok(); Ok(()) }),
        ).map_err(|e| format!("WebView2: {e:?}"))?;
        let env = rx.recv().map_err(|e| e.to_string())?.map_err(|e| format!("WebView2 environment: {e}"))?;
        // InPrivate, as pywebview's private_mode: nothing the page stores outlives the window
        let env10: ICoreWebView2Environment10 = env.cast().map_err(|e| format!("WebView2 too old for a private window: {e}"))?;
        let opts = env10.CreateCoreWebView2ControllerOptions().map_err(|e| e.to_string())?;
        opts.SetIsInPrivateModeEnabled(true).map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::channel();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |h| env10.CreateCoreWebView2ControllerWithOptions(hwnd, &opts, &h).map_err(webview2_com::Error::WindowsError)),
            Box::new(move |e, c| { e?; tx.send(c.ok_or_else(|| windows::core::Error::from(E_POINTER))).ok(); Ok(()) }),
        ).map_err(|e| format!("WebView2: {e:?}"))?;
        let controller = rx.recv().map_err(|e| e.to_string())?.map_err(|e| format!("WebView2 controller: {e}"))?;
        if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {   // no white flash before the page draws
            let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 1, G: 4, B: 1 });
        }
        let view = controller.CoreWebView2().map_err(|e| e.to_string())?;
        guard(&view, hwnd, &format!("http://127.0.0.1:{port}"))?;
        CONTROLLER.with(|c| *c.borrow_mut() = Some(controller.clone()));
        fit(hwnd);
        let _ = controller.SetIsVisible(true);
        view.Navigate(&HSTRING::from(url)).map_err(|e| e.to_string())?;
        watch_feed(hwnd.0 as isize, port);

        let mut m = MSG::default();
        while GetMessageW(&mut m, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        CONTROLLER.with(|c| { if let Some(c) = c.borrow_mut().take() { let _ = c.Close(); } });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// settingswin.Settings.open's arithmetic, done by hand for the same inputs
    fn py_place(x0: i32, y0: i32, x1: i32, y1: i32, scale: f64) -> (i32, i32, i32, i32) {
        let k = (((y1 - y0) as f64 / scale - 40.0) / WIN_H).min(1.0);
        let (ww, wh) = ((WIN_W * k) as i32, (WIN_H * k) as i32);
        let x = (x0 as f64 / scale + ((x1 - x0) as f64 / scale - ww as f64) / 2.0) as i32;
        let y = (y0 as f64 / scale + (((y1 - y0) as f64 / scale - wh as f64) / 2.0).max(0.0)) as i32;
        ((x as f64 * scale).round() as i32, (y as f64 * scale).round() as i32, (ww as f64 * scale).round() as i32, (wh as f64 * scale).round() as i32)
    }

    // a 1920x1040 screen, the window 540x1000 with 7 px invisible borders left, right and bottom (Windows 11)
    const WA: R4 = (0, 0, 1920, 1040);
    fn seen(x: i32, y: i32, down: bool, cursor: (i32, i32)) -> Seen {
        let r = (x, y, x + 554, y + 1007);
        Seen { r, v: (x + 7, y, x + 547, y + 1000), wa: WA, down, cursor, fg: false, keep: false, alpha: 1.0, beyond: [false; 3] }
    }
    /// a title-bar drag from (x0,y0) to (x1,y1), ending at time t
    fn drag(d: &mut Dock, from: (i32, i32), to: (i32, i32), t: f64) -> Vec<Act> {
        let far = (5000, 5000);
        d.tick(&seen(from.0, from.1, true, far), t);
        d.tick(&seen(to.0, to.1, true, far), t + 0.08);
        d.tick(&seen(to.0, to.1, false, far), t + 0.16)
    }

    #[test]
    fn drag_to_the_left_edge_docks_then_hides_then_comes_back() {
        let mut d = Dock::new(0.0);
        assert_eq!(drag(&mut d, (600, 20), (10, 20), 0.0), vec![Act::Dock(-7, 20)]);   // flush, past the invisible border
        assert!(d.tick(&seen(-7, 20, false, (5000, 5000)), 2.0).is_empty());   // idle, not yet 3 s
        assert_eq!(d.tick(&seen(-7, 20, false, (5000, 5000)), 3.3), vec![Act::Slide(-7 - 540 + 6, 20, 180)]);   // a 6 px strip
        assert!(d.tick(&seen(-541, 20, false, (5000, 5000)), 4.0).is_empty());
        assert_eq!(d.tick(&seen(-541, 20, false, (2, 500)), 4.1), vec![Act::Slide(-7, 20, 140)]);   // touched the strip
    }

    #[test]
    fn right_and_top_edges() {
        let mut d = Dock::new(0.0);
        assert_eq!(drag(&mut d, (600, 20), (1360, 20), 0.0), vec![Act::Dock(1920 - 540 - 7, 20)]);
        assert_eq!(d.tick(&seen(1373, 20, false, (5000, 5000)), 3.5), vec![Act::Slide(1920 - 6 - 7, 20, 180)]);
        let mut d = Dock::new(0.0);
        assert_eq!(drag(&mut d, (600, 300), (600, 15), 0.0), vec![Act::Dock(600, 0)]);
        assert_eq!(d.tick(&seen(600, 0, false, (5000, 5000)), 3.5), vec![Act::Slide(600, -1000 + 6, 180)]);
    }

    #[test]
    fn stays_while_typing_faded_or_hovered_and_undocks_when_dragged_off() {
        let mut d = Dock::new(0.0);
        drag(&mut d, (600, 20), (10, 20), 0.0);
        let mut s = seen(-7, 20, false, (5000, 5000));
        s.keep = true;
        assert!(d.tick(&s, 5.0).is_empty());   // typing in the label
        let mut s = seen(-7, 20, false, (5000, 5000));
        s.alpha = 0.12;
        assert!(d.tick(&s, 9.0).is_empty());   // a control held: faded
        assert!(d.tick(&seen(-7, 20, false, (100, 100)), 12.0).is_empty());   // mouse over it
        let far = (5000, 5000);
        assert!(d.tick(&seen(-7, 20, true, far), 12.1).is_empty());
        assert_eq!(d.tick(&seen(200, 300, true, far), 12.2), vec![Act::Undock]);
        assert!(d.tick(&seen(200, 300, false, far), 12.3).is_empty());   // dropped mid-screen: stays undocked
        assert!(d.tick(&seen(200, 300, false, far), 20.0).is_empty());   // and never hides
    }

    #[test]
    fn no_dock_toward_another_screen_or_far_from_an_edge() {
        let mut d = Dock::new(0.0);
        assert!(drag(&mut d, (600, 300), (700, 300), 0.0).is_empty());   // mid-screen
        let mut d = Dock::new(0.0);
        let far = (5000, 5000);
        let mut a = seen(600, 300, true, far); a.beyond = [true, false, false];
        let mut b = seen(10, 300, true, far); b.beyond = [true, false, false];
        let mut c = seen(10, 300, false, far); c.beyond = [true, false, false];
        d.tick(&a, 0.0); d.tick(&b, 0.1);
        assert!(d.tick(&c, 0.2).is_empty());   // a second screen sits past the left edge
        let mut d = Dock::new(0.0);
        assert!(d.tick(&seen(10, 20, false, far), 0.0).is_empty());   // near the edge without a drag: nothing
    }

    #[test]
    fn page_calls_like_the_python_api() {
        assert_eq!(call(r#"{"call":"fade","to":0.12,"ms":140}"#), Some(Call::Fade { to: 0.12, ms: 140 }));
        assert_eq!(call(r#"{"call":"fade","to":1,"ms":0}"#), Some(Call::Fade { to: 1.0, ms: 0 }));
        assert_eq!(call(r#"{"call":"fade","to":7,"ms":-5}"#), Some(Call::Fade { to: 1.0, ms: 0 }));   // clamped
        assert_eq!(call(r#"{"call":"fade","to":-1,"ms":1e12}"#), Some(Call::Fade { to: 0.0, ms: 5000 }));
        assert_eq!(call(r#"{"call":"keep","on":true}"#), Some(Call::Keep(true)));
        assert_eq!(call(r#"{"call":"keep","on":false}"#), Some(Call::Keep(false)));
        assert_eq!(call(r#"{"call":"feedback","url":"https://evil.example"}"#), Some(Call::Feedback));   // its own URL only
    }

    #[test]
    fn anything_else_is_refused() {
        for m in ["", "null", "[]", "{}", r#"{"call":"open","url":"x"}"#, r#"{"call":"fade","to":"0.5","ms":10}"#,
                  r#"{"call":"fade","to":null,"ms":10}"#, r#"{"call":"fade","to":0.5}"#, r#"{"call":"keep","on":1}"#,
                  r#"{"call":"keep"}"#, r#"{"call":["fade"]}"#, "not json", &"[".repeat(100_000)] {
            assert_eq!(call(m), None, "{}", &m[..m.len().min(40)]);
        }
    }

    #[test]
    fn only_the_feeds_own_pages() {
        let o = "http://127.0.0.1:47833";
        for ok in ["http://127.0.0.1:47833/settings.html#key=abc", "http://127.0.0.1:47833/", "http://127.0.0.1:47833?x"] {
            assert!(allowed(ok, o), "{ok}");
        }
        for no in ["http://127.0.0.1:478330/settings.html", "http://127.0.0.1:47833.evil.example/", "http://127.0.0.1:47833@evil.example/",
                   "https://127.0.0.1:47833/", "http://localhost:47833/", "https://github.com/", "file:///C:/x", "about:blank",
                   "javascript:alert(1)", "data:text/html,x", ""] {
            assert!(!allowed(no, o), "{no}");
        }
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
    fn bridge_only_on_the_feed_origin() {
        let b = bridge("http://127.0.0.1:47833");
        assert!(b.contains(r#"location.origin !== "http://127.0.0.1:47833""#));
        assert!(b.contains("fade:") && b.contains("keep:") && b.contains("feedback:"));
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
