//! Piece 7d: the native settings window's controls. The theme drum, the knobs, faders, switches and the label
//! field are drawn here (every number is the page's, in CSS px), and the mouse, wheel and keyboard are turned into
//! calls on the 7b `Model` (which is what talks to the feed). Drawing registers each control's rectangle as it goes
//! (immediate mode), so the next click is tested against what was last painted.
//! Backdrop stills are a plain dark strip for now (they need the renderer's GPU device; see docs/native-plan.md, 7d).

use std::cell::RefCell;

use crate::json::Json;
use crate::looks::{with_alpha, Color};
use crate::settingsface::{layout, width, Adjust, Ctx, Palette, Run};
use crate::settingsmodel::{Model, FADERS, SWITCHES};
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Id {
    ResetAll, Feedback, Sound, Pause, Drum, DrumItem(usize), Knob(String), Fader(usize), Switch(usize), Default(String), Label,
}

/// What the window must do after an input: repaint, or something only it can do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Act { None, Redraw, ResetAll, Feedback }

/// Hold-to-peek: the window fades out while a control is held, so the wallpaper behind shows the change.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Peek { Begin(u32), End }

enum Drag { Fader(usize, [f32; 4]), Knob(String, f32, i32) }

#[derive(Default)]
struct Ui {
    hits: Vec<(Id, [f32; 4])>,
    hover: Option<Id>,
    focus: Option<Id>,
    focus_visible: bool,
    drag: Option<Drag>,
    swatches: Vec<(String, Palette)>,
    peek: Option<Peek>,
    /// the animation clock (ms) and whether the system asks for less motion; set before each paint
    clock: f64,
    reduced: bool,
    /// label box: caret (in chars), when the last key was typed, and where each caret position sits (x from the text's start)
    caret: usize,
    caret_t: f64,
    label_x: Vec<f32>,
    label_left: f32,
    /// drum: the selected item last drawn, how far the strip still has to slide at `shift_t0`
    drum_si: Option<usize>,
    shift0: f32,
    shift_t0: f64,
}

thread_local! { static UI: RefCell<Ui> = RefCell::new(Ui::default()); }

pub(crate) fn clear_hits() { UI.with(|u| u.borrow_mut().hits.clear()); }
pub(crate) fn set_swatches(s: Vec<(String, Palette)>) { UI.with(|u| u.borrow_mut().swatches = s); }
pub(crate) fn take_peek() -> Option<Peek> { UI.with(|u| u.borrow_mut().peek.take()) }
/// Pretend the pointer is over, or the keyboard is on, a control (for `--shot --hover/--focus`).
pub(crate) fn preview(hover: Option<Id>, focus: Option<Id>) {
    UI.with(|u| { let mut u = u.borrow_mut(); u.hover = hover; u.focus_visible = focus.is_some(); u.focus = focus; });
}

fn is_focus(id: &Id) -> bool { UI.with(|u| u.borrow().focus.as_ref() == Some(id)) }
fn is_hot(id: &Id) -> bool { UI.with(|u| { let u = u.borrow(); u.hover.as_ref() == Some(id) || u.focus.as_ref() == Some(id) }) }

/// Register a control's rectangle, and draw its focus ring when the keyboard is on it.
pub(crate) fn reg(c: &Ctx, id: Id, x: f32, y: f32, w: f32, h: f32, off: f32) {
    let ring = UI.with(|u| {
        let mut u = u.borrow_mut();
        u.hits.push((id.clone(), [x, y, w, h]));
        u.focus_visible && u.focus.as_ref() == Some(&id)
    });
    if ring { dashed(c, x - off, y - off, w + 2.0 * off, h + 2.0 * off); }
}

fn dashed(c: &Ctx, x: f32, y: f32, w: f32, h: f32) {
    let col = c.p.ph_hi;
    let mut t = 0.0;
    while t < w { let l = 3.0f32.min(w - t); c.line(x + t, y, l, 1.0, col); c.line(x + t, y + h - 1.0, l, 1.0, col); t += 6.0; }
    let mut t = 0.0;
    while t < h { let l = 3.0f32.min(h - t); c.line(x, y + t, 1.0, l, col); c.line(x + w - 1.0, y + t, 1.0, l, col); t += 6.0; }
}

// ---------------------------------------------------------------- the pure rules (tested below)

/// A knob turned `d` notches: clamped at the ends, or wrapped round (a click).
pub(crate) fn knob_idx(cur: usize, len: usize, d: i32, wrap: bool) -> usize {
    if len == 0 { return 0; }
    let n = len as i32;
    if wrap { (((cur as i32 + d) % n + n) % n) as usize } else { (cur as i32 + d).clamp(0, n - 1) as usize }
}

pub(crate) fn fader_clamp(v: f64, lo: f64, hi: f64) -> f64 { v.round().clamp(lo, hi) }

/// The value under pointer x on a track `left`, `w` wide (the cap travels 4px in from each end).
pub(crate) fn fader_at(x: f32, left: f32, w: f32, lo: f64, hi: f64) -> f64 {
    let f = ((x - left - 4.0) / (w - 8.0)).clamp(0.0, 1.0) as f64;
    fader_clamp(lo + f * (hi - lo), lo, hi)
}

pub(crate) fn fader_page(lo: f64, hi: f64) -> f64 { (((hi - lo) / 5.0).round()).max(1.0) }

/// Where drum item `j` sits relative to the selected one `si`, the short way round.
#[cfg(test)]
pub(crate) fn drum_offset(j: usize, si: usize, n: usize) -> i32 {
    let n = n as i32;
    let mut d = ((j as i32 - si as i32) % n + n) % n;
    if d > n / 2 { d -= n; }
    d
}

// ---------------------------------------------------------------- time, blink, motion

pub(crate) const BLINK_MS: f64 = 550.0;
pub(crate) const SLIDE_MS: f64 = 220.0;

/// Tell the controls what time it is and whether motion is allowed (before each paint).
pub(crate) fn set_env(clock_ms: f64, reduced: bool) { UI.with(|u| { let mut u = u.borrow_mut(); u.clock = clock_ms; u.reduced = reduced; }); }

