//! Piece 7c: the look and frame of the native settings window, drawn with Direct2D and DirectWrite and no WebView2.
//! `wear()` is the page's wear(): the palette a theme gives the window. `draw()` paints the header, the readout and
//! the footer, and the page's tube background and scanlines; the area between readout and footer is left for the
//! controls (7d on). All coordinates are CSS pixels of the page's layout: `draw` sets the target's DPI so that one
//! unit is one of the page's px, whatever the screen scale or the scale-to-fit zoom.
//! `settings --shot FILE` draws one frame to a PNG with no window; `settings --native` opens the window.
use crate::fonts::Fonts;
use crate::gfx::{rect, rgba};
use crate::json::Json;
use crate::looks::{color, with_alpha, Color};
use crate::settingsctl::Id;
use crate::settingsmodel::{Led, Model, Readout};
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

/// the page's layout height: the window is designed for 1050 px and shrinks in proportion on a shorter screen
pub const NEED: f32 = 1050.0;

#[derive(Clone, Debug)]
pub struct Palette {
    pub bg: Color, pub glass: Color, pub ph: Color, pub ph_hi: Color, pub ph_dim: Color, pub ph_line: Color,
    pub amber: Color, pub red: Color,
    pub glow: Option<Color>,   // None: no glow (light themes)
    pub module: Color, pub scan: Color,
    pub display: (String, u32), pub mono: (String, u32),
    pub fontmap: Vec<(String, (String, u32))>,   // looks.js fonts by key: what a readout's help font names
}

/// `#rrggbb` only, like the page's hex helper: anything else counts as black
fn hex(s: &str) -> Color { if s.starts_with('#') && s.len() == 7 { color(s).unwrap_or([0.0, 0.0, 0.0, 1.0]) } else { [0.0, 0.0, 0.0, 1.0] } }

fn lum(c: Color) -> f32 {
    let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
fn contrast(a: Color, b: Color) -> f32 { let (x, y) = (lum(a), lum(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }

/// the page's wear(): `all` is window.LOOKS, `theme` the feed's theme name
pub fn wear(all: &Json, theme: &str) -> Palette {
    let t = all.get("themes").get(theme);
    let font = |key: Option<&str>, d: &str| -> (String, u32) {
        let f = key.map(|k| all.get("fonts").get(k)).filter(|f| !f.is_null());
        match f {
            Some(f) => {
                let fam = f.get("family").str().unwrap_or(d);
                let first = fam.split(',').next().unwrap_or(fam).trim().trim_matches('\'').trim_matches('"').to_string();
                (first, f.get("weight").num().unwrap_or(400.0) as u32)
            }
            None => (d.to_string(), 400),
        }
    };
    let mut p = Palette {
        bg: hex("#010401"), glass: hex("#031008"), ph: hex("#5dff7a"), ph_hi: hex("#c8ffd0"), ph_dim: hex("#2c8f41"), ph_line: [0.0; 4],
        amber: hex("#ffb000"), red: hex("#ff5a4a"), glow: None,
        module: [3.0 / 255.0, 16.0 / 255.0, 8.0 / 255.0, 0.55], scan: [0.0, 0.0, 0.0, 0.18],
        display: ("VT323".into(), 400), mono: ("Departure Mono".into(), 400),
        fontmap: all.get("fonts").entries().iter().map(|(k, _)| (k.clone(), font(Some(k), "VT323"))).collect(),
    };
    let mut rgb = p.ph;
    if theme != "phosphor" && !t.is_null() {
        let s = |k: &str| t.get(k).str();
        let (bg, ink) = (s("bg").unwrap_or("#000000"), s("ink").unwrap_or("#000000"));
        let surface = s("surface").unwrap_or(bg);
        p.bg = hex(bg); p.glass = hex(surface); p.ph = hex(ink); p.ph_hi = hex(s("hi").unwrap_or(ink));
        p.amber = hex(s("acc").unwrap_or("#ffb000"));
        rgb = hex(ink);
        let dim = [s("muted"), s("dim"), Some(ink)].into_iter().flatten().find(|c| contrast(hex(c), hex(surface)) >= 3.0).unwrap_or(ink);
        p.ph_dim = hex(dim);
        if theme == "orb" {
            let acc = s("acc").unwrap_or("#ff3d2e");
            p.ph = hex(acc); p.ph_hi = hex("#ff9d94"); p.ph_dim = hex("#a8302a"); rgb = hex(acc); p.amber = hex(ink);
        }
        p.display = font(s("display"), "VT323");
        p.mono = font(s("mono"), "Departure Mono");
        if s("mode") == Some("light") { p.module = hex(surface); p.scan = [0.0, 0.0, 0.0, 0.04]; p.glow = None; }
        else { p.glow = Some(with_alpha(rgb, 0.6)); }
    } else {
        p.glow = Some(with_alpha(rgb, 0.6));
    }
    p.ph_line = with_alpha(rgb, 0.3);
    p
}

// ---------------------------------------------------------------- text

/// per-em metrics of a family: cap height, x height, ascent, descent
pub(crate) fn metrics(fonts: &Fonts, family: &str) -> (f32, f32, f32, f32) {
    let w: Vec<u16> = family.encode_utf16().chain([0]).collect();
    let (mut i, mut found) = (0u32, BOOL(0));
    unsafe {
        if fonts.set.FindFamilyName(PCWSTR(w.as_ptr()), &mut i, &mut found).is_ok() && found.as_bool() {
            if let Ok(f) = fonts.set.GetFontFamily(i).and_then(|f| f.GetFont(0)) {
                let mut m = DWRITE_FONT_METRICS1::default();
                f.GetMetrics(&mut m);
                let u = m.Base.designUnitsPerEm as f32;
                return (m.Base.capHeight as f32 / u, m.Base.xHeight as f32 / u, m.Base.ascent as f32 / u, m.Base.descent as f32 / u);
            }
        }
    }
    (0.7, 0.5, 0.9, 0.25)
}

#[derive(Clone, Copy)]
pub(crate) enum Adjust { Cap(f32), Ex(f32) }

pub(crate) struct Run<'a> { pub fam: &'a str, pub weight: u32, pub size: f32, pub adjust: Adjust, pub ls: f32, pub lh: f32, pub maxw: f32, pub wrap: bool, pub ellipsis: bool }

pub(crate) fn layout(fonts: &Fonts, r: &Run, text: &str) -> Result<IDWriteTextLayout> {
    let (cap, xh, asc, desc) = metrics(fonts, r.fam);
    let eff = match r.adjust { Adjust::Cap(a) => r.size * a / cap, Adjust::Ex(a) => r.size * a / xh };
    let fmt = fonts.format(r.fam, eff, r.weight)?;
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let l = fonts.dw.CreateTextLayout(&wide, &fmt, r.maxw.max(1.0), 4000.0)?;
        let l1: IDWriteTextLayout1 = l.cast()?;
        l1.SetCharacterSpacing(0.0, r.ls, 0.0, DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 })?;
        // CSS centres the font's ascent+descent in the line box
        let (a, d) = (asc * eff, desc * eff);
        l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, r.lh, (r.lh - (a + d)) / 2.0 + a)?;
        l.SetWordWrapping(if r.wrap { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
        if r.ellipsis {
            let sign = fonts.dw.CreateEllipsisTrimmingSign(&l)?;
            l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign)?;
        }
        Ok(l)
    }
}

