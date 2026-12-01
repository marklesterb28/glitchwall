//! Piece 7a, the memory spike: a bare native window, no WebView2, to measure what a Direct2D settings window costs.
//! `glitchwall spike-window [--soft] [--seconds N] [--wallpaper DIR]` opens a 560x1050 (logical px) window showing one
//! line of text in a bundled font. Default drawing is `Gfx` (Direct3D 11 + swap chain + Direct2D 1.1 context); `--soft`
//! draws with Direct2D into a WIC bitmap and blits it with GDI (no D3D device). The numbers are in docs/native-plan.md;
//! this file is deleted or folded into the real window by 7c.
use crate::gfx::{rect, Gfx};
use std::cell::RefCell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

enum Surface { Hard(Gfx, IDWriteTextFormat), Soft(IWICBitmap, ID2D1RenderTarget, IDWriteTextFormat, i32, i32) }

thread_local! { static SURFACE: RefCell<Option<Surface>> = const { RefCell::new(None) }; }

const LINE: &str = "GLITCHWALL SETTINGS: native window spike";

fn paint(hwnd: HWND) {
    SURFACE.with(|s| unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        match s.borrow().as_ref() {
            Some(Surface::Hard(g, fmt)) => {
                let text: Vec<u16> = LINE.encode_utf16().collect();
                let b = g.brush([0.2, 1.0, 0.4, 1.0]).unwrap();
                g.dc.SetTarget(&g.back);
                g.dc.BeginDraw();
                g.dc.Clear(Some(&D2D1_COLOR_F { r: 0.004, g: 0.016, b: 0.004, a: 1.0 }));
                g.dc.DrawText(&text, fmt, &rect(20.0, 20.0, 520.0, 40.0), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                let _ = g.dc.EndDraw(None, None);
                let _ = g.present();
            }
            Some(Surface::Soft(bmp, rt, fmt, w, h)) => {
                let text: Vec<u16> = LINE.encode_utf16().collect();
                let b = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.2, g: 1.0, b: 0.4, a: 1.0 }, None).unwrap();
                rt.BeginDraw();
                rt.Clear(Some(&D2D1_COLOR_F { r: 0.004, g: 0.016, b: 0.004, a: 1.0 }));
                rt.DrawText(&text, fmt, &rect(20.0, 20.0, 520.0, 40.0), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                let _ = rt.EndDraw(None, None);
                let area = WICRect { X: 0, Y: 0, Width: *w, Height: *h };
                if let Ok(lock) = bmp.Lock(&area, WICBitmapLockRead.0 as u32) {
                    let (mut size, mut ptr) = (0u32, std::ptr::null_mut());
                    if lock.GetDataPointer(&mut size, &mut ptr).is_ok() {
                        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: *w, biHeight: -*h, biPlanes: 1, biBitCount: 32,
                            biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                        SetDIBitsToDevice(hdc, 0, 0, *w as u32, *h as u32, 0, 0, 0, *h as u32, ptr as *const _, &info, DIB_RGB_COLORS);
                    }
                }
            }
            None => {}
        }
        let _ = EndPaint(hwnd, &ps);
    });
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => { paint(h); LRESULT(0) }
            WM_TIMER => { PostQuitMessage(0); LRESULT(0) }
            WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

pub fn run(args: &[String]) -> std::result::Result<(), String> {
    let soft = args.iter().any(|a| a == "--soft");
    let seconds: u32 = crate::arg(args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(0);
    let wp = crate::server::wallpaper_dir(args);
    crate::desk::dpi_aware();
    let e = |e: Error| e.to_string();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst = GetModuleHandleW(None).map_err(e)?;
        let class = w!("glitchwall-spike");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class,
                                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let (work, scale) = (crate::desk::work_areas().first().map(|a| a.1).ok_or("no screen")?, crate::desk::scale(crate::desk::work_areas()[0].1));
        let (x, y, ww, wh) = crate::settingswin::place(work, scale as f64);
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE::default(), class, w!("glitchwall settings spike"), style, x, y, ww, wh,
                                   HWND::default(), HMENU::default(), inst, None).map_err(e)?;
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let (pw, ph) = ((rc.right - rc.left) as i32, (rc.bottom - rc.top) as i32);
        let fonts = crate::fonts::Fonts::load(&wp).map_err(e)?;
        let fmt = fonts.format("IBM Plex Mono", 16.0, 500).map_err(e)?;
        let surface = if soft {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(e)?;
            let bmp = wic.CreateBitmap(pw as u32, ph as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand).map_err(e)?;
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).map_err(e)?;
            let rt = factory.CreateWicBitmapRenderTarget(&bmp, &D2D1_RENDER_TARGET_PROPERTIES::default()).map_err(e)?;
            rt.SetDpi(96.0 * scale, 96.0 * scale);
            Surface::Soft(bmp, rt.into(), fmt, pw, ph)
        } else {
            Surface::Hard(Gfx::new(hwnd, pw as u32, ph as u32, scale).map_err(e)?, fmt)
        };
        SURFACE.with(|s| *s.borrow_mut() = Some(surface));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        if seconds > 0 { SetTimer(hwnd, 1, seconds * 1000, None); }
        let mut m = MSG::default();
        while GetMessageW(&mut m, HWND::default(), 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
        SURFACE.with(|s| *s.borrow_mut() = None);
    }
    Ok(())
}