/// the cursor blocks' phase: lit for 550 ms, dark for 550 ms, always lit when motion is reduced
pub(crate) fn blink_phase(clock: f64, reduced: bool) -> bool { reduced || ((clock / BLINK_MS) as u64) % 2 == 0 }
pub(crate) fn blink_on() -> bool { UI.with(|u| { let u = u.borrow(); blink_phase(u.clock, u.reduced) }) }
/// the label's caret stays solid while typing, then blinks with the brand cursor
fn caret_on() -> bool { UI.with(|u| { let u = u.borrow(); u.reduced || u.clock - u.caret_t < BLINK_MS || blink_phase(u.clock, false) }) }
fn typed() { UI.with(|u| { let mut u = u.borrow_mut(); u.caret_t = u.clock; }); }

/// Is the drum still sliding? (the window keeps a fast timer running while so)
pub(crate) fn animating() -> bool { UI.with(|u| { let u = u.borrow(); u.shift0 != 0.0 && u.clock - u.shift_t0 < SLIDE_MS }) }

pub(crate) fn ease_out(t: f64) -> f64 { let t = t.clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(3) }

/// Where an item sits, in drum steps from the middle, when the strip still has `shift` steps to slide (wraps to -n/2..n/2).
pub(crate) fn drum_rel(j: usize, si: usize, n: usize, shift: f32) -> f32 {
    let n = n as f32;
    (j as f32 - si as f32 + shift + n / 2.0).rem_euclid(n) - n / 2.0
}

/// The shift to start from when the selection moves `old` -> `new`, given the shift still left over from before.
pub(crate) fn drum_retarget(old: usize, new: usize, cur: f32) -> f32 { new as f32 - old as f32 + cur }

/// scale and opacity of an item `a` steps from the middle: 0.85 / 0.5 / 0.28 on the steps, fading out past two
pub(crate) fn drum_look(a: f32) -> (f32, f32) {
    let a = a.abs();
    let alpha = if a <= 1.0 { 0.85 + (0.5 - 0.85) * a } else if a <= 2.0 { 0.5 + (0.28 - 0.5) * (a - 1.0) } else { (0.28 * (1.0 - (a - 2.0) / 0.6)).max(0.0) };
    (1.0 - a.min(3.0) * 0.1, alpha)
}

// ---------------------------------------------------------------- the label's text editor

pub(crate) const LABEL_MAX: usize = 80;

/// Clean typed or pasted text for the label: no control characters (a newline ends a paste), never more than `room` characters.
pub(crate) fn clean_label_input(s: &str, room: usize) -> String {
    s.chars().take_while(|c| *c != '\n' && *c != '\r').filter(|c| !c.is_control()).take(room).collect()
}

/// A label being edited: `t` and a caret between characters (an index in 0..=len).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LabelEdit { pub t: Vec<char>, pub caret: usize }

impl LabelEdit {
    pub fn new(s: &str, caret: usize) -> Self {
        let t: Vec<char> = s.chars().filter(|c| !c.is_control()).take(LABEL_MAX).collect();
        let caret = caret.min(t.len());
        LabelEdit { t, caret }
    }
    pub fn text(&self) -> String { self.t.iter().collect() }
    /// returns whether anything changed
    pub fn insert(&mut self, s: &str) -> bool {
        let add: Vec<char> = clean_label_input(s, LABEL_MAX.saturating_sub(self.t.len())).chars().collect();
        if add.is_empty() { return false; }
        let n = add.len();
        self.t.splice(self.caret..self.caret, add);
        self.caret += n;
        true
    }
    pub fn backspace(&mut self) -> bool { if self.caret == 0 { return false; } self.caret -= 1; self.t.remove(self.caret); true }
    pub fn delete(&mut self) -> bool { if self.caret >= self.t.len() { return false; } self.t.remove(self.caret); true }
    pub fn left(&mut self) { self.caret = self.caret.saturating_sub(1); }
    pub fn right(&mut self) { self.caret = (self.caret + 1).min(self.t.len()); }
    pub fn home(&mut self) { self.caret = 0; }
    pub fn end(&mut self) { self.caret = self.t.len(); }
}

/// the caret position nearest to a click `x` px from the text's start, given where each position sits
pub(crate) fn caret_at(xs: &[f32], x: f32) -> usize {
    let mut best = (0usize, f32::MAX);
    for (i, px) in xs.iter().enumerate() { let d = (px - x).abs(); if d < best.1 { best = (i, d); } }
    best.0
}

/// UTF-16 length of the first `n` characters (DirectWrite counts in UTF-16 units)
pub(crate) fn utf16_len(t: &str, n: usize) -> u32 { t.chars().take(n).map(|c| c.len_utf16() as u32).sum() }

/// x of the caret before UTF-16 unit `pos` in a layout
fn caret_x(l: &windows::Win32::Graphics::DirectWrite::IDWriteTextLayout, pos: u32) -> f32 {
    let (mut x, mut y, mut m) = (0.0f32, 0.0f32, Default::default());
    unsafe { let _ = l.HitTestTextPosition(pos, false, &mut x, &mut y, &mut m); }
    x
}

fn label_edit(m: &Model) -> LabelEdit {
    let caret = UI.with(|u| u.borrow().caret);
    LabelEdit::new(m.text_of("label").unwrap_or(""), caret)
}
fn label_store(m: &mut Model, e: &LabelEdit, now: f64, flush: bool) {
    UI.with(|u| u.borrow_mut().caret = e.caret);
    typed();
    let t = e.text();
    if m.text_of("label") != Some(t.as_str()) { m.set("label", Json::Str(t), flush, now); }
}

// ---------------------------------------------------------------- drawing

const IX: f32 = 25.0;

fn disp<'a>(c: &'a Ctx, size: f32, ls: f32) -> Run<'a> {
    Run { fam: &c.p.display.0, weight: c.p.display.1, size, adjust: Adjust::Cap(0.56), ls: size * ls, lh: size * 1.2, maxw: 4000.0, wrap: false, ellipsis: false }
}

fn text(c: &Ctx, run: &Run, t: &str, x: f32, y: f32, col: Color, glow: bool) -> f32 {
    match layout(c.fonts, run, t) { Ok(l) => { c.put(&l, x, y, col, glow); width(&l) } Err(_) => 0.0 }
}