pub(crate) fn width(l: &IDWriteTextLayout) -> f32 { let mut m = DWRITE_TEXT_METRICS::default(); unsafe { let _ = l.GetMetrics(&mut m); } m.widthIncludingTrailingWhitespace }
pub(crate) fn lines(l: &IDWriteTextLayout) -> u32 { let mut m = DWRITE_TEXT_METRICS::default(); unsafe { let _ = l.GetMetrics(&mut m); } m.lineCount }

pub(crate) struct Ctx<'a> { pub rt: &'a ID2D1RenderTarget, pub fonts: &'a Fonts, pub p: &'a Palette }

impl Ctx<'_> {
    pub(crate) fn brush(&self, c: Color) -> Result<ID2D1SolidColorBrush> { unsafe { self.rt.CreateSolidColorBrush(&rgba(c), None) } }

    /// the layout at (x, y), with the page's text-shadow glow (soft copies around it) when `glow` is on
    pub(crate) fn put(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: Color, glow: bool) {
        let Ok(b) = self.brush(c) else { return };
        unsafe {
            if let (true, Some(g)) = (glow, self.p.glow) {
                if let Ok(gb) = self.brush(with_alpha(g, 0.10)) {
                    for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (-1.5, -1.5), (1.5, -1.5), (-1.5, 1.5), (1.5, 1.5)] {
                        self.rt.DrawTextLayout(D2D_POINT_2F { x: x + dx, y: y + dy }, l, &gb, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                }
                if let Ok(gb) = self.brush(with_alpha(g, 0.22)) {
                    for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                        self.rt.DrawTextLayout(D2D_POINT_2F { x: x + dx, y: y + dy }, l, &gb, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                }
            }
            self.rt.DrawTextLayout(D2D_POINT_2F { x, y }, l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }

    pub(crate) fn mono<'a>(&'a self, size: f32, ls: f32, lh: f32) -> Run<'a> {
        Run { fam: &self.p.mono.0, weight: self.p.mono.1, size, adjust: Adjust::Cap(0.73), ls: ls * size, lh: lh * size, maxw: 4000.0, wrap: false, ellipsis: false }
    }

    pub(crate) fn line(&self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        if let Ok(b) = self.brush(c) { unsafe { self.rt.FillRectangle(&rect(x, y, w, h), &b); } }
    }

    /// a 1px border and an optional fill, the border drawn inside the box like CSS
    pub(crate) fn boxed(&self, x: f32, y: f32, w: f32, h: f32, r: f32, border: Color, fill: Option<Color>, glow: Option<Color>) {
        unsafe {
            if let Some(g) = glow {
                if let Ok(b) = self.brush(with_alpha(g, 0.12)) {
                    for k in [5.0f32, 3.0, 1.5] {
                        self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x + 0.5 - k / 2.0, y + 0.5 - k / 2.0, w - 1.0 + k, h - 1.0 + k), radiusX: r + k / 2.0, radiusY: r + k / 2.0 }, &b, k, None);
                    }
                }
            }
            let rr = D2D1_ROUNDED_RECT { rect: rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0), radiusX: r, radiusY: r };
            if let (Some(f), Ok(b)) = (fill, self.brush(fill.unwrap_or_default())) { let _ = f; self.rt.FillRoundedRectangle(&rr, &b); }
            if let Ok(b) = self.brush(border) { self.rt.DrawRoundedRectangle(&rr, &b, 1.0, None); }
        }
    }

    pub(crate) fn led(&self, cx: f32, cy: f32, state: Led) {
        let lit = match state { Led::Off => None, Led::Green => Some(self.p.ph), Led::Amber => Some(self.p.amber), Led::Red => Some(self.p.red) };
        unsafe {
            let e = |r: f32| D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r };
            match lit {
                Some(c) => {
                    if let Ok(b) = self.brush(with_alpha(c, 0.10)) { for r in [8.0, 6.5] { self.rt.FillEllipse(&e(r), &b); } }
                    if let Ok(b) = self.brush(c) { self.rt.FillEllipse(&e(4.5), &b); }
                }
                None => { if let Ok(b) = self.brush(self.p.ph_dim) { self.rt.DrawEllipse(&e(4.0), &b, 1.0, None); } }
            }
        }
    }
}

