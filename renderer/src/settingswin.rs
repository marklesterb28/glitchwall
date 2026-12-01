//! `glitchwall-render settings` (piece 5, the settings window in Rust): settings.html from the running feed in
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
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::*;

type CreateEnv = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut core::ffi::c_void, *mut core::ffi::c_void) -> windows::core::HRESULT;

/// the window with its frame, in logical px (the page, about 1000 tall, fits at zoom 1): settingswin.WIN_W/WIN_H
pub const WIN_W: f64 = 560.0;
pub const WIN_H: f64 = 1050.0;
/// bring_settings_forward finds the window by this title
pub const TITLE: &str = "glitchwall settings";

/// the one page the window may open outside itself: the feedback forms (settingswin.FEEDBACK_URL)
pub const FEEDBACK_URL: &str = "https://github.com/marklesterb28/glitchwall/issues/new/choose";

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

fn feedback() {
    unsafe { windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &HSTRING::from(FEEDBACK_URL), None, None, SW_SHOWNORMAL); }
}

/// wire the page's calls, and keep the window on the feed's own pages
unsafe fn guard(view: &ICoreWebView2, hwnd: HWND, origin: &str) -> Result<(), String> {
    use webview2_com::{NavigationStartingEventHandler, NewWindowRequestedEventHandler, WebMessageReceivedEventHandler};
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
        WM_TIMER if w.0 == FADE_TIMER => { fade_step(h); LRESULT(0) }
        WM_DESTROY => { unsafe { PostQuitMessage(0) }; LRESULT(0) }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

fn loader() -> Result<CreateEnv, String> {
    let dir = std::env::current_exe().map_err(|e| e.to_string())?.parent().map(|d| d.join("WebView2Loader.dll")).unwrap_or_default();
    unsafe {
        let m = LoadLibraryW(&HSTRING::from(dir.as_os_str())).map_err(|_| format!("{} is missing", dir.display()))?;
        let f = GetProcAddress(m, windows::core::s!("CreateCoreWebView2EnvironmentWithOptions")).ok_or("WebView2Loader.dll has no CreateCoreWebView2EnvironmentWithOptions")?;
        Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnv>(f))
    }
}

/// cli.cmd_settings: the feed must answer first; start it (the way it was last started) when it doesn't
fn feed_up(schema: &crate::settings::Schema, port: u16) -> Result<(), String> {
    if crate::cli::port_open(port) { return Ok(()); }
    if crate::cli::running_pid().is_some() {   // a feed that doesn't answer: start it again
        crate::cli::stop();
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if crate::cli::start(schema) != 0 || !crate::cli::port_open(port) {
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