/// text centred on `cx`, in a line box `h` high starting at `top`
fn ctext(c: &Ctx, run: &Run, t: &str, cx: f32, top: f32, h: f32, col: Color, glow: bool) {
    if let Ok(l) = layout(c.fonts, run, t) { c.put(&l, cx - width(&l) / 2.0, top + (h - run.lh) / 2.0, col, glow); }
}

fn module(c: &Ctx, m: &Model, top: f32, h: f32, w: f32, title: &str, group: Option<&str>) {
    let p = c.p;
    c.boxed(12.0, top, w - 24.0, h, 4.0, p.ph_line, Some(p.module), None);
    text(c, &c.mono(9.0, 0.3, 1.0), "\u{203a}", 25.0, top + 9.5, p.ph_dim, false);
    text(c, &c.mono(9.0, 0.3, 1.0), title, 41.0, top + 9.5, p.ph_dim, false);
    if let Some(g) = group {
        let run = c.mono(9.0, 0.12, 1.0);
        if let Ok(l) = layout(c.fonts, &run, "DEFAULT") {
            let tw = width(&l);
            let (bw, bh) = (tw + 16.0, 17.0);
            let x = w - 12.0 - 8.0 - bw;
            reg(c, Id::Default(g.to_string()), x, top + 4.0, bw, bh, 2.0);
            let live = m.group_live(g);
            let col = with_alpha(if live { p.ph } else { p.ph_dim }, if live { 1.0 } else { 0.45 });
            c.boxed(x, top + 4.0, bw, bh, 2.0, col, None, None);
            c.put(&l, x + 8.0, top + 4.0 + (bh - run.lh) / 2.0, col, false);
        }
    }
}

fn theme_module(c: &Ctx, m: &Model, top: f32, w: f32) -> f32 {
    let p = c.p;
    module(c, m, top, 114.0, w, "THEME", None);
    let (x, y, dw) = (IX, top + 24.0, w - 50.0);
    reg(c, Id::Drum, x, y, dw, 54.0, 3.0);
    c.boxed(x, y, dw, 54.0, 2.0, p.ph_line, Some(p.glass), None);
    let names = m.choices("theme");
    let n = names.len();
    let si = m.text_of("theme").and_then(|t| names.iter().position(|x| x == t)).unwrap_or(0);
    let cx = x + dw / 2.0;
    // the strip slides to a new selection over 220 ms (the first placement and reduced motion just snap)
    let shift = UI.with(|u| {
        let mut u = u.borrow_mut();
        if let Some(old) = u.drum_si.filter(|o| *o != si && n > 0) {
            let cur = u.shift0 * (1.0 - ease_out((u.clock - u.shift_t0) / SLIDE_MS) as f32);
            u.shift0 = if u.reduced { 0.0 } else { drum_retarget(old, si, cur) };
            u.shift_t0 = u.clock;
        }
        u.drum_si = Some(si);
        if u.shift0 == 0.0 { 0.0 } else { u.shift0 * (1.0 - ease_out((u.clock - u.shift_t0) / SLIDE_MS) as f32) }
    });
    unsafe { c.rt.PushAxisAlignedClip(&D2D_RECT_F { left: x + 1.0, top: y + 1.0, right: x + dw - 1.0, bottom: y + 53.0 }, D2D1_ANTIALIAS_MODE_ALIASED); }
    for (j, name) in names.iter().enumerate() {
        let rel = drum_rel(j, si, n, shift);
        let a = rel.abs();
        if a > 2.6 { continue; }
        let (scale, alpha) = drum_look(a);
        let (iw, ih) = (124.0 * scale, 36.0 * scale);
        let (ix, iy) = (cx + rel * 118.0 - iw / 2.0, y + 9.0 + (36.0 - ih) / 2.0);
        let sw = UI.with(|u| u.borrow().swatches.iter().find(|(n, _)| n == name).map(|(_, p)| p.clone()));
        let (fill, edge, fam, weight) = match &sw {
            Some(s) => (s.bg, s.ph_line, s.display.0.clone(), s.display.1),
            None => (p.glass, p.ph_line, p.display.0.clone(), p.display.1),
        };
        reg(c, Id::DrumItem(j), ix, iy, iw, ih, 0.0);
        c.boxed(ix, iy, iw, ih, 2.0, with_alpha(edge, alpha), Some(with_alpha(fill, alpha)), None);
        let sel = a < 0.5;
        let ink = match &sw { Some(s) => if sel { s.ph } else { s.ph_dim }, None => if sel { p.ph } else { p.ph_dim } };
        let size = 22.0 * scale;
        let run = Run { fam: &fam, weight, size, adjust: Adjust::Cap(0.56), ls: size * 0.06, lh: size * 1.2, maxw: 4000.0, wrap: false, ellipsis: false };
        ctext(c, &run, &name.to_uppercase(), ix + iw / 2.0, iy, ih, with_alpha(ink, alpha), sel);
    }
    unsafe { c.rt.PopAxisAlignedClip(); }
    // the centre window
    c.boxed(cx - 66.0, y + 6.0, 132.0, 42.0, 2.0, p.ph, None, p.glow);
    let foot = disp(c, 16.0, 0.08);
    text(c, &foot, "< TURN >", x, y + 54.0 + 6.0, p.ph_dim, false);
    let pos = m.drum_pos();
    if let Ok(l) = layout(c.fonts, &foot, &pos) { c.put(&l, x + dw - width(&l), y + 54.0 + 6.0, p.ph_dim, false); }
    top + 114.0
}