// ---------------------------------------------------------------- the frame

/// background tube: the page's radial-gradient(120% 100% at 50% 35%, glass, bg 75%)
fn tube(c: &Ctx, w: f32, h: f32) {
    unsafe {
        c.rt.Clear(Some(&rgba(c.p.bg)));
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: rgba(c.p.glass) }, D2D1_GRADIENT_STOP { position: 0.75, color: rgba(c.p.bg) },
                     D2D1_GRADIENT_STOP { position: 1.0, color: rgba(c.p.bg) }];
        let Ok(sc) = c.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: D2D_POINT_2F { x: w * 0.5, y: h * 0.35 }, gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                                                            radiusX: w * 1.2, radiusY: h };
        if let Ok(b) = c.rt.CreateRadialGradientBrush(&props, None, &sc) { c.rt.FillRectangle(&rect(0.0, 0.0, w, h), &b); }
    }
}

fn scanlines(c: &Ctx, w: f32, h: f32) {
    let Ok(b) = c.brush(c.p.scan) else { return };
    let mut y = 2.0;
    while y < h { unsafe { c.rt.FillRectangle(&rect(0.0, y, w, 1.0), &b); } y += 3.0; }
}

/// returns the header's height
fn header(c: &Ctx, m: &Model, w: f32) -> f32 {
    let p = c.p;
    // brand: GLITCHWALL, the cursor block, SETTINGS TERMINAL under it
    let brand = Run { fam: &p.mono.0, weight: p.mono.1, size: 21.0, adjust: Adjust::Cap(0.73), ls: 21.0 * 0.4, lh: 21.0, maxw: 4000.0, wrap: false, ellipsis: false };
    let (bw, cur_w);
    if let Ok(l) = layout(c.fonts, &brand, "GLITCHWALL") {
        bw = width(&l);
        // the page's `0 0 16px` second shadow: a wide, faint halo under the usual glow
        if let (Some(g), Ok(hb)) = (p.glow, c.brush(with_alpha(p.glow.unwrap_or_default(), 0.05))) {
            let _ = g;
            for (dx, dy) in [(-4.0f32, 0.0f32), (4.0, 0.0), (0.0, -4.0), (0.0, 4.0), (-3.0, -3.0), (3.0, -3.0), (-3.0, 3.0), (3.0, 3.0)] {
                unsafe { c.rt.DrawTextLayout(D2D_POINT_2F { x: 14.0 + dx, y: 10.0 + dy }, &l, &hb, D2D1_DRAW_TEXT_OPTIONS_NONE); }
            }
        }
        c.put(&l, 14.0, 10.0, p.ph, true);
        cur_w = 0.55 * 21.0;
        let cx = 14.0 + bw + 0.1 * 21.0;
        if crate::settingsctl::blink_on() {   // the block blinks every 550 ms, solid when motion is reduced
            if let Some(g) = p.glow {
                if let Ok(gb) = c.brush(with_alpha(g, 0.12)) {
                    for k in [5.0f32, 3.0, 1.5] { unsafe { c.rt.FillRectangle(&rect(cx - k, 11.1 - k, cur_w + 2.0 * k, 18.9 + 2.0 * k), &gb); } }
                }
            }
            c.line(cx, 11.1, cur_w, 18.9, p.ph);
        }
    } else { bw = 200.0; }
    let small = Run { size: 9.0, ls: 9.0 * 0.3, lh: 12.6, ..brand };
    if let Ok(l) = layout(c.fonts, &small, "SETTINGS TERMINAL") { c.put(&l, 14.0, 10.0 + 21.0 + 5.0, p.ph_dim, false); }
    let bw_total = (bw + 0.1 * 21.0 + 0.55 * 21.0).max(0.0);
    // status lamps: FEED, then the air state
    let mut x = 14.0 + bw_total + 16.0;
    for (state, text) in [(m.led_feed, "FEED".to_string()), (m.air_led(), m.air_text())] {
        let ind = Run { ..c.mono(10.0, 0.15, 1.4) };
        c.led(x + 4.5, 27.5, state);
        if let Ok(l) = layout(c.fonts, &ind, &text) { c.put(&l, x + 9.0 + 7.0, 27.5 - 7.0, p.ph_dim, false); x += 16.0 + width(&l) + 18.0; }
    }
    // row 2: RESET ALL, FEEDBACK, SOUND, PAUSE
    let y2 = 55.0;
    let mut x = 14.0;
    let btn = |id: Id, x: f32, text: &str, led: Option<Led>, armed: bool| -> f32 {
        let col = if armed { p.amber } else { p.ph_dim };
        let Ok(l) = layout(c.fonts, &c.mono(10.0, 0.15, 1.4), text) else { return x };
        let tw = width(&l);
        let w = 2.0 + 20.0 + tw + if led.is_some() { 9.0 + 7.0 } else { 0.0 };
        crate::settingsctl::reg(c, id, x, y2 + 7.0, w, 28.0, 3.0);
        c.boxed(x, y2 + 7.0, w, 28.0, 3.0, if armed { p.amber } else { p.ph_line }, None, if armed { Some(with_alpha(p.amber, 0.5)) } else { None });
        let mut tx = x + 11.0;
        if let Some(s) = led { c.led(tx + 4.5, y2 + 21.0, s); tx += 16.0; }
        c.put(&l, tx, y2 + 14.0, col, armed);
        x + w
    };
    let armed = m.resetall_text() == "PRESS AGAIN";
    x = btn(Id::ResetAll, x, m.resetall_text(), Some(m.led_reset), armed) + 16.0;
    x = btn(Id::Feedback, x, "FEEDBACK", None, false) + 16.0;
    x = btn(Id::Sound, x, "SOUND", Some(if m.muted { Led::Off } else { Led::Green }), false) + 16.0;
    // the pause key
    let (title, sub) = m.pause_texts();
    let on = m.paused();
    let (edge, ink) = if on { (p.amber, p.amber) } else { (p.ph, p.ph) };
    crate::settingsctl::reg(c, Id::Pause, x, y2, 178.0, 42.0, 3.0);
    c.boxed(x, y2, 178.0, 42.0, 3.0, edge, None, Some(if on { p.amber } else { p.ph }));
    let cap = rect(x + 7.0, y2 + 6.0, 30.0, 30.0);
    unsafe {
        if let Ok(b) = c.brush(edge) {
            c.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cap, radiusX: 2.0, radiusY: 2.0 }, &b);
        }
    }
    if let Ok(l) = layout(c.fonts, &c.mono(14.0, 0.0, 1.4), "P") {
        c.put(&l, x + 7.0 + (30.0 - width(&l)) / 2.0, y2 + 6.0 + (30.0 - 14.0 * 1.4) / 2.0, p.bg, false);
    }
    if let Ok(l) = layout(c.fonts, &c.mono(11.0, 0.2, 1.4), title) { c.put(&l, x + 7.0 + 30.0 + 12.0, y2 + 6.5, ink, true); }
    if let Ok(l) = layout(c.fonts, &c.mono(9.0, 0.12, 1.4), sub) { c.put(&l, x + 7.0 + 30.0 + 12.0, y2 + 6.0 + 15.4, p.ph_dim, false); }
    let _ = w;
    c.line(0.0, 107.0, w, 1.0, p.ph_line);
    108.0
}

fn readout(c: &Ctx, r: &Readout, fonts_extra: Option<(&str, u32)>, top: f32, w: f32) {
    let p = c.p;
    let (x, wd) = (12.0, w - 24.0);
    c.boxed(x, top, wd, 114.0, 4.0, p.ph_line, Some(p.module), None);
    let inner = wd - 2.0 - 24.0;
    let (fam, weight) = (p.display.0.as_str(), p.display.1);
    let l1 = Run { fam, weight, size: 21.0, adjust: Adjust::Cap(0.56), ls: 21.0 * 0.08, lh: 21.0 * 1.3, maxw: 4000.0, wrap: false, ellipsis: false };
    let (tx, ty) = (x + 13.0, top + 10.0);
    if let Ok(pre) = layout(c.fonts, &l1, "$ ") {
        let pw = width(&pre);
        c.put(&pre, tx, ty, p.ph_dim, false);
        let body = Run { maxw: (inner - pw).max(1.0), ellipsis: true, ..l1 };
        if let Ok(l) = layout(c.fonts, &body, &r.l1) { c.put(&l, tx + pw, ty, if r.bad { p.red } else { p.ph }, true); }
    }
    // line two: 17px, shrinking to 12 so that three lines fit
    let (f2, w2) = fonts_extra.unwrap_or((fam, weight));
    let col = if r.bad { p.red } else { p.ph_dim };
    for size in (12..=17).rev() {
        let s = size as f32;
        let run = Run { fam: f2, weight: w2, size: s, adjust: Adjust::Ex(0.4), ls: 0.0, lh: s * 1.22, maxw: inner, wrap: true, ellipsis: false };
        let Ok(l) = layout(c.fonts, &run, &r.l2) else { return };
        if lines(&l) <= 3 || size == 12 {
            c.put(&l, tx, ty + 21.0 * 1.3 + 3.0, col, false);
            return;
        }
    }
}

fn footer(c: &Ctx, w: f32, h: f32) {
    let p = c.p;
    let items: [(&[&str], &str); 7] = [
        (&["TAB"], "next control"), (&["←", "→"], "turn the theme · slide a fader"), (&["↑", "↓"], "change a setting"),
        (&["SPACE", "ENTER"], "press · flip"), (&["BKSP"], "back to default"), (&["P"], "pause / resume"), (&["M"], "sound"),
    ];
    let kbd = c.mono(10.0, 0.0, 1.6);
    let lab = c.mono(10.0, 0.05, 1.4);
    // measure every item, then flow them left to right, wrapping at the page's edge
    struct It { kbds: Vec<(String, f32)>, text: String, w: f32 }
    let mut its = vec![];
    for (ks, t) in items {
        let mut kv = vec![]; let mut tw = 0.0;
        for k in ks {
            let kw = layout(c.fonts, &kbd, k).map(|l| width(&l)).unwrap_or(10.0);
            let kw = (kw + 8.0 + 2.0).max(18.0);
            kv.push((k.to_string(), kw)); tw += kw + 4.0;
        }
        let lw = layout(c.fonts, &lab, t).map(|l| width(&l)).unwrap_or(50.0);
        its.push(It { kbds: kv, text: t.to_string(), w: tw + lw });
    }
    let (mut rows, mut cur, mut used) = (vec![], vec![], 0.0f32);
    let avail = w - 28.0;
    for (i, it) in its.iter().enumerate() {
        let need = if cur.is_empty() { it.w } else { used + 14.0 + it.w };
        if !cur.is_empty() && need > avail { rows.push(std::mem::take(&mut cur)); used = it.w; } else { used = need; }
        cur.push(i);
    }
    if !cur.is_empty() { rows.push(cur); }
    let fh = rows.len() as f32 * 18.0 + (rows.len() as f32 - 1.0).max(0.0) * 4.0 + 13.0;
    let top = h - fh;
    c.line(0.0, top, w, 1.0, p.ph_line);
    let mut y = top + 1.0 + 6.0;
    for row in rows {
        let mut x = 14.0;
        for i in row {
            let it = &its[i];
            for (k, kw) in &it.kbds {
                c.boxed(x, y, *kw, 18.0, 2.0, p.ph_dim, None, None);
                if let Ok(l) = layout(c.fonts, &kbd, k) { c.put(&l, x + (kw - width(&l)) / 2.0, y + 1.0, p.ph, false); }
                x += kw + 4.0;
            }
            if let Ok(l) = layout(c.fonts, &lab, &it.text) { c.put(&l, x, y + 2.0, p.ph_dim, false); x += width(&l); }
            x += 14.0;
        }
        y += 22.0;
    }
}