fn knob(c: &Ctx, m: &Model, key: &str, label: &str, x: f32, y: f32, colw: f32) {
    let p = c.p;
    let id = Id::Knob(key.to_string());
    reg(c, id.clone(), x, y, colw, 68.0, 3.0);
    let hot = is_hot(&id);
    let (wx, wy) = (x, y + 21.0);
    let ww = colw - 8.0 - 3.0;
    let fill = if key == "rain" { Some(with_alpha([0.0, 0.0, 0.0, 1.0], 0.55)) } else { Some(p.glass) };
    c.boxed(wx, wy, ww, 44.0, 2.0, if hot { p.ph } else { p.ph_line }, fill, None);
    let cur = m.text_of(key).unwrap_or("");
    let shown = m.opt_name(key, cur).to_uppercase();
    let run = Run { maxw: ww - 8.0, ellipsis: true, ..disp(c, 18.0, 0.06) };
    ctext(c, &run, &shown, wx + ww / 2.0, wy, 44.0, p.ph, true);
    // the ridged wheel beside it
    let rx = x + colw - 8.0;
    c.boxed(rx, wy, 8.0, 44.0, 2.0, p.ph_dim, None, None);
    let mut ry = wy + 4.0;
    while ry < wy + 42.0 { c.line(rx + 1.0, ry, 6.0, 1.0, with_alpha(p.ph_dim, 0.6)); ry += 5.0; }
    let changed = m.differs(key);
    ctext(c, &c.mono(9.0, 0.12, 1.0), label, x + colw / 2.0, y + 3.0, 12.0, if changed || hot { p.ph } else { p.ph_dim }, changed);
}

/// A module of knobs, four to a row. Returns its bottom.
fn knob_module(c: &Ctx, m: &Model, top: f32, w: f32, title: &str, group: &str, strip: Option<&str>) -> f32 {
    let keys = m.group(group).to_vec();
    let rows = keys.len().div_ceil(4).max(1) as f32;
    let h = 25.0 + rows * 68.0 + (rows - 1.0) * 5.0 + 13.0;
    module(c, m, top, h, w, title, Some(group));
    let colw = (w - 50.0 - 24.0) / 4.0;
    for (i, k) in keys.iter().enumerate() {
        let (col, row) = ((i % 4) as f32, (i / 4) as f32);
        let label = match strip { Some(bg) => k.strip_prefix(&format!("{bg}_")).unwrap_or(k).to_uppercase().replace('_', " "), None => crate::settingsmodel::KNOBS.iter().find(|(kk, _)| kk == k).map(|(_, l)| l.to_string()).unwrap_or_else(|| k.to_uppercase()) };
        knob(c, m, k, &label, IX + col * (colw + 8.0), top + 25.0 + row * 73.0, colw);
    }
    top + h
}

fn ranges(m: &Model, key: &str) -> (f64, f64) {
    let r = crate::settings::get(&m.c, "ranges").map(|r| r.get(key)).and_then(|a| {
        let i = a.items();
        Some((i.first()?.num()?, i.get(1)?.num()?))
    });
    r.unwrap_or((0.0, 100.0))
}

fn fader_module(c: &Ctx, m: &Model, top: f32, w: f32) -> f32 {
    let p = c.p;
    let h = 124.0;
    module(c, m, top, h, w, "MOTION", Some("motion"));
    let colw = (w - 50.0 - 16.0) / 2.0;
    for (i, (key, label, _)) in FADERS.iter().enumerate() {
        let (x, y) = (IX + (i % 2) as f32 * (colw + 16.0), top + 25.0 + (i / 2) as f32 * 31.0);
        let hot_id = Id::Fader(i);
        let hot = is_hot(&hot_id);
        let changed = m.differs(key);
        text(c, &c.mono(9.0, 0.12, 1.0), label, x + 4.0, y + 7.0, if changed || hot { p.ph } else { p.ph_dim }, changed);
        let tw = colw - 50.0 - 30.0 - 14.0;
        let tx = x + 57.0;
        reg(c, hot_id, tx, y + 1.5, tw, 20.0, 3.0);
        let (lo, hi) = ranges(m, key);
        let v = m.val(key).and_then(|v| v.num()).unwrap_or(lo);
        let f = if hi > lo { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32 } else { 0.0 };
        c.boxed(tx + 4.0, y + 1.5 + 9.0, tw - 8.0, 2.0, 1.0, p.ph_dim, Some(p.ph_dim), None);
        let capx = tx + 4.0 + f * (tw - 8.0) - 5.0;
        c.boxed(capx, y + 1.5 + 2.0, 10.0, 16.0, 2.0, p.ph, Some(p.ph), p.glow);
        let vx = x + colw - 30.0;
        c.boxed(vx, y, 30.0, 23.0, 2.0, if hot { p.ph } else { p.ph_line }, Some(p.glass), None);
        ctext(c, &disp(c, 18.0, 0.0), &format!("{}", v.round() as i64), vx + 15.0, y, 23.0, p.ph, true);
    }
    top + h
}

fn feed_module(c: &Ctx, m: &Model, top: f32, w: f32) -> f32 {
    use windows::Win32::Graphics::Direct2D::{Common::D2D_POINT_2F, D2D1_ELLIPSE};
    let p = c.p;
    let h = 213.0;
    module(c, m, top, h, w, "FEED", Some("feed"));
    // mode / corner / masked: three knobs across
    let kw = (w - 50.0 - 16.0) / 3.0;
    for (i, (key, label)) in crate::settingsmodel::FEED_KNOBS.iter().enumerate() {
        knob(c, m, key, label, IX + i as f32 * (kw + 8.0), top + 25.0, kw);
    }
    let colw = (w - 50.0 - 40.0) / 6.0;
    let sy = top + 102.0;
    for (i, (key, label, _)) in SWITCHES.iter().enumerate() {
        let x = IX + i as f32 * (colw + 8.0);
        let id = Id::Switch(i);
        let on = m.val(key).is_some_and(crate::settings::truthy);
        reg(c, id.clone(), x, sy, colw, 58.0, 3.0);
        let hot = is_hot(&id);
        let cx = x + colw / 2.0;
        let ink = if on { p.ph } else { p.ph_dim };
        if let Ok(b) = c.brush(ink) {
            let lamp = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: sy + 3.0 + 4.5 }, radiusX: 4.0, radiusY: 4.0 };
            unsafe { if on { c.rt.FillEllipse(&lamp, &b); } else { c.rt.DrawEllipse(&lamp, &b, 1.0, None); } }
        }
        let (sx, y) = (cx - 20.0, sy + 18.0);
        c.boxed(sx, y, 40.0, 20.0, 10.0, ink, None, if on { p.glow } else { None });
        let lx = if on { sx + 23.0 } else { sx + 3.0 } + 6.0;
        if let Ok(b) = c.brush(ink) {
            unsafe { c.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: lx, y: y + 10.0 }, radiusX: 6.0, radiusY: 6.0 }, &b); }
        }
        ctext(c, &c.mono(9.0, 0.12, 1.0), label, cx, sy + 44.0, 11.0, if on || hot { p.ph } else { p.ph_dim }, on);
    }
    // the label row
    let ry = top + 172.0;
    let lab = c.mono(9.0, 0.12, 1.0);
    let lw = text(c, &lab, "LABEL", IX, ry + 9.0, p.ph_dim, false);
    let fx = IX + lw + 10.0;
    let fw = w - 24.0 - 13.0 - (fx - 12.0) + 1.0 - 12.0;
    let id = Id::Label;
    let focus = is_focus(&id);
    reg(c, id, fx, ry, fw, 27.0, 3.0);
    c.boxed(fx, ry, fw, 27.0, 2.0, if focus { p.ph } else { p.ph_line }, Some(p.glass), if focus { p.glow } else { None });
    let t = m.text_of("label").unwrap_or("").to_string();
    let run = disp(c, 19.0, 0.06);
    let tx = fx + 8.0;
    let inner = fw - 16.0;
    if let Ok(l) = layout(c.fonts, &run, &t) {
        let (n, caret) = (t.chars().count(), UI.with(|u| u.borrow().caret).min(t.chars().count()));
        // where each caret position sits, for clicks and the caret itself
        let xs: Vec<f32> = (0..=n).map(|i| caret_x(&l, utf16_len(&t, i))).collect();
        let cx = xs[caret];
        let scroll = if focus { (cx + 2.0 - inner).max(0.0) } else { 0.0 };
        UI.with(|u| { let mut u = u.borrow_mut(); u.label_x = xs; u.label_left = tx - scroll; });
        unsafe { c.rt.PushAxisAlignedClip(&D2D_RECT_F { left: fx + 6.0, top: ry + 1.0, right: fx + fw - 6.0, bottom: ry + 26.0 }, D2D1_ANTIALIAS_MODE_ALIASED); }
        c.put(&l, tx - scroll, ry + (27.0 - run.lh) / 2.0, p.ph, true);
        if focus && caret_on() { c.line(tx - scroll + cx + 1.0, ry + 5.0, 2.0, 17.0, p.ph); }
        unsafe { c.rt.PopAxisAlignedClip(); }
    }
    top + h
}

/// Everything under the readout; returns where the band ends.
pub(crate) fn draw_band(c: &Ctx, m: &Model, top: f32, w: f32) -> f32 {
    let mut t = theme_module(c, m, top, w) + 8.0;
    t = knob_module(c, m, t, w, "LOOK", "look", None) + 8.0;
    if m.has_options() {
        let bg = m.active_bg();
        let title = m.opts_title.to_uppercase();
        t = knob_module(c, m, t, w, &title, "options", bg.as_deref()) + 8.0;
    }
    t = fader_module(c, m, t, w) + 8.0;
    feed_module(c, m, t, w)
}

// ---------------------------------------------------------------- input

fn at(x: f32, y: f32) -> Option<(Id, [f32; 4])> {
    UI.with(|u| u.borrow().hits.iter().rev().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).cloned())
}

/// the help key a control shows in the readout
fn help_of(id: &Id, m: &Model) -> Option<String> {
    Some(match id {
        Id::ResetAll => "resetall".into(),
        Id::Feedback => return None,
        Id::Sound => "sound".into(),
        Id::Pause => "pause".into(),
        Id::Drum => "theme".into(),
        Id::DrumItem(j) => format!("theme:{}", m.choices("theme").get(*j)?),
        Id::Knob(k) => k.clone(),
        Id::Fader(i) => FADERS[*i].0.into(),
        Id::Switch(i) => SWITCHES[*i].0.into(),
        Id::Default(g) => format!("reset:{g}"),
        Id::Label => "label".into(),
    })
}

fn show_help(m: &mut Model, id: &Id) { if let Some(k) = help_of(id, m) { m.help(Some(&k)); } }

fn key_of(id: &Id) -> Option<String> {
    match id { Id::Knob(k) => Some(k.clone()), Id::Fader(i) => Some(FADERS[*i].0.into()), Id::Switch(i) => Some(SWITCHES[*i].0.into()), Id::Drum | Id::DrumItem(_) => Some("theme".into()), _ => None }
}

fn turn_knob(m: &mut Model, key: &str, d: i32, wrap: bool, now: f64) -> bool {
    let opts = m.choices(key);
    if opts.is_empty() { return false; }
    let cur = m.text_of(key).and_then(|t| opts.iter().position(|o| o == t)).unwrap_or(0);
    let next = knob_idx(cur, opts.len(), d, wrap);
    if next == cur && !wrap { return false; }
    m.set(key, Json::Str(opts[next].clone()), false, now);
    true
}

fn turn_drum(m: &mut Model, d: i32, now: f64) {
    let names = m.choices("theme");
    if names.is_empty() { return; }
    let cur = m.text_of("theme").and_then(|t| names.iter().position(|o| o == t)).unwrap_or(0);
    let n = names.len() as i32;
    let next = ((cur as i32 + d) % n + n) % n;
    m.set("theme", Json::Str(names[next as usize].clone()), true, now);
}

fn set_fader(m: &mut Model, i: usize, v: f64, now: f64) -> bool {
    let key = FADERS[i].0;
    let (lo, hi) = ranges(m, key);
    let v = fader_clamp(v, lo, hi);
    if m.val(key).and_then(|x| x.num()) == Some(v) { return false; }
    m.set(key, Json::Num(v), false, now);
    true
}

fn flip(m: &mut Model, i: usize, now: f64) {
    let key = SWITCHES[i].0;
    let cur = m.val(key).is_some_and(crate::settings::truthy);
    m.set(key, Json::Bool(!cur), true, now);
}

fn press(m: &mut Model, id: &Id, now: f64) -> Act {
    match id {
        Id::ResetAll => Act::ResetAll,
        Id::Feedback => Act::Feedback,
        Id::Sound => { m.muted = !m.muted; m.play(crate::settingsmodel::Sound::Clack); Act::Redraw }
        Id::Pause => { let p = m.paused(); m.set("paused", Json::Bool(!p), true, now); Act::Redraw }
        Id::Switch(i) => { flip(m, *i, now); Act::Redraw }
        Id::Knob(k) => { turn_knob(m, k, 1, true, now); Act::Redraw }
        Id::Default(g) => { m.reset_group(g, now); Act::Redraw }
        _ => Act::None,
    }
}