/// Paints one frame into `rt`, whose DPI the caller has set to 96 × screen scale × zoom; `w`, `h` are the layout
/// size in page px. `help_font`: the (family, weight) the readout's second line uses when help shows a font.
pub fn draw(rt: &ID2D1RenderTarget, fonts: &Fonts, p: &Palette, m: &Model, help_font: Option<(&str, u32)>, w: f32, h: f32) -> Result<()> {
    let c = Ctx { rt, fonts, p };
    unsafe {
        rt.BeginDraw();
        tube(&c, w, h);
        crate::settingsctl::clear_hits();
        let hh = header(&c, m, w);
        readout(&c, &m.readout, help_font, hh + 8.0, w);
        crate::settingsctl::draw_band(&c, m, hh + 8.0 + 114.0 + 8.0, w);
        footer(&c, w, h);
        scanlines(&c, w, h);
        rt.EndDraw(None, None)
    }
}

// ---------------------------------------------------------------- targets: a PNG, a window

/// scale-to-fit: the zoom for a client area `client_h` physical px tall at `scale`
pub fn zoom(client_h: f32, scale: f32) -> f32 { ((client_h / scale) / NEED).clamp(0.35, 1.0) }

struct Soft { wic: IWICImagingFactory, bmp: IWICBitmap, rt: ID2D1RenderTarget, pw: u32, ph: u32, s: f32 }

fn soft(pw: u32, ph: u32, scale: f32) -> Result<Soft> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bmp = wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let rt = factory.CreateWicBitmapRenderTarget(&bmp, &D2D1_RENDER_TARGET_PROPERTIES::default())?;
        let s = scale * zoom(ph as f32, scale);
        rt.SetDpi(96.0 * s, 96.0 * s);
        Ok(Soft { wic, bmp, rt: rt.into(), pw, ph, s })
    }
}

fn paint(sf: &Soft, fonts: &Fonts, p: &Palette, m: &Model) -> Result<()> {
    let hf = m.readout.font_key.as_deref().and_then(|k| p.fontmap.iter().find(|(n, _)| n == k)).map(|(_, (f, w))| (f.as_str(), *w));
    draw(&sf.rt, fonts, p, m, hf, sf.pw as f32 / sf.s, sf.ph as f32 / sf.s)
}

fn save_png(sf: &Soft, path: &str) -> Result<()> {
    unsafe {
        let stream = sf.wic.CreateStream()?;
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        stream.InitializeFromFilename(PCWSTR(wide.as_ptr()), 0x4000_0000)?;   // GENERIC_WRITE
        let enc = sf.wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        frame.SetSize(sf.pw, sf.ph)?;
        let mut fmt = GUID_WICPixelFormat32bppPBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WriteSource(&sf.bmp, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
    }
    Ok(())
}

/// the model the frame shows before the feed answers: what the page shows at start
fn start_model(args: &[String]) -> Model {
    let mut m = Model::new();
    if args.iter().any(|a| a == "--loaded") {   // as after the feed answered: the settings in, the lamp green, the theme's help on show
        let wp = crate::server::wallpaper_dir(args);
        if let Ok(sch) = crate::settings::Schema::from_file(&wp.join("looks.js")) {
            let reply = sch.window(&crate::json::Json::Obj(vec![]), &[], false);
            if m.load(&reply) {
                if let Some(t) = crate::arg(args, "--theme") { crate::settings::set(&mut m.s, "theme", crate::json::Json::Str(t)); }
                m.led_feed = Led::Green; m.help(Some("theme")); return m; }
        }
    }
    m.readout = Readout { l1: crate::arg(args, "--l1").unwrap_or_else(|| "CONNECTING…".into()), l2: crate::arg(args, "--l2").unwrap_or_default(), bad: false, font_key: None };
    m
}

fn palette(args: &[String]) -> std::result::Result<(Fonts, Palette), String> {
    let wp = crate::server::wallpaper_dir(args);
    let looks = crate::looks::Looks::load(&wp.join("looks.js"))?;
    let theme = crate::arg(args, "--theme").unwrap_or_else(|| "phosphor".into());
    let fonts = Fonts::load(&wp).map_err(|e| e.to_string())?;
    // one palette per theme, for the swatches on the drum
    let swatches = looks.all.get("themes").entries().iter().map(|(n, _)| (n.to_string(), wear(&looks.all, n))).collect();
    crate::settingsctl::set_swatches(swatches);
    Ok((fonts, wear(&looks.all, &theme)))
}

/// `--hover knob:palette` / `--focus fader:0`: the control the shot pretends the pointer or keyboard is on
fn id_of(s: &str) -> Option<Id> {
    let (k, v) = s.split_once(':').unwrap_or((s, ""));
    Some(match k {
        "resetall" => Id::ResetAll, "feedback" => Id::Feedback, "sound" => Id::Sound, "pause" => Id::Pause, "drum" => Id::Drum,
        "label" => Id::Label, "knob" => Id::Knob(v.into()), "fader" => Id::Fader(v.parse().ok()?), "switch" => Id::Switch(v.parse().ok()?),
        _ => return None,
    })
}

/// `settings --shot FILE [--theme NAME] [--width PX] [--height PX] [--scale N] [--l1 TEXT] [--l2 TEXT]`
pub fn shot(args: &[String], path: &str) -> std::result::Result<(), String> {
    let e = |e: Error| e.to_string();
    let num = |k: &str, d: f32| crate::arg(args, k).and_then(|s| s.parse::<f32>().ok()).unwrap_or(d);
    let scale = num("--scale", 1.0);
    let (pw, ph) = ((num("--width", 560.0) * scale).round() as u32, (num("--height", NEED) * scale).round() as u32);
    let (fonts, p) = palette(args)?;
    let sf = soft(pw, ph, scale).map_err(e)?;
    crate::settingsctl::preview(crate::arg(args, "--hover").and_then(|s| id_of(&s)), crate::arg(args, "--focus").and_then(|s| id_of(&s)));
    crate::settingsctl::set_env(0.0, false);   // a still frame: the cursor solid, no slide
    paint(&sf, &fonts, &p, &start_model(args)).map_err(e)?;
    save_png(&sf, path).map_err(e)
}

use std::cell::{Cell, RefCell};
use crate::settingsmodel::FeedClient;
thread_local! {
    static WIN: RefCell<Option<(Soft, Fonts, Palette, Model)>> = const { RefCell::new(None) };
    /// the live feed (None in a test run) and when the window opened (the model's clock)
    static NET: RefCell<Option<(FeedClient, std::time::Instant)>> = const { RefCell::new(None) };
    /// hold-to-peek: window opacity now, where it is heading, and ms to wait before it starts
    static PEEK: Cell<(f32, f32, i32)> = const { Cell::new((1.0, 1.0, 0)) };
    static TRACKING: Cell<bool> = const { Cell::new(false) };
}
const TIMER_END: usize = 1;
const TIMER_CLOCK: usize = 2;
const TIMER_PEEK: usize = 3;
const TIMER_BLINK: usize = 4;
const TIMER_ANIM: usize = 5;
const PEEK_LOW: f32 = 0.12;

/// the window's own clock for blinking and sliding (the model's clock stands still in a test run)
fn clock_ms() -> f64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Windows' "show animations" switch (Settings, Accessibility, Visual effects): off means reduced motion
fn reduced_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut on = BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    !on.as_bool()
}