pub(crate) fn on_move(m: &mut Model, x: f32, y: f32, now: f64) -> Act {
    // a drag in progress owns the pointer
    let drag = UI.with(|u| match &u.borrow().drag { Some(Drag::Fader(i, r)) => Some((true, *i, *r, String::new(), 0.0, 0)), Some(Drag::Knob(k, y0, s)) => Some((false, 0, [0.0; 4], k.clone(), *y0, *s)), None => None });
    if let Some((is_fader, i, r, k, y0, done)) = drag {
        if is_fader {
            let (lo, hi) = ranges(m, FADERS[i].0);
            return if set_fader(m, i, fader_at(x, r[0], r[2], lo, hi), now) { Act::Redraw } else { Act::None };
        }
        let target = ((y0 - y) / 12.0).trunc() as i32;
        if target != done {
            turn_knob(m, &k, target - done, false, now);
            UI.with(|u| if let Some(Drag::Knob(_, _, s)) = &mut u.borrow_mut().drag { *s = target; });
            return Act::Redraw;
        }
        return Act::None;
    }
    let hit = at(x, y).map(|(id, _)| id);
    let changed = UI.with(|u| { let mut u = u.borrow_mut(); let c = u.hover != hit; u.hover = hit.clone(); c });
    if changed {
        if let Some(id) = &hit { show_help(m, id); }
        return Act::Redraw;
    }
    Act::None
}

pub(crate) fn on_down(m: &mut Model, x: f32, y: f32, now: f64) -> Act {
    let Some((id, r)) = at(x, y) else {
        UI.with(|u| { let mut u = u.borrow_mut(); u.focus = None; u.focus_visible = false; });
        return Act::Redraw;
    };
    let focusable = !matches!(id, Id::Default(_) | Id::DrumItem(_));
    UI.with(|u| { let mut u = u.borrow_mut(); u.focus = if focusable { Some(id.clone()) } else if matches!(id, Id::DrumItem(_)) { Some(Id::Drum) } else { None }; u.focus_visible = false; });
    show_help(m, &id);
    let peek = |d: u32| UI.with(|u| u.borrow_mut().peek = Some(Peek::Begin(d)));
    match &id {
        Id::Fader(i) => {
            m.busy = true;
            peek(0);
            let (lo, hi) = ranges(m, FADERS[*i].0);
            UI.with(|u| u.borrow_mut().drag = Some(Drag::Fader(*i, r)));
            set_fader(m, *i, fader_at(x, r[0], r[2], lo, hi), now);
        }
        Id::Knob(k) => { peek(180); UI.with(|u| u.borrow_mut().drag = Some(Drag::Knob(k.clone(), y, 0))); }
        Id::Drum => peek(180),
        Id::Label => {
            let px = UI.with(|u| x - u.borrow().label_left);
            let at = UI.with(|u| caret_at(&u.borrow().label_x, px));
            UI.with(|u| { let mut u = u.borrow_mut(); u.caret = at; });
            typed();
        }
        Id::DrumItem(j) => {
            peek(180);
            if let Some(name) = m.choices("theme").get(*j).cloned() { m.set("theme", Json::Str(name), true, now); }
        }
        _ => {}
    }
    Act::Redraw
}

pub(crate) fn on_up(m: &mut Model, x: f32, y: f32, now: f64) -> Act {
    let drag = UI.with(|u| u.borrow_mut().drag.take());
    UI.with(|u| u.borrow_mut().peek = Some(Peek::End));
    match drag {
        Some(Drag::Fader(..)) => { m.busy = false; Act::Redraw }
        Some(Drag::Knob(k, _, steps)) => {
            // a click on a knob (no drag) moves it one notch on, round the ring
            if steps == 0 && matches!(at(x, y), Some((Id::Knob(ref hk), _)) if *hk == k) { turn_knob(m, &k, 1, true, now); }
            Act::Redraw
        }
        None => match at(x, y) { Some((id @ (Id::ResetAll | Id::Feedback | Id::Sound | Id::Pause | Id::Switch(_) | Id::Default(_)), _)) => press(m, &id, now), _ => Act::None },
    }
}

/// A double click puts that one control back to its default.
pub(crate) fn on_dbl(m: &mut Model, x: f32, y: f32, now: f64) -> Act {
    match at(x, y).and_then(|(id, _)| key_of(&id)) {
        Some(k) if matches!(at(x, y), Some((Id::Knob(_) | Id::Fader(_) | Id::Switch(_), _))) => { m.reset_one(&k, now); Act::Redraw }
        _ => Act::None,
    }
}

/// `dir` > 0 is the wheel rolled up.
pub(crate) fn on_wheel(m: &mut Model, x: f32, y: f32, dir: i32, now: f64) -> Act {
    let d = if dir > 0 { 1 } else { -1 };
    match at(x, y).map(|(id, _)| id) {
        Some(Id::Knob(k)) => { turn_knob(m, &k, d, false, now); Act::Redraw }
        Some(Id::Fader(i)) => { let v = m.val(FADERS[i].0).and_then(|v| v.num()).unwrap_or(0.0); set_fader(m, i, v + d as f64, now); Act::Redraw }
        Some(Id::Drum | Id::DrumItem(_)) => { turn_drum(m, d, now); Act::Redraw }
        _ => Act::None,
    }
}

fn tab_order() -> Vec<Id> {
    UI.with(|u| {
        let mut v: Vec<Id> = vec![];
        for (id, _) in &u.borrow().hits { if !matches!(id, Id::Default(_) | Id::DrumItem(_)) && !v.contains(id) { v.push(id.clone()); } }
        v
    })
}

pub(crate) fn on_key(m: &mut Model, vk: u32, shift: bool, now: f64) -> Act {
    const BACK: u32 = 8; const TAB: u32 = 9; const RET: u32 = 13; const ESC: u32 = 27; const SPACE: u32 = 32;
    const PGUP: u32 = 33; const PGDN: u32 = 34; const END: u32 = 35; const HOME: u32 = 36;
    const DEL: u32 = 46; const LEFT: u32 = 37; const UP: u32 = 38; const RIGHT: u32 = 39; const DOWN: u32 = 40;
    let focus = UI.with(|u| u.borrow().focus.clone());
    UI.with(|u| u.borrow_mut().focus_visible = true);
    if vk == TAB {
        let order = tab_order();
        if order.is_empty() { return Act::None; }
        let n = order.len();
        let cur = focus.and_then(|f| order.iter().position(|o| *o == f));
        let next = match (cur, shift) { (None, false) => 0, (None, true) => n - 1, (Some(i), false) => (i + 1) % n, (Some(i), true) => (i + n - 1) % n };
        UI.with(|u| { let mut u = u.borrow_mut(); u.focus = Some(order[next].clone()); if order[next] == Id::Label { u.caret = usize::MAX; } });
        show_help(m, &order[next]);
        return Act::Redraw;
    }
    if vk == ESC { UI.with(|u| { let mut u = u.borrow_mut(); u.focus = None; u.focus_visible = false; u.peek = Some(Peek::End); }); return Act::Redraw; }
    if matches!(focus, Some(Id::Label)) {
        let mut e = label_edit(m);
        let was = e.clone();
        let changed = match vk {
            BACK => e.backspace(),
            DEL => e.delete(),
            LEFT => { e.left(); false }
            RIGHT => { e.right(); false }
            HOME => { e.home(); false }
            END => { e.end(); false }
            RET => {
                UI.with(|u| { let mut u = u.borrow_mut(); u.focus = None; u.focus_visible = false; });
                let t = e.text();
                m.set("label", Json::Str(t), true, now);
                return Act::Redraw;
            }
            _ => false,
        };
        if changed || e != was { label_store(m, &e, now, false); }
        return Act::Redraw;
    }
    // the keys that work wherever the focus is
    match vk {
        0x50 => { return press(m, &Id::Pause, now); }
        0x4D => { return press(m, &Id::Sound, now); }
        _ => {}
    }
    let Some(f) = focus else { return Act::None };
    if vk == BACK {
        if let Some(k) = key_of(&f) { m.reset_one(&k, now); return Act::Redraw; }
        return Act::None;
    }
    match f {
        Id::Drum | Id::DrumItem(_) => match vk { RIGHT | DOWN => turn_drum(m, 1, now), LEFT | UP => turn_drum(m, -1, now), _ => return Act::None },
        Id::Knob(ref k) => {
            let opts = m.choices(k).len() as i32;
            match vk {
                UP | RIGHT => { turn_knob(m, k, 1, false, now); }
                DOWN | LEFT => { turn_knob(m, k, -1, false, now); }
                HOME => { turn_knob(m, k, -opts, false, now); }
                END => { turn_knob(m, k, opts, false, now); }
                SPACE | RET => { turn_knob(m, k, 1, true, now); }
                _ => return Act::None,
            }
        }
        Id::Fader(i) => {
            let (lo, hi) = ranges(m, FADERS[i].0);
            let v = m.val(FADERS[i].0).and_then(|v| v.num()).unwrap_or(lo);
            let nv = match vk { UP | RIGHT => v + 1.0, DOWN | LEFT => v - 1.0, PGUP => v + fader_page(lo, hi), PGDN => v - fader_page(lo, hi), HOME => lo, END => hi, _ => return Act::None };
            set_fader(m, i, nv, now);
        }
        Id::Switch(i) => { if vk == SPACE || vk == RET { flip(m, i, now); } else { return Act::None; } }
        Id::ResetAll | Id::Feedback | Id::Sound | Id::Pause => { if vk == SPACE || vk == RET { return press(m, &f, now); } return Act::None; }
        _ => return Act::None,
    }
    Act::Redraw
}

/// A typed character, for the label field.
pub(crate) fn on_char(m: &mut Model, ch: char, now: f64) -> Act {
    if ch.is_control() { return Act::None; }
    on_paste(m, &ch.to_string(), now)
}

/// Pasted text (Ctrl+V), for the label field: one line, no control characters, cut to the 80-character limit.
pub(crate) fn on_paste(m: &mut Model, s: &str, now: f64) -> Act {
    if !matches!(UI.with(|u| u.borrow().focus.clone()), Some(Id::Label)) { return Act::None; }
    let mut e = label_edit(m);
    if e.insert(s) { label_store(m, &e, now, false); Act::Redraw } else { Act::None }
}

/// Is the label box the one being typed into? (the window asks before reading the clipboard)
pub(crate) fn label_focused() -> bool { matches!(UI.with(|u| u.borrow().focus.clone()), Some(Id::Label)) }

pub(crate) fn on_leave() -> Act {
    UI.with(|u| { let mut u = u.borrow_mut(); let c = u.hover.is_some(); u.hover = None; if c { Act::Redraw } else { Act::None } })
}

/// Focus lost (another window): let go of everything held.
pub(crate) fn on_blur(m: &mut Model) {
    UI.with(|u| { let mut u = u.borrow_mut(); u.drag = None; u.hover = None; u.focus_visible = false; u.peek = Some(Peek::End); });
    m.busy = false;
}