/// the text on the clipboard, capped (the label box takes 80 characters, so a few thousand is plenty to read)
fn clipboard_text(h: HWND) -> Option<String> {
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    unsafe {
        OpenClipboard(h).ok()?;
        let mut out = None;
        if let Ok(hd) = GetClipboardData(13) {   // CF_UNICODETEXT
            let g = windows::Win32::Foundation::HGLOBAL(hd.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while n < 4096 && *p.add(n) != 0 { n += 1; }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

fn now_ms() -> f64 { NET.with(|n| n.borrow().as_ref().map(|(_, t)| t.elapsed().as_secs_f64() * 1000.0).unwrap_or(0.0)) }

/// the first answer from the feed: the settings in, the lamp green, the theme's help on show, then follow every 3 s
fn first_load(model: &mut Model, api: &mut FeedClient, now: f64) {
    use crate::settingsmodel::Api;
    match api.get() {
        Ok(reply) if model.load(&reply) => { model.led_feed = Led::Green; model.help(Some("theme")); model.start_follow(now); }
        Ok(_) => model.readout = Readout { l1: "NO CONNECTION".into(), l2: "The feed gave an answer the window could not read.".into(), bad: true, font_key: None },
        Err(e) => { model.led_feed = Led::Red; model.readout = Readout { l1: "NO CONNECTION".into(), l2: e, bad: true, font_key: None }; }
    }
}

/// what the controls asked of the window; then repaint
/// Play what the model queued (the last one wins, since a new sound cuts the old) and keep the on/off choice saved.
fn flush_sound(model: &mut Model) {
    thread_local! { static SAVED: Cell<Option<bool>> = const { Cell::new(None) }; }
    if let Some(s) = model.take_sounds().pop() { crate::settingssound::play(s); }
    if SAVED.with(|c| c.replace(Some(model.muted))).is_some_and(|was| was != model.muted) { crate::settingssound::save_muted(model.muted); }
}

unsafe fn after(h: HWND, act: crate::settingsctl::Act, model: &mut Model) {
    use crate::settingsctl::{Act, Peek, take_peek};
    match act {
        Act::ResetAll => NET.with(|n| { if let Some((api, t)) = n.borrow_mut().as_mut() { model.press_reset_all(t.elapsed().as_secs_f64() * 1000.0, api); } }),
        Act::Feedback => crate::settingshost::feedback(),
        _ => {}
    }
    flush_sound(model);
    unsafe {
        if act != Act::None { let _ = InvalidateRect(h, None, false); }
        if let Some(p) = take_peek() {
            PEEK.with(|c| { let (cur, _, _) = c.get(); c.set(match p { Peek::Begin(d) => (cur, PEEK_LOW, d as i32), Peek::End => (cur, 1.0, 0) }); });
            SetTimer(h, TIMER_PEEK, 20, None);
        }
    }
}

unsafe fn peek_step(h: HWND) {
    let (cur, to, wait) = PEEK.with(|c| c.get());
    if wait > 0 { PEEK.with(|c| c.set((cur, to, wait - 20))); return; }
    let step = (1.0 - PEEK_LOW) / 7.0;
    let next = if cur < to { (cur + step).min(to) } else { (cur - step).max(to) };
    PEEK.with(|c| c.set((next, to, 0)));
    unsafe {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), (next * 255.0).round() as u8, LWA_ALPHA);
        if next == to { let _ = KillTimer(h, TIMER_PEEK); }
    }
}

fn lxy(l: LPARAM) -> (i32, i32) { ((l.0 & 0xffff) as i16 as i32, ((l.0 >> 16) & 0xffff) as i16 as i32) }

/// run an input handler on the model (pointer in CSS px), then act on what it asks
unsafe fn with_model(h: HWND, f: impl FnOnce(&mut Model, f32) -> crate::settingsctl::Act) {
    WIN.with(|s| {
        if let Some((sf, _, _, model)) = s.borrow_mut().as_mut() {
            let act = f(model, sf.s);
            unsafe { after(h, act, model); }
        }
    });
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use crate::settingsctl as ctl;
    use windows::Win32::UI::Input::KeyboardAndMouse as km;
    unsafe {
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(h, &mut ps);
                WIN.with(|s| {
                    if let Some((sf, fonts, p, model)) = s.borrow().as_ref() {
                        crate::settingsctl::set_env(clock_ms(), reduced_motion());
                        let _ = paint(sf, fonts, p, model);
                        let area = WICRect { X: 0, Y: 0, Width: sf.pw as i32, Height: sf.ph as i32 };
                        if let Ok(lock) = sf.bmp.Lock(&area, WICBitmapLockRead.0 as u32) {
                            let (mut size, mut ptr) = (0u32, std::ptr::null_mut());
                            if lock.GetDataPointer(&mut size, &mut ptr).is_ok() {
                                let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER {
                                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: sf.pw as i32, biHeight: -(sf.ph as i32), biPlanes: 1,
                                    biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                                SetDIBitsToDevice(hdc, 0, 0, sf.pw, sf.ph, 0, 0, 0, sf.ph, ptr as *const _, &info, DIB_RGB_COLORS);
                            }
                        }
                    }
                });
                let _ = EndPaint(h, &ps);
                // a slide in progress repaints every 16 ms until it lands
                if ctl::animating() { SetTimer(h, TIMER_ANIM, 16, None); } else { let _ = KillTimer(h, TIMER_ANIM); }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEMOVE => {
                if !TRACKING.with(|t| t.replace(true)) {
                    let mut te = km::TRACKMOUSEEVENT { cbSize: std::mem::size_of::<km::TRACKMOUSEEVENT>() as u32, dwFlags: km::TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = km::TrackMouseEvent(&mut te);
                }
                let (x, y) = lxy(l);
                with_model(h, |m, s| ctl::on_move(m, x as f32 / s, y as f32 / s, now_ms()));
                LRESULT(0)
            }
            0x02A3 => {   // WM_MOUSELEAVE
                TRACKING.with(|t| t.set(false));
                with_model(h, |_, _| ctl::on_leave());
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let _ = km::SetFocus(h);
                km::SetCapture(h);
                let (x, y) = lxy(l);
                with_model(h, |m, s| ctl::on_down(m, x as f32 / s, y as f32 / s, now_ms()));
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let _ = km::ReleaseCapture();
                let (x, y) = lxy(l);
                with_model(h, |m, s| ctl::on_up(m, x as f32 / s, y as f32 / s, now_ms()));
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                let (x, y) = lxy(l);
                with_model(h, |m, s| ctl::on_dbl(m, x as f32 / s, y as f32 / s, now_ms()));
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let dir = if ((w.0 >> 16) as u16 as i16) > 0 { 1 } else { -1 };
                let (sx, sy) = lxy(l);   // the wheel reports screen pixels
                let mut pt = POINT { x: sx, y: sy };
                let _ = ScreenToClient(h, &mut pt);
                with_model(h, |m, s| ctl::on_wheel(m, pt.x as f32 / s, pt.y as f32 / s, dir, now_ms()));
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let shift = km::GetKeyState(km::VK_SHIFT.0 as i32) < 0;
                with_model(h, |m, _| ctl::on_key(m, w.0 as u32, shift, now_ms()));
                LRESULT(0)
            }
            WM_CHAR => {
                if w.0 == 0x16 {   // Ctrl+V
                    if ctl::label_focused() { if let Some(t) = clipboard_text(h) { with_model(h, |m, _| ctl::on_paste(m, &t, now_ms())); } }
                } else if let Some(ch) = char::from_u32(w.0 as u32) { with_model(h, |m, _| ctl::on_char(m, ch, now_ms())); }
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                with_model(h, |m, _| { ctl::on_blur(m); ctl::Act::Redraw });
                LRESULT(0)
            }
            WM_TIMER => {
                match w.0 {
                    TIMER_CLOCK => WIN.with(|s| {
                        if let Some((_, _, _, model)) = s.borrow_mut().as_mut() {
                            NET.with(|n| { if let Some((api, t)) = n.borrow_mut().as_mut() { model.tick(t.elapsed().as_secs_f64() * 1000.0, api); } });
                            flush_sound(model);
                            let _ = InvalidateRect(h, None, false);
                        }
                    }),
                    TIMER_PEEK => peek_step(h),
                    TIMER_BLINK => { if !IsIconic(h).as_bool() { let _ = InvalidateRect(h, None, false); } }
                    TIMER_ANIM => { let _ = InvalidateRect(h, None, false); }
                    TIMER_END => PostQuitMessage(0),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// `settings --native [--theme NAME] [--seconds N]`: the frame in a window (the controls from 7d), drawn with
/// Direct2D into a bitmap and blitted with GDI, the 25 MB path measured in 7a. Since 7g this is `glitchwall settings`
/// (`--native` is still accepted and does nothing).
pub fn run_window(args: &[String]) -> std::result::Result<(), String> {
    let e = |e: Error| e.to_string();
    let seconds: u32 = crate::arg(args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(0);
    let real = !args.iter().any(|a| a == "--loaded");
    if real && crate::corner::bring_settings_forward() { return Ok(()); }   // one window at a time
    crate::desk::dpi_aware();
    unsafe { let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!("glitchwall.settings")); }
    let (fonts, p) = palette(args)?;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst = GetModuleHandleW(None).map_err(e)?;
        let class = w!("glitchwall-settings-native");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class,
                                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), style: CS_DBLCLKS, ..Default::default() });
        let (work, dpi_scale) = crate::settingshost::screen_at_cursor();   // the screen the mouse is on
        let scale = dpi_scale as f32;
        let (x, y, ww, wh) = crate::settingshost::place(work, dpi_scale);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(WS_EX_LAYERED, class, w!("glitchwall settings"), style, x, y, ww, wh,
                                   HWND::default(), HMENU::default(), inst, None).map_err(e)?;
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let sf = soft((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32, scale).map_err(e)?;
        WIN.with(|s| *s.borrow_mut() = Some((sf, fonts, p, { let mut m = start_model(args); m.muted = crate::settingssound::load_muted(); m })));
        crate::settingshost::set_icon(hwnd, &crate::server::wallpaper_dir(args).join("glitchwall.ico"));
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);   // for hold-to-peek
        // the real feed, unless this is a test run (`--loaded` shows a canned model)
        if !args.iter().any(|a| a == "--loaded") {
            let wallpaper = crate::server::wallpaper_dir(args);
            let schema = crate::settings::Schema::from_file(&wallpaper.join("looks.js"))?;
            let port = crate::cli::load(&schema).get("port").num().unwrap_or(crate::settings::DEFAULT_PORT as f64) as u16;
            let key = crate::cli::make_key().ok_or("could not make the feed key")?;
            crate::settingshost::feed_up(&schema, port)?;
            let mut api = FeedClient::new(port, &key, crate::settingshost::feed_is_ours)?;
            let t0 = std::time::Instant::now();
            WIN.with(|s| { if let Some((_, _, _, m)) = s.borrow_mut().as_mut() { first_load(m, &mut api, 0.0); } });
            NET.with(|n| *n.borrow_mut() = Some((api, t0)));
            SetTimer(hwnd, TIMER_CLOCK, 100, None);
        }
        if !reduced_motion() { SetTimer(hwnd, TIMER_BLINK, 550, None); }   // the cursors blink; with reduced motion they stay solid
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        if seconds > 0 { SetTimer(hwnd, TIMER_END, seconds * 1000, None); }
        let mut m = MSG::default();
        while GetMessageW(&mut m, HWND::default(), 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
        WIN.with(|s| *s.borrow_mut() = None);
        NET.with(|n| *n.borrow_mut() = None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::Looks;
    use std::path::Path;

    fn looks() -> Json { Looks::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../wallpaper/looks.js")).unwrap().all }
    fn near(a: Color, hexs: &str) -> bool { let b = hex(hexs); (0..3).all(|i| (a[i] - b[i]).abs() < 0.002) }

    #[test]
    fn phosphor_is_the_default_tube() {
        let p = wear(&looks(), "phosphor");
        assert!(near(p.bg, "#010401") && near(p.ph, "#5dff7a") && near(p.ph_dim, "#2c8f41") && near(p.amber, "#ffb000"));
        assert_eq!(p.display.0, "VT323");
        assert_eq!(p.mono.0, "Departure Mono");
        assert!(p.glow.is_some());
        assert!((p.ph_line[3] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_dark_theme_borrows_its_ink_and_background() {
        let all = looks();
        let t = all.get("themes").get("neon");
        let p = wear(&all, "neon");
        assert!(near(p.bg, t.get("bg").str().unwrap()) && near(p.ph, t.get("ink").str().unwrap()));
        assert!(p.glow.is_some());
    }

    #[test]
    fn orb_wears_its_accent_and_fixed_dim_red() {
        let all = looks();
        let t = all.get("themes").get("orb");
        let p = wear(&all, "orb");
        assert!(near(p.ph, t.get("acc").str().unwrap()) && near(p.ph_hi, "#ff9d94") && near(p.ph_dim, "#a8302a"));
        assert!(near(p.amber, t.get("ink").str().unwrap()));
        assert_eq!(p.display.0, "Chakra Petch");
        assert_eq!(p.mono.0, "DM Mono");
    }

    #[test]
    fn light_themes_lose_the_glow_and_most_of_the_scanlines() {
        let all = looks();
        for name in ["newsprint", "fieldops", "duplicator", "sleeve", "notebook", "oracle"] {
            let p = wear(&all, name);
            assert!(p.glow.is_none(), "{name} should have no glow");
            assert!((p.scan[3] - 0.04).abs() < 1e-6, "{name}");
            let t = all.get("themes").get(name);
            assert!(near(p.module, t.get("surface").str().unwrap_or_else(|| t.get("bg").str().unwrap())), "{name}");
        }
    }

    #[test]
    fn the_dim_colour_always_reads_against_the_glass() {
        let all = looks();
        for (name, t) in all.get("themes").entries() {
            let p = wear(&all, name);
            if name == "orb" || name == "phosphor" { continue; }
            let surface = t.get("surface").str().or(t.get("bg").str()).unwrap_or("#000000");
            let ink = hex(t.get("ink").str().unwrap_or("#000000"));
            // either some muted colour passes the 3:1 rule, or the dim colour falls back to the ink itself
            assert!(contrast(p.ph_dim, hex(surface)) >= 3.0 || p.ph_dim == ink, "{name}");
        }
    }

    #[test]
    fn zoom_shrinks_only_on_short_screens() {
        assert_eq!(zoom(1050.0, 1.0), 1.0);
        assert_eq!(zoom(2000.0, 1.0), 1.0);
        assert!((zoom(525.0, 1.0) - 0.5).abs() < 1e-6);
        assert_eq!(zoom(100.0, 1.0), 0.35);
    }
}