/// Where Tab starts when the window is first used from the keyboard.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knobs_clamp_with_keys_and_wrap_with_clicks() {
        assert_eq!(knob_idx(0, 5, -1, false), 0);
        assert_eq!(knob_idx(4, 5, 1, false), 4);
        assert_eq!(knob_idx(4, 5, 1, true), 0);
        assert_eq!(knob_idx(0, 5, -1, true), 4);
        assert_eq!(knob_idx(2, 5, -100, false), 0);
        assert_eq!(knob_idx(2, 5, 100, false), 4);
        assert_eq!(knob_idx(0, 0, 1, true), 0);
    }

    #[test]
    fn faders_round_clamp_and_page() {
        assert_eq!(fader_clamp(7.6, 0.0, 10.0), 8.0);
        assert_eq!(fader_clamp(-3.0, 0.0, 10.0), 0.0);
        assert_eq!(fader_clamp(99.0, 0.0, 10.0), 10.0);
        // the cap travels 4px in from each end of a 100px track
        assert_eq!(fader_at(4.0, 0.0, 100.0, 0.0, 92.0), 0.0);
        assert_eq!(fader_at(96.0, 0.0, 100.0, 0.0, 92.0), 92.0);
        assert_eq!(fader_at(50.0, 0.0, 100.0, 0.0, 92.0), 46.0);
        assert_eq!(fader_at(-20.0, 0.0, 100.0, 0.0, 92.0), 0.0);
        assert_eq!(fader_page(0.0, 100.0), 20.0);
        assert_eq!(fader_page(0.0, 3.0), 1.0);
    }

    #[test]
    fn the_drum_takes_the_short_way_round() {
        assert_eq!(drum_offset(0, 0, 12), 0);
        assert_eq!(drum_offset(1, 0, 12), 1);
        assert_eq!(drum_offset(11, 0, 12), -1);
        assert_eq!(drum_offset(6, 0, 12), 6);
        assert_eq!(drum_offset(7, 0, 12), -5);
        assert_eq!(drum_offset(0, 11, 12), 1);
    }

    #[test]
    fn hits_are_tested_newest_first() {
        UI.with(|u| { let mut u = u.borrow_mut(); u.hits.clear(); u.hits.push((Id::Drum, [0.0, 0.0, 100.0, 50.0])); u.hits.push((Id::DrumItem(2), [10.0, 10.0, 20.0, 20.0])); });
        assert_eq!(at(15.0, 15.0).map(|h| h.0), Some(Id::DrumItem(2)));
        assert_eq!(at(60.0, 15.0).map(|h| h.0), Some(Id::Drum));
        assert_eq!(at(200.0, 15.0), None);
        clear_hits();
        assert_eq!(at(15.0, 15.0), None);
    }

    #[test]
    fn tab_skips_default_buttons_and_drum_items() {
        UI.with(|u| { let mut u = u.borrow_mut(); u.hits.clear();
            for id in [Id::Drum, Id::DrumItem(0), Id::Default("look".into()), Id::Knob("palette".into()), Id::Switch(0)] { u.hits.push((id, [0.0; 4])); } });
        assert_eq!(tab_order(), vec![Id::Drum, Id::Knob("palette".into()), Id::Switch(0)]);
        clear_hits();
    }

    #[test]
    fn the_label_editor_edits_at_the_caret() {
        let mut e = LabelEdit::new("abc", 3);
        assert!(e.insert("XY")); assert_eq!(e.text(), "abcXY"); assert_eq!(e.caret, 5);
        e.home(); assert!(!e.backspace()); assert!(e.delete()); assert_eq!(e.text(), "bcXY");
        e.right(); e.right(); assert!(e.backspace()); assert_eq!(e.text(), "bXY"); assert_eq!(e.caret, 1);
        e.end(); assert!(!e.delete()); e.left(); assert_eq!(e.caret, 2);
        e.left(); e.left(); e.left(); assert_eq!(e.caret, 0);
    }

    #[test]
    fn a_hostile_label_stays_inside_its_limits() {
        // control characters, a newline that ends a paste, and a huge paste
        let mut e = LabelEdit::new("a\u{0}b\u{7}c\u{1b}[31m", 99);
        assert_eq!(e.text(), "abc[31m");
        assert!(e.insert("x\ty\nz"));   // the tab is dropped, the newline ends it
        assert_eq!(e.text(), "abc[31mxy");
        let mut big = LabelEdit::new("", 0);
        assert!(big.insert(&"w".repeat(1_000_000)));
        assert_eq!(big.t.len(), LABEL_MAX);
        assert!(!big.insert("more"));   // full: nothing added
        assert_eq!(LabelEdit::new(&"q".repeat(500), 0).t.len(), LABEL_MAX);
        assert_eq!(clean_label_input("\n\nhello", 10), "");
        assert_eq!(clean_label_input("a\r\nb", 10), "a");
        // a character outside the basic plane counts once, but two UTF-16 units
        let mut s = LabelEdit::new("", 0);
        s.insert("a\u{1F600}b");
        assert_eq!(s.t.len(), 3);
        assert_eq!(utf16_len(&s.text(), 2), 3);
        s.left(); s.backspace();
        assert_eq!(s.text(), "ab");
    }

    #[test]
    fn a_click_lands_on_the_nearest_gap() {
        let xs = [0.0, 10.0, 20.0, 30.0];
        assert_eq!(caret_at(&xs, -5.0), 0);
        assert_eq!(caret_at(&xs, 14.0), 1);
        assert_eq!(caret_at(&xs, 16.0), 2);
        assert_eq!(caret_at(&xs, 500.0), 3);
        assert_eq!(caret_at(&[], 5.0), 0);
    }

    #[test]
    fn the_drum_keeps_its_dim_side_items_and_slides_the_short_way() {
        for (a, al) in [(0.0f32, 0.85f32), (1.0, 0.5), (2.0, 0.28)] { assert!((drum_look(a).1 - al).abs() < 1e-6, "step {a}"); }
        assert_eq!(drum_look(-1.0), drum_look(1.0));
        assert!(drum_look(2.6).1.abs() < 1e-6 && drum_look(9.0).1 == 0.0);
        // at rest every item sits on a whole step, as in 7d (the one opposite wraps to either end)
        for j in 0..12 { let r = drum_rel(j, 4, 12, 0.0); assert!((r - drum_offset(j, 4, 12) as f32).abs() < 1e-6 || (r.abs() - 6.0).abs() < 1e-6, "item {j}"); }
        // one step forward starts a step to the side and lands in the middle
        let start = drum_retarget(4, 5, 0.0);
        assert_eq!(start, 1.0);
        assert!((drum_rel(5, 5, 12, start).abs() - 1.0).abs() < 1e-6);
        assert!(drum_rel(5, 5, 12, start * (1.0 - ease_out(1.0) as f32)).abs() < 1e-6);
        // a second press mid-slide continues from where it is
        assert!((drum_retarget(5, 6, 0.4) - 1.4).abs() < 1e-6);
        assert!(ease_out(0.0) == 0.0 && ease_out(1.0) == 1.0 && ease_out(2.0) == 1.0 && ease_out(0.5) > 0.5);
    }

    #[test]
    fn the_cursor_blinks_unless_motion_is_reduced() {
        assert!(blink_phase(0.0, false) && !blink_phase(560.0, false) && blink_phase(1100.0, false));
        assert!(blink_phase(560.0, true) && blink_phase(3333.0, true));
    }
}
