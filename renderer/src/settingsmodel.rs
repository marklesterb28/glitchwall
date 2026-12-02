//! The settings window's brain, with no pixels (piece 7b, ADR 0002): what the old `settings.html` page (removed in 7g) kept in its
//! JavaScript variables and does in its functions, as plain Rust that a native window (7c-7g) will drive.
//!
//! Nothing here draws, plays a sound or reads a clock. The window calls [`Model::set`], [`Model::tick`] and the
//! rest with the time it has, and reads back the readout text, the LED colours and the queue of sounds to play.
//! Where the page's JavaScript would throw on a value no feed sends (an unknown help key, a missing choice), this
//! returns `None` or an empty string instead; that is the one deliberate difference, and the parity test only
//! compares the cases where the page works. Parity with the page is checked against `tests/fixtures/settings_model.json`,
//! made by running the page's own functions (`tools/gen_settings_model_cases.js`).
//!
//! The feed client ([`FeedClient`]) is a tiny `std::net` HTTP/1.1 client for `/settings?key=`. It only exists once the
//! caller's check (`settingshost::feed_is_ours`) has said the port is our own feed.
#![allow(dead_code)]

use crate::json::Json;
use crate::settings::{self, Obj};
use fancy_regex::Regex;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- the page's tables
/// (key, label, help) in the page's order.
pub const FADERS: [(&str, &str, &str); 6] = [
    ("type_speed", "TYPING", "How fast each call types itself out: 1 is a slow crawl, 20 is nearly instant."),
    ("linger", "LINGER", "Seconds a card stays on screen after it finishes."),
    ("cards", "CARDS", "How many cards share the screen at once."),
    ("intensity", "MOTION", "How busy the background is: 0 holds it still, 10 is full motion."),
    ("glass", "GLASS", "Card opacity: low lets the background show through, high is solid."),
    ("grain", "GRAIN", "Film grain over everything: 0 is none, 5 is what the theme comes with, 10 is double."),
];
pub const SWITCHES: [(&str, &str, &str); 6] = [
    ("commands_only", "CALLS ONLY", "Show each call, never its output."),
    ("mask_user", "MASK USER", "Your user name shows as \"user\" everywhere."),
    ("mask_email", "MASK EMAIL", "Email addresses lose everything before the @."),
    ("agent_claude", "CLAUDE CODE", "Live mode reads Claude Code's logs (~/.claude/projects). Off: that folder is never opened."),
    ("agent_gemini", "GEMINI CLI", "Live mode reads Gemini CLI's logs (~/.gemini/tmp). Off until you turn it on."),
    ("agent_codex", "CODEX CLI", "Live mode reads Codex CLI's logs (~/.codex/sessions). Off until you turn it on."),
];
pub const KNOBS: [(&str, &str); 4] = [("palette", "COLORS"), ("rain", "BACKDROP"), ("font", "FONT"), ("transition", "ARRIVAL")];
pub const FEED_KNOBS: [(&str, &str); 3] = [("mode", "MODE"), ("corner", "CORNER"), ("masked", "MASKED")];
const KNOB_HELP0: [(&str, &str); 7] = [
    ("mode", "MODE"), ("palette", "COLORS"), ("rain", "BACKGROUND"), ("font", "FONT"),
    ("transition", "TRANSITION (how cards arrive and leave)"), ("corner", "HOT CORNER"), ("masked", "MASKED (how hidden secrets show)"),
];
const MODE_SHORT: [(&str, &str); 3] = [("live", "LIVE"), ("ambient", "AMBIENT"), ("art", "ART")];
const CORNER_SHORT: [(&str, &str); 5] =
    [("off", "OFF"), ("top-left", "TOP-L"), ("top-right", "TOP-R"), ("bottom-left", "BOT-L"), ("bottom-right", "BOT-R")];
const MASK_SAMPLE: [(&str, &str); 5] =
    [("dots", "••••"), ("words", "[REDACTED]"), ("blocks", "██████"), ("stars", "********"), ("noise", "x7#qK!2z")];
pub const SAMPLE: &str = "The quick agent fixed my lazy JSON bug, proved it works\n0O 1lI {} => ;";
const OPTIONS_HELP: &str = "back to how the background comes.";

/// Debounce before a change goes out, in ms (a click or a key goes at once).
pub const DEBOUNCE_MS: f64 = 220.0;
/// RESET ALL stays armed this long.
pub const ARM_MS: f64 = 4000.0;
/// The follow: how often the window re-reads the feed.
pub const FOLLOW_MS: f64 = 3000.0;
/// After a reset that restarts the wallpaper: the old feed lets go first, then up to 40 tries, 500 ms apart.
pub const RESTART_WAIT_MS: f64 = 2000.0;
pub const RESTART_TRY_MS: f64 = 500.0;
pub const RESTART_TRIES: u32 = 40;

fn kv(o: &[(String, Json)], k: &str) -> Option<Json> { settings::get(o, k).cloned() }
fn lookup<'a>(t: &'a [(&str, &str)], k: &str) -> Option<&'a str> { t.iter().find(|(n, _)| *n == k).map(|(_, v)| *v) }

/// JavaScript's `${value}` for the values a feed sends (a missing one is "undefined", a whole number has no ".0").
pub fn js_str(v: Option<&Json>) -> String {
    match v {
        None => "undefined".into(),
        Some(Json::Null) => "null".into(),
        Some(Json::Bool(b)) => b.to_string(),
        Some(Json::Num(n)) => js_num(*n),
        Some(Json::Str(s)) => s.clone(),
        Some(Json::Arr(a)) => a.iter().map(|x| if x.is_null() { String::new() } else { js_str(Some(x)) }).collect::<Vec<_>>().join(","),
        Some(Json::Obj(_)) => "[object Object]".into(),
    }
}
fn js_num(n: f64) -> String {
    if n.is_nan() { "NaN".into() }
    else if n.is_infinite() { if n > 0.0 { "Infinity".into() } else { "-Infinity".into() } }
    else if n.fract() == 0.0 && n.abs() < 1e21 { if n == 0.0 { "0".into() } else { format!("{}", n as i128) } }
    else { format!("{n}") }
}
fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() }
}

// ---------------------------------------------------------------- what the window shows besides controls
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Led { Off, Green, Amber, Red }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound { Drum, OffAir, OnAir, Clack, Tick, Click, Thunk }
impl Sound {
    /// The page's word for it (the parity fixture uses these).
    pub fn name(self) -> &'static str {
        match self { Sound::Drum => "drum", Sound::OffAir => "offair", Sound::OnAir => "onair", Sound::Clack => "clack", Sound::Tick => "tick", Sound::Click => "click", Sound::Thunk => "thunk" }
    }
}

/// The two-line readout. `font_key`: the FONT help writes its second line in that font's face (the window looks it up).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Readout { pub l1: String, pub l2: String, pub bad: bool, pub font_key: Option<String> }
fn say(l1: impl Into<String>, l2: impl Into<String>) -> Readout { Readout { l1: l1.into(), l2: l2.into(), bad: false, font_key: None } }
fn say_bad(l1: impl Into<String>, l2: impl Into<String>) -> Readout { Readout { bad: true, ..say(l1, l2) } }

/// Talking to the feed: the model only needs these two.
pub trait Api {
    fn get(&mut self) -> Result<Json, String>;
    fn post(&mut self, body: &Json) -> Result<Json, String>;
}

#[derive(Clone, Debug, PartialEq)]
enum Phase { Idle, Waiting { at: f64, tries: u32 } }

pub struct Model {
    pub s: Obj,
    pub d: Obj,
    /// the page's `C`: the choices, plus `ranges`, `options` and `themeRain`
    pub c: Obj,
    pub pending: Obj,
    pub cleared: bool,
    pub busy: bool,
    pub armed: bool,
    pub armed_at: f64,
    pub muted: bool,
    pub focus_help: Option<String>,
    /// look, motion, feed, options: the keys each DEFAULT button puts back
    pub groups: Vec<(String, Vec<String>)>,
    pub group_help: Vec<(String, (String, String))>,
    pub knob_help: Vec<(String, String)>,
    /// the background whose options are on show (the page's `optsFor`; `None` = null)
    pub opts_for: Option<Option<String>>,
    pub opts_title: String,
    pub readout: Readout,
    pub led_feed: Led,
    pub led_reset: Led,
    pub sounds: Vec<Sound>,
    /// when the debounced flush is due (ms on the caller's clock)
    pub due: Option<f64>,
    phase: Phase,
    next_follow: Option<f64>,
}

impl Default for Model { fn default() -> Self { Model::new() } }

impl Model {
    pub fn new() -> Model {
        let look: Vec<String> = KNOBS.iter().map(|(k, _)| k.to_string()).collect();
        let motion: Vec<String> = FADERS.iter().map(|(k, _, _)| k.to_string()).collect();
        let mut feed: Vec<String> = vec!["corner".into(), "masked".into()];
        feed.extend(SWITCHES.iter().map(|(k, _, _)| k.to_string()));
        feed.push("label".into());
        let h = |a: &str, b: &str| (a.to_string(), b.to_string());
        Model {
            s: Obj::new(), d: Obj::new(), c: Obj::new(), pending: Obj::new(), cleared: false, busy: false, armed: false, armed_at: 0.0,
            muted: false, focus_help: None,
            groups: vec![("look".into(), look), ("motion".into(), motion), ("feed".into(), feed), ("options".into(), vec![])],
            group_help: vec![
                ("look".into(), h("COLORS · BACKDROP · FONT · ARRIVAL", "back to what the theme comes with.")),
                ("motion".into(), h("TYPING · LINGER · CARDS · MOTION · GLASS · GRAIN", "back to the standard values.")),
                ("options".into(), h("OPTIONS", OPTIONS_HELP)),
                ("feed".into(), h("CORNER · MASKED · CALLS ONLY · MASKS · AGENTS · LABEL",
                    "back to the safe defaults: user name and emails masked, only Claude Code read, the stock label. Mode stays as it is.")),
            ],
            knob_help: KNOB_HELP0.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            opts_for: None, opts_title: String::new(), readout: Readout::default(),
            led_feed: Led::Off, led_reset: Led::Off, sounds: vec![], due: None, phase: Phase::Idle, next_follow: None,
        }
    }

    // ------------------------------------------------------------ loading
    /// A feed reply (`/settings`): the settings, the defaults and what the window may offer. False if it has no settings.
    pub fn load(&mut self, reply: &Json) -> bool {
        let Json::Obj(_) = reply.get("settings") else { return false };
        self.s = settings::dict(reply.get("settings").entries());
        self.d = settings::dict(reply.get("defaults").entries());
        let mut c = settings::dict(reply.get("choices").entries());
        settings::set(&mut c, "ranges", reply.get("ranges").clone());
        settings::set(&mut c, "options", reply.get("options").clone());
        settings::set(&mut c, "themeRain", reply.get("theme_rain").clone());
        self.c = c;
        self.render_opts();
        true
    }
    /// `S = d.settings` from a later reply (the follow, a flush, a reset): a reply without settings changes nothing.
    fn take_settings(&mut self, reply: &Json) -> bool {
        if let Json::Obj(_) = reply.get("settings") { self.s = settings::dict(reply.get("settings").entries()); self.render_opts(); true } else { false }
    }

    // ------------------------------------------------------------ small questions
    pub fn val(&self, k: &str) -> Option<&Json> { settings::get(&self.s, k) }
    pub fn text_of(&self, k: &str) -> Option<&str> { self.val(k).and_then(|v| v.str()) }
    /// C[kind][v] as text (None: not there, or not text)
    fn choice(&self, kind: &str, v: &str) -> Option<&str> { settings::get(&self.c, kind).and_then(|m| settings::get(m.entries(), v)).and_then(|j| j.str()) }
    /// The choices of a selector, in the feed's order.
    pub fn choices(&self, kind: &str) -> Vec<String> {
        settings::get(&self.c, kind).map(|m| m.entries().iter().map(|(k, _)| k.clone()).collect()).unwrap_or_default()
    }
    /// The page's `differs`: the default is known and the setting isn't it.
    pub fn differs(&self, k: &str) -> bool { settings::get(&self.d, k).is_some_and(|d| self.val(k) != Some(d)) }
    /// Does any key of the group differ (the DEFAULT button's "live" look)?
    pub fn group_live(&self, g: &str) -> bool { self.group(g).iter().any(|k| self.differs(k)) }
    pub fn group(&self, g: &str) -> &[String] { self.groups.iter().find(|(n, _)| n == g).map(|(_, v)| v.as_slice()).unwrap_or(&[]) }
    fn is_knob(&self, k: &str) -> bool { self.knob_help.iter().any(|(n, _)| n == k) }
    fn is_fader(k: &str) -> bool { FADERS.iter().any(|(n, _, _)| *n == k) }
    fn is_switch(k: &str) -> bool { SWITCHES.iter().any(|(n, _, _)| *n == k) }

    /// The text beside AIR: PAUSED, or ON AIR · MODE.
    pub fn air_text(&self) -> String {
        if self.paused() { "PAUSED".into() } else {
            let m = self.text_of("mode").map(|s| s.to_string()).unwrap_or_else(|| js_str(self.val("mode")));
            format!("ON AIR · {}", lookup(&MODE_SHORT, &m).map(|s| s.to_string()).unwrap_or(m))
        }
    }
    pub fn paused(&self) -> bool { self.val("paused").is_some_and(settings::truthy) }
    /// (title, sub) of the PAUSE button
    pub fn pause_texts(&self) -> (&'static str, &'static str) { if self.paused() { ("PAUSED", "PRESS TO RESUME") } else { ("PAUSE", "STREAM-SAFE") } }
    pub fn air_led(&self) -> Led { if self.paused() { Led::Amber } else { Led::Green } }
    /// "03 / 12": the theme's place on the drum
    pub fn drum_pos(&self) -> String {
        let themes = self.choices("theme");
        let i = self.text_of("theme").and_then(|t| themes.iter().position(|x| x == t)).unwrap_or(0);
        format!("{:02} / {:02}", i + 1, themes.len())
    }
    pub fn active_bg(&self) -> Option<String> {
        match self.val("rain") {
            Some(r) if settings::truthy(r) && r.str() != Some("theme") => Some(js_str(Some(r))),
            _ => {
                let t = js_str(self.val("theme"));
                settings::get(&self.c, "themeRain").and_then(|m| settings::get(m.entries(), &t)).and_then(|j| j.str()).map(|s| s.to_string())
            }
        }
    }

    // ------------------------------------------------------------ the words
    /// What the page calls `optName`: the short name on a selector's window.
    pub fn opt_name(&self, kind: &str, v: &str) -> String {
        if kind == "font" && v != "theme"
            && let Some(f) = self.choice("font", v).filter(|f| !f.is_empty())
        { return cut_paren(f).to_uppercase(); }
        if kind == "corner" { lookup(&CORNER_SHORT, v).filter(|s| !s.is_empty()).unwrap_or(v).to_string() }
        else if v == "theme" { "AUTO".into() }
        else if kind == "mode" { lookup(&MODE_SHORT, v).unwrap_or(v).to_string() }
        else { v.to_uppercase() }
    }

    /// What the page calls `optText`: one plain sentence about an option. Empty where the page would throw.
    pub fn opt_text(&self, kind: &str, v: &str) -> String {
        match kind {
            "theme" => {
                let t = self.choice("theme", v).unwrap_or("");
                let t = t.strip_prefix("extra: ").unwrap_or(t).to_string();
                return match t.chars().last() { Some(c) if !".!?".contains(c) => t + ".", _ => t };
            }
            "mode" => return self.choice("mode", v).filter(|d| !d.is_empty()).map(|d| capital(d) + ".").unwrap_or_default(),
            "masked" => {
                let shown = js_str(settings::get(&self.c, "masked").and_then(|m| settings::get(m.entries(), v)));
                let sample = lookup(&MASK_SAMPLE, v).unwrap_or("undefined");
                return format!("Masked secrets show as {shown}, in a color of their own: {sample}.");
            }
            "corner" => return self.choice("corner", v).filter(|d| !d.is_empty()).map(|d| capital(d) + ". The glitchwall icon marks it on the wallpaper.").unwrap_or_default(),
            _ => {}
        }
        if v == "theme" {
            let t = js_str(self.val("theme"));
            if kind == "palette" { return format!("Follows the theme: {t}'s own, {}.", self.choice("palette", &t).unwrap_or("")); }
            let what = match kind { "rain" => "background", "font" => "fonts", "transition" => "transition", _ => "undefined" };
            return format!("Follows the theme: the {what} {t} comes with.");
        }
        if kind == "palette" { return format!("Borrows {v}'s colors: {}.", js_str(settings::get(&self.c, "palette").and_then(|m| settings::get(m.entries(), v)))); }
        if kind == "font" {
            let Some(d) = self.choice("font", v) else { return String::new() };
            if d.contains("system font") { return format!("{}: uses the copy on your system, so it may look different elsewhere.", cut_paren(d)); }
            let re = Regex::new(r"^(.*?) \(bundled(?:; (.*))?\)$").unwrap();
            return match re.captures(d).ok().flatten() {
                Some(m) => {
                    let a = m.get(1).map(|x| x.as_str()).unwrap_or("");
                    match m.get(2) { Some(b) if !b.as_str().is_empty() => format!("{a}, {}.", b.as_str()), _ => format!("{a}.") }
                }
                None => d.to_string(),
            };
        }
        match self.choice(kind, v) { Some(d) if !d.is_empty() => capital(d) + ".", _ => String::new() }
    }

    /// The readout `help(h)` would write for a help key (`None`: it writes nothing, or the page would throw).
    pub fn help_text(&self, h: &str) -> Option<Readout> {
        if self.val("theme").is_none_or(|t| !settings::truthy(t)) { return None; }
        let mut it = h.splitn(3, ':');
        let kind = it.next().unwrap_or("");
        let extra = it.next().unwrap_or("");
        let s_kind = js_str(self.val(kind));
        Some(match kind {
            "pause" if self.paused() => say("PAUSE · ON", "The wallpaper shows nothing at all until you resume. Safe to stream."),
            "pause" => say("PAUSE · OFF", "Press before you stream or share your screen: the wallpaper goes blank at once."),
            "sound" => say(format!("SOUND · {}", if self.muted { "OFF" } else { "ON" }),
                "Clicks and clacks in this window as you turn and flip things, a radio squelch as you go off air and back. Never on the wallpaper. M toggles it."),
            "ask" => say("BUGS, IDEAS, THEMES", "Opens the glitchwall forms on GitHub in your browser: report a bug, ask for a feature or a theme. Security problems have a private form there. Nothing is sent from here."),
            "label" => say("CORNER LABEL", "The text in the bottom-right corner of the wallpaper. Enter saves it."),
            "theme" => {
                let cur = js_str(self.val("theme"));
                let v = if extra.is_empty() { cur.clone() } else { extra.to_string() };
                let l1 = format!("THEME · {}{}", v.to_uppercase(), if v == cur { "" } else { "  (CLICK TO PICK)" });
                let l2 = self.opt_text("theme", &v) + if self.cleared && v == cur { " Earlier tweaks cleared: the theme starts as it comes." } else { "" };
                say(l1, l2)
            }
            "resetall" if self.armed => say("RESET ALL · PRESS AGAIN", "Press again within 4 seconds to reset. Anything else cancels it."),
            "resetall" => say("RESET ALL", "Frozen or stuck? Every setting back to the default, wallpaper restarted fresh. Mode and pause stay. Window stuck too? Run: glitchwall reset"),
            "reset" => {
                let (a, b) = self.group_help.iter().find(|(n, _)| n == extra).map(|(_, t)| t.clone())?;
                say(format!("DEFAULT · {}", extra.to_uppercase()), format!("{a}: {b}"))
            }
            k if Self::is_fader(k) => {
                let (_, name, text) = FADERS.iter().find(|(n, _, _)| *n == k).unwrap();
                say(format!("{name} · {s_kind}"), *text)
            }
            k if Self::is_switch(k) => {
                let (_, name, text) = SWITCHES.iter().find(|(n, _, _)| *n == k).unwrap();
                say(format!("{name} · {}", if self.val(k).is_some_and(settings::truthy) { "ON" } else { "OFF" }), *text)
            }
            "font" => {
                let f = js_str(self.val("font"));
                let mut r = say(format!("{} · {}", self.knob_name("font"), self.opt_name("font", &f)), SAMPLE);
                if f != "theme" { r.font_key = Some(f); }
                r
            }
            k if self.is_knob(k) => say(format!("{} · {}", self.knob_name(k), self.opt_name(k, &s_kind)), self.opt_text(k, &s_kind)),
            _ => return None,
        })
    }
    fn knob_name(&self, k: &str) -> String { self.knob_help.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default() }

    /// `help(h)`: remember what the pointer is on, and write it to the readout.
    pub fn help(&mut self, h: Option<&str>) {
        if let Some(h) = h.filter(|h| !h.is_empty()) { self.focus_help = Some(h.to_string()); }
        let Some(h) = self.focus_help.clone() else { return };
        if let Some(r) = self.help_text(&h) { self.readout = r; }
    }

    // ------------------------------------------------------------ the background's own options
    /// The page's `renderOpts`: when the background on show changes, its option keys become the "options" group.
    pub fn render_opts(&mut self) {
        let bg = self.active_bg();
        if self.opts_for.as_ref() == Some(&bg) { return; }
        self.opts_for = Some(bg.clone());
        let keys: Vec<String> = bg.as_ref()
            .and_then(|b| settings::get(&self.c, "options").and_then(|o| settings::get(o.entries(), b)))
            .map(|a| a.items().iter().filter_map(|k| k.str().map(|s| s.to_string())).collect()).unwrap_or_default();
        let b = bg.clone().unwrap_or_default();
        let names: Vec<String> = keys.iter().map(|k| k.chars().skip(b.chars().count() + 1).collect::<String>().to_uppercase()).collect();
        for (k, n) in keys.iter().zip(&names) {
            let v = format!("{} · {}", b.to_uppercase(), n);
            match self.knob_help.iter_mut().find(|(x, _)| x == k) { Some(e) => e.1 = v, None => self.knob_help.push((k.clone(), v)) }
        }
        if let Some(g) = self.groups.iter_mut().find(|(n, _)| n == "options") { g.1 = keys; }
        self.opts_title = format!("{} OPTIONS", b.to_uppercase());
        let t = (names.join(" · "), OPTIONS_HELP.to_string());
        match self.group_help.iter_mut().find(|(n, _)| n == "options") { Some(e) => e.1 = t, None => self.group_help.push(("options".into(), t)) }
    }
    /// Does the background have options to show (the page hides the module when not)?
    pub fn has_options(&self) -> bool { !self.group("options").is_empty() }

    // ------------------------------------------------------------ changing things
    fn sound_of(&self, k: &str, v: &Json) -> Option<Sound> {
        if k == "theme" { Some(Sound::Drum) }
        else if k == "paused" { Some(if settings::truthy(v) { Sound::OffAir } else { Sound::OnAir }) }
        else if Self::is_switch(k) { Some(Sound::Clack) }
        else if Self::is_fader(k) { Some(Sound::Tick) }
        else if self.is_knob(k) { Some(Sound::Click) }
        else { None }
    }
    pub fn play(&mut self, s: Sound) { if !self.muted { self.sounds.push(s); } }
    /// Take the sounds waiting to play.
    pub fn take_sounds(&mut self) -> Vec<Sound> { std::mem::take(&mut self.sounds) }

    /// The page's `set(k, v, now)`: show it at once, and send it after 220 ms (at once when `now_flag`).
    /// A new theme drops the tweaks the old one owned.
    pub fn set(&mut self, k: &str, v: Json, now_flag: bool, now_ms: f64) {
        if self.val(k) != Some(&v) && let Some(s) = self.sound_of(k, &v) { self.play(s); }
        if k == "theme" && self.val("theme") != Some(&v) {
            let owns: Vec<String> = self.group("look").iter().chain(self.group("motion")).cloned().collect();
            self.cleared = self.cleared || owns.iter().any(|x| self.differs(x));
            for x in &owns {
                if self.differs(x) {
                    let d = kv(&self.d, x).unwrap();
                    settings::set(&mut self.s, x, d.clone());
                    settings::set(&mut self.pending, x, d);
                }
            }
        } else if k != "paused" { self.cleared = false; }
        settings::set(&mut self.s, k, v.clone());
        settings::set(&mut self.pending, k, v);
        self.render_opts();
        self.help(None);
        self.due = Some(now_ms + if now_flag { 0.0 } else { DEBOUNCE_MS });
    }

    /// One control's own reset (a double click on it): back to its default, at once. Mode and the label are left alone.
    pub fn reset_one(&mut self, k: &str, now_ms: f64) -> bool {
        if k != "mode" && k != "label" && self.differs(k) { let d = kv(&self.d, k).unwrap(); self.set(k, d, true, now_ms); true } else { false }
    }

    /// A DEFAULT button: put the group's changed keys back, and send them at once.
    pub fn reset_group(&mut self, g: &str, now_ms: f64) {
        let key = format!("reset:{g}");
        let keys: Vec<String> = self.group(g).iter().filter(|k| self.differs(k)).cloned().collect();
        if keys.is_empty() { return self.help(Some(&key)); }
        self.play(Sound::Thunk);
        for k in &keys {
            let d = kv(&self.d, k).unwrap();
            settings::set(&mut self.s, k, d.clone());
            settings::set(&mut self.pending, k, d);
        }
        self.render_opts();
        self.help(Some(&key));
        self.due = Some(now_ms);
    }

    // ------------------------------------------------------------ sending
    /// Start a flush: the changes to send (None if there are none). Pair with [`Model::finish_flush`].
    pub fn begin_flush(&mut self) -> Option<Json> {
        self.due = None;
        if self.pending.is_empty() { return None; }
        Some(Json::Obj(std::mem::take(&mut self.pending)))
    }
    /// The feed's answer to a flush. The settings it returns are shown only if nothing new was changed meanwhile.
    pub fn finish_flush(&mut self, result: Result<Json, String>) {
        match result {
            Ok(d) => {
                if self.pending.is_empty() { self.take_settings(&d); }
                let refused: Vec<String> = d.get("refused").items().iter().map(|r| js_str(Some(r))).collect();
                if !refused.is_empty() { self.readout = say_bad("NOT SAVED", refused.join(", ")); }
                self.led_feed = Led::Green;
            }
            Err(e) => { self.led_feed = Led::Red; self.readout = say_bad("NO CONNECTION", e); }
        }
    }
    pub fn flush(&mut self, api: &mut dyn Api) {
        if let Some(ch) = self.begin_flush() { let r = api.post(&ch); self.finish_flush(r); }
    }

    // ------------------------------------------------------------ RESET ALL
    pub fn disarm(&mut self) { self.armed = false; self.led_reset = Led::Off; }
    /// Text of the RESET ALL button.
    pub fn resetall_text(&self) -> &'static str { if self.armed { "PRESS AGAIN" } else { "RESET ALL" } }

    /// A press of RESET ALL. The first arms it for 4 s; the second posts `{reset:true}` and, if the feed restarts the
    /// wallpaper, waits for it in [`Model::tick`]. (The post blocks; the window runs this off its drawing thread.)
    pub fn press_reset_all(&mut self, now_ms: f64, api: &mut dyn Api) {
        if !self.armed {
            self.armed = true; self.armed_at = now_ms;
            self.play(Sound::Click);
            self.led_reset = Led::Amber;
            return self.help(Some("resetall"));
        }
        self.disarm();
        self.play(Sound::Thunk);
        self.busy = true;
        self.pending.clear();
        self.due = None;
        self.readout = say("RESETTING…", "Settings back to the defaults.");
        match api.post(&Json::Obj(vec![("reset".into(), Json::Bool(true))])) {
            Err(e) => { self.led_feed = Led::Red; self.readout = say_bad("RESET FAILED", format!("{e} Try: glitchwall reset")); self.busy = false; }
            Ok(d) => {
                self.take_settings(&d);
                self.cleared = false;
                if d.get("refused").items().iter().any(|r| r.str() == Some("reset")) {
                    self.busy = false;
                    self.readout = say_bad("RESET NOT AVAILABLE", "This feed is an older version. Run: glitchwall reset");
                } else if !d.get("restarting").truthy() {
                    self.busy = false;
                    self.readout = say("RESET DONE", "Every setting is back to the default.");
                } else {
                    self.readout = say("RESTARTING THE WALLPAPER…", "A fresh start: it will be back in a few seconds.");
                    self.led_feed = Led::Amber;
                    self.phase = Phase::Waiting { at: now_ms + RESTART_WAIT_MS, tries: 0 };
                }
            }
        }
    }
    pub fn restarting(&self) -> bool { self.phase != Phase::Idle }

    // ------------------------------------------------------------ the clock
    /// Start following the feed (every 3 s) from `now_ms`. Call after a good first load.
    pub fn start_follow(&mut self, now_ms: f64) { self.next_follow = Some(now_ms + FOLLOW_MS); }
    /// Soonest time `tick` has something to do (the window sleeps until then), if any.
    pub fn next_due(&self) -> Option<f64> {
        let mut t: Vec<f64> = vec![];
        t.extend(self.due);
        if self.armed { t.push(self.armed_at + ARM_MS); }
        if let Phase::Waiting { at, .. } = self.phase { t.push(at); }
        t.extend(self.next_follow);
        t.into_iter().reduce(f64::min)
    }

    /// Do whatever has come due by `now_ms`: the debounced flush, the end of the armed state, the restart wait, the follow.
    pub fn tick(&mut self, now_ms: f64, api: &mut dyn Api) {
        if self.due.is_some_and(|t| now_ms >= t) { self.flush(api); }
        if self.armed && now_ms >= self.armed_at + ARM_MS { self.disarm(); self.help(None); }
        if let Phase::Waiting { at, tries } = self.phase.clone()
            && now_ms >= at
        {
            let tries = tries + 1;
            match api.get() {
                Ok(e) => { self.take_settings(&e); self.finish_restart(); }
                Err(_) if tries >= RESTART_TRIES => self.finish_restart(),
                Err(_) => self.phase = Phase::Waiting { at: now_ms + RESTART_TRY_MS, tries },
            }
        }
        if let Some(t) = self.next_follow
            && now_ms >= t
        {
            self.next_follow = Some(now_ms + FOLLOW_MS);
            // not while a reset runs or a change waits to go out
            if !self.busy && self.pending.is_empty() {
                match api.get() {
                    Ok(d) => {
                        self.led_feed = Led::Green;
                        if let Json::Obj(_) = d.get("settings") {
                            let new = settings::dict(d.get("settings").entries());
                            if new != self.s { self.s = new; self.render_opts(); self.help(None); }
                        }
                    }
                    Err(_) => self.led_feed = Led::Red,
                }
            }
        }
    }
    fn finish_restart(&mut self) {
        self.phase = Phase::Idle;
        self.led_feed = Led::Green;
        self.readout = say("RESET DONE", "Every setting is back to the default and the wallpaper restarted fresh.");
        self.busy = false;
    }
}

/// `d.replace(/ \(.*/, '')`: cut from the first " (" to the end of its line.
fn cut_paren(d: &str) -> String {
    let re = Regex::new(r" \(.*").unwrap();
    re.replace(d, "").into_owned()
}

// ---------------------------------------------------------------- the feed client
/// What the feed's `/settings` answers are cut off at.
const MAX_REPLY: usize = 1 << 20;
const TOTAL_TIMEOUT: Duration = Duration::from_secs(10);

pub struct FeedClient { port: u16, key: String }

impl FeedClient {
    /// A client for the feed on `port`, once `is_ours(port)` says it is our own feed (it checks that the port answers
    /// as glitchwall's feed and not as someone else's server, so the key is never sent anywhere else).
    pub fn new(port: u16, key: &str, is_ours: impl Fn(u16) -> bool) -> Result<FeedClient, String> {
        if !is_ours(port) { return Err("That port is not the glitchwall feed.".into()); }
        Ok(FeedClient { port, key: key.to_string() })
    }
    fn request(&self, post: Option<&Json>) -> Result<Json, String> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut c = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
        c.set_read_timeout(Some(Duration::from_secs(5))).ok();
        c.set_write_timeout(Some(Duration::from_secs(5))).ok();
        let path = format!("/settings?key={}", encode_uri_component(&self.key));
        let mut req = match post {
            Some(_) => format!("POST {path} HTTP/1.1\r\n"),
            None => format!("GET {path} HTTP/1.1\r\n"),
        };
        req += &format!("Host: 127.0.0.1:{}\r\nConnection: close\r\nAccept: application/json\r\n", self.port);
        let body = post.map(crate::logs::dumps);
        if let Some(b) = &body {
            req += &format!("Origin: http://127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", self.port, b.len());
        }
        req += "\r\n";
        if let Some(b) = &body { req += b; }
        c.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
        let start = Instant::now();
        let mut raw = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            if start.elapsed() > TOTAL_TIMEOUT { return Err("The feed took too long to answer.".into()); }
            match c.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => { raw.extend_from_slice(&buf[..n]); if raw.len() > MAX_REPLY { return Err("The feed's answer is too big.".into()); } }
                Err(e) if raw.is_empty() => return Err(e.to_string()),
                Err(_) => break,
            }
        }
        parse_reply(&raw)
    }
}
impl Api for FeedClient {
    fn get(&mut self) -> Result<Json, String> { self.request(None) }
    fn post(&mut self, body: &Json) -> Result<Json, String> { self.request(Some(body)) }
}

/// A whole HTTP response (as read to the end) to the page's `api()` result: JSON, or the page's error words.
pub fn parse_reply(raw: &[u8]) -> Result<Json, String> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("The feed's answer was cut short.")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status: u16 = lines.next().unwrap_or("").split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("The feed's answer was not HTTP.")?;
    if lines.any(|l| l.to_ascii_lowercase().replace(' ', "").starts_with("transfer-encoding:chunked")) { return Err("The feed sent an answer this window can't read.".into()); }
    if status == 403 { return Err("Refused: open this with glitchwall settings.".into()); }
    if !(200..300).contains(&status) { return Err(format!("Feed error {status}.")); }
    let body = std::str::from_utf8(&raw[split + 4..]).map_err(|_| "The feed's answer was not text.")?;
    Json::parse(body).map_err(|_| "The feed's answer was not readable.".to_string())
}

/// JavaScript's encodeURIComponent.
pub fn encode_uri_component(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { o.push(b as char) } else { o += &format!("%{b:02X}") }
    }
    o
}

// ---------------------------------------------------------------- tests
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    const REPLY: &str = include_str!("../../tests/fixtures/settings_reply.json");
    const CASES: &str = include_str!("../../tests/fixtures/settings_model.json");

    fn reply() -> Json { Json::parse(REPLY).unwrap() }
    fn model() -> Model { let mut m = Model::new(); assert!(m.load(&reply())); m }
    fn j(s: &str) -> Json { Json::Str(s.into()) }
    fn num(n: f64) -> Json { Json::Num(n) }

    /// Writes the fixture a real feed would answer with. Run by hand: `cargo test dump_reply -- --ignored`.
    #[test]
    #[ignore]
    fn dump_reply() {
        let sch = settings::test_schema();
        let r = sch.window(&Json::Obj(vec![]), &[], false);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/settings_reply.json");
        std::fs::write(path, crate::logs::dumps(&r) + "\n").unwrap();
    }

    #[derive(Default)]
    struct Fake { gets: Vec<Result<Json, String>>, posts: Vec<Result<Json, String>>, sent: Vec<Json>, got: usize }
    impl Api for Fake {
        fn get(&mut self) -> Result<Json, String> { self.got += 1; if self.gets.is_empty() { Err("down".into()) } else { self.gets.remove(0) } }
        fn post(&mut self, b: &Json) -> Result<Json, String> { self.sent.push(b.clone()); if self.posts.is_empty() { Err("down".into()) } else { self.posts.remove(0) } }
    }
    fn with_settings(m: &Model) -> Json { Json::Obj(vec![("settings".into(), Json::Obj(m.s.clone()))]) }

    // ---- the page's own answers, saved by tools/gen_settings_model_cases.js
    /// Put a model into the state a case describes.
    fn state(case: &Json) -> Model {
        let mut m = model();
        for (k, v) in case.get("set").entries() { settings::set(&mut m.s, k, v.clone()); }
        m.cleared = case.get("cleared").truthy();
        m.armed = case.get("armed").truthy();
        m.muted = case.get("muted").truthy();
        m.focus_help = case.get("focus").str().map(String::from);
        m.render_opts();
        m
    }
    fn readout_json(r: &Readout) -> Json {
        Json::Obj(vec![("l1".into(), j(&r.l1)), ("l2".into(), j(&r.l2)), ("bad".into(), Json::Bool(r.bad)),
            ("face".into(), r.font_key.as_deref().map(j).unwrap_or(Json::Null))])
    }

    #[test]
    fn names_and_texts_match_the_page() {
        let cases = Json::parse(CASES).unwrap();
        let rows = cases.get("words").items();
        assert!(rows.len() > 100, "{} cases", rows.len());
        for r in rows {
            let m = state(r);
            let (kind, v) = (r.get("kind").str().unwrap(), r.get("v").str().unwrap());
            assert_eq!(Some(m.opt_name(kind, v).as_str()), r.get("name").str(), "optName {kind} {v}");
            if let Some(t) = r.get("text").str() { assert_eq!(m.opt_text(kind, v), t, "optText {kind} {v} theme {:?}", m.val("theme")); }
        }
    }

    #[test]
    fn help_matches_the_page() {
        let cases = Json::parse(CASES).unwrap();
        let rows = cases.get("help").items();
        assert!(rows.len() > 300, "{} cases", rows.len());
        for r in rows {
            let m = state(r);
            let key = r.get("key").str().unwrap();
            let got = m.help_text(key).map(|x| readout_json(&x));
            let want = r.get("out");
            match (got, want.is_null()) {
                (Some(g), false) => assert_eq!(&g, want, "help {key} in {}", crate::logs::dumps(r.get("set"))),
                (None, true) => {}
                (g, _) => panic!("help {key}: rust {g:?}, page {want:?}"),
            }
        }
    }

    #[test]
    fn set_matches_the_page() {
        let cases = Json::parse(CASES).unwrap();
        let rows = cases.get("sets").items();
        assert!(rows.len() > 20, "{} cases", rows.len());
        for r in rows {
            let mut m = state(r);
            let mut now = 1000.0;
            let mut sounds = vec![];
            for st in r.get("steps").items() {
                m.set(st.get("k").str().unwrap(), st.get("v").clone(), st.get("now").truthy(), now);
                sounds.extend(m.take_sounds().into_iter().map(|s| s.name().to_string()));
                assert_eq!(m.due, Some(now + st.get("delay").num().unwrap()), "{}", crate::logs::dumps(r));
                now += 10.0;
            }
            let ctx = crate::logs::dumps(r);
            assert_eq!(Json::Obj(m.s.clone()), *r.get("S"), "S {ctx}");
            assert_eq!(Json::Obj(m.pending.clone()), *r.get("pending"), "pending {ctx}");
            assert_eq!(m.cleared, r.get("cleared").truthy(), "cleared {ctx}");
            assert_eq!(sounds, r.get("sounds").items().iter().map(|s| s.str().unwrap().to_string()).collect::<Vec<_>>(), "sounds {ctx}");
            assert_eq!(readout_json(&m.readout), *r.get("readout"), "readout {ctx}");
        }
    }

    #[test]
    fn reset_group_matches_the_page() {
        let cases = Json::parse(CASES).unwrap();
        let rows = cases.get("groups").items();
        assert!(rows.len() > 10, "{} cases", rows.len());
        for r in rows {
            let mut m = state(r);
            m.reset_group(r.get("group").str().unwrap(), 500.0);
            let ctx = crate::logs::dumps(r);
            assert_eq!(Json::Obj(m.s.clone()), *r.get("S"), "S {ctx}");
            assert_eq!(Json::Obj(m.pending.clone()), *r.get("pending"), "pending {ctx}");
            assert_eq!(m.due.is_some(), r.get("timer").truthy(), "timer {ctx}");
            assert_eq!(m.take_sounds().iter().map(|s| s.name().to_string()).collect::<Vec<_>>(),
                r.get("sounds").items().iter().map(|s| s.str().unwrap().to_string()).collect::<Vec<_>>(), "sounds {ctx}");
            assert_eq!(readout_json(&m.readout), *r.get("readout"), "readout {ctx}");
        }
    }

    #[test]
    fn options_match_the_page() {
        let cases = Json::parse(CASES).unwrap();
        let rows = cases.get("opts").items();
        assert!(rows.len() > 10, "{} cases", rows.len());
        for r in rows {
            let m = state(r);
            let ctx = crate::logs::dumps(r);
            let keys: Vec<Json> = m.group("options").iter().map(|k| j(k)).collect();
            assert_eq!(Json::Arr(keys), *r.get("keys"), "keys {ctx}");
            assert_eq!(m.has_options(), !r.get("hidden").truthy(), "hidden {ctx}");
            assert_eq!(m.opts_title, r.get("title").str().unwrap(), "title {ctx}");
            let gh = m.group_help.iter().find(|(n, _)| n == "options").unwrap().1.clone();
            assert_eq!(Json::Arr(vec![j(&gh.0), j(&gh.1)]), *r.get("group_help"), "group_help {ctx}");
            for (k, v) in r.get("knob_help").entries() {
                assert_eq!(m.knob_help.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str()), v.str(), "knob_help {k} {ctx}");
            }
        }
    }

    // ---- behaviour that is the model's own
    #[test]
    fn loads_defaults_and_differs() {
        let mut m = model();
        assert!(m.val("theme").is_some() && !m.d.is_empty());
        assert!(!m.differs("palette"));
        m.set("palette", j("nope"), false, 0.0);
        assert!(m.differs("palette") && m.group_live("look") && !m.group_live("motion"));
        assert!(!m.differs("not_a_setting"));
        assert!(!Model::new().load(&Json::Obj(vec![])), "a reply without settings is refused");
    }

    #[test]
    fn debounce_is_220_ms_and_each_change_restarts_it() {
        let mut m = model();
        let mut api = Fake { posts: vec![Ok(with_settings(&m))], ..Default::default() };
        m.set("glass", num(3.0), false, 1000.0);
        m.set("glass", num(4.0), false, 1100.0);
        m.tick(1300.0, &mut api);
        assert!(api.sent.is_empty(), "the second change moved the due time to 1320");
        m.tick(1320.0, &mut api);
        assert_eq!(api.sent.len(), 1);
        assert_eq!(crate::logs::dumps(&api.sent[0]), "{\"glass\": 4}", "only the last value of a key goes out");
        assert_eq!(m.due, None);
        m.set("label", j("hi"), true, 2000.0);
        assert_eq!(m.due, Some(2000.0), "a click or Enter goes at once");
    }

    #[test]
    fn a_new_theme_drops_the_tweaks_the_old_one_owned() {
        let mut m = model();
        let themes = m.choices("theme");
        m.set("glass", num(9.0), false, 0.0);
        m.set("palette", j("nope"), false, 0.0);
        m.set("label", j("mine"), false, 0.0);
        let before = m.val("theme").cloned();
        let other = themes.iter().find(|t| Some(j(t)) != before).unwrap().clone();
        m.set("theme", j(&other), true, 10.0);
        assert!(m.cleared && !m.differs("glass") && !m.differs("palette"));
        assert_eq!(m.val("label"), Some(&j("mine")), "the label is not the theme's");
        assert_eq!(m.pending.iter().find(|(k, _)| k == "glass").map(|(_, v)| v.clone()), kv(&m.d, "glass"));
        let help = m.help_text("theme").unwrap();
        assert!(help.l2.ends_with("Earlier tweaks cleared: the theme starts as it comes."), "{help:?}");
        m.set("grain", num(1.0), false, 20.0);
        assert!(!m.cleared, "any other change forgets it");
    }

    #[test]
    fn pause_keeps_the_cleared_note_and_sounds_follow_the_mute() {
        let mut m = model();
        m.cleared = true;
        m.set("paused", Json::Bool(true), true, 0.0);
        assert!(m.cleared);
        assert_eq!(m.take_sounds(), vec![Sound::OffAir]);
        assert_eq!(m.air_text(), "PAUSED");
        assert_eq!(m.pause_texts(), ("PAUSED", "PRESS TO RESUME"));
        m.muted = true;
        m.set("paused", Json::Bool(false), true, 0.0);
        assert!(m.take_sounds().is_empty());
        assert!(m.air_text().starts_with("ON AIR · "));
    }

    #[test]
    fn a_flush_shows_the_feed_s_settings_only_when_nothing_new_waits() {
        let mut m = model();
        let mut fed = m.s.clone();
        settings::set(&mut fed, "glass", num(1.0));
        let answer = Json::Obj(vec![("settings".into(), Json::Obj(fed)), ("refused".into(), Json::Arr(vec![j("port"), j("host")]))]);
        m.set("glass", num(7.0), true, 0.0);
        let body = m.begin_flush().unwrap();
        m.set("grain", num(2.0), true, 5.0);
        m.finish_flush(Ok(answer.clone()));
        assert_eq!(m.val("glass"), Some(&num(7.0)), "a newer change is still waiting, so the answer is not shown over it");
        assert_eq!((m.readout.l1.as_str(), m.readout.l2.as_str(), m.readout.bad), ("NOT SAVED", "port, host", true));
        assert_eq!(m.led_feed, Led::Green);
        assert_eq!(crate::logs::dumps(&body), "{\"glass\": 7}");
        m.pending.clear();
        m.finish_flush(Ok(answer));
        assert_eq!(m.val("glass"), Some(&num(1.0)));
        m.finish_flush(Err("Feed error 500.".into()));
        assert_eq!((m.led_feed, m.readout.l1.as_str(), m.readout.l2.as_str()), (Led::Red, "NO CONNECTION", "Feed error 500."));
    }

    #[test]
    fn reset_all_needs_two_presses_and_the_arming_runs_out() {
        let mut m = model();
        let mut api = Fake::default();
        m.press_reset_all(0.0, &mut api);
        assert!(m.armed && m.led_reset == Led::Amber && m.resetall_text() == "PRESS AGAIN");
        assert_eq!(m.readout.l1, "RESET ALL · PRESS AGAIN");
        assert!(api.sent.is_empty());
        m.focus_help = Some("glass".into());
        m.tick(3999.0, &mut api);
        assert!(m.armed);
        m.tick(4000.0, &mut api);
        assert!(!m.armed && m.led_reset == Led::Off && m.resetall_text() == "RESET ALL");
        assert_eq!(m.readout.l1.split(" · ").next(), Some("GLASS"), "after 4 s the readout goes back to what the pointer is on");
        assert!(api.sent.is_empty());
    }

    #[test]
    fn reset_all_second_press_posts_and_waits_for_the_restart() {
        let mut m = model();
        m.set("glass", num(9.0), false, 0.0);
        let fresh = with_settings(&model());
        let mut reply = fresh.entries().to_vec();
        reply.push(("restarting".into(), Json::Bool(true)));
        let mut api = Fake { posts: vec![Ok(Json::Obj(reply))], gets: vec![Err("down".into()), Err("down".into()), Ok(fresh.clone())], ..Default::default() };
        m.press_reset_all(10_000.0, &mut api);
        m.press_reset_all(11_000.0, &mut api);
        assert_eq!(crate::logs::dumps(&api.sent[0]), "{\"reset\": true}");
        assert!(m.busy && m.pending.is_empty() && m.due.is_none());
        assert_eq!((m.led_feed, m.readout.l1.as_str()), (Led::Amber, "RESTARTING THE WALLPAPER…"));
        assert!(!m.differs("glass"));
        m.tick(12_999.0, &mut api);
        assert_eq!(api.got, 0, "the old feed lets go first: 2 s");
        m.tick(13_000.0, &mut api);
        m.tick(13_499.0, &mut api);
        assert_eq!(api.got, 1, "then a try every 500 ms");
        m.tick(13_500.0, &mut api);
        assert!(m.busy);
        m.tick(14_000.0, &mut api);
        assert!(!m.busy && !m.restarting());
        assert_eq!((m.led_feed, m.readout.l1.as_str()), (Led::Green, "RESET DONE"));
        assert!(m.readout.l2.ends_with("restarted fresh."));
    }

    #[test]
    fn reset_all_gives_up_after_forty_tries_but_still_finishes() {
        let mut m = model();
        let mut api = Fake { posts: vec![Ok(Json::Obj(vec![("settings".into(), Json::Obj(m.s.clone())), ("restarting".into(), Json::Bool(true))]))], ..Default::default() };
        m.press_reset_all(0.0, &mut api);
        m.press_reset_all(1.0, &mut api);
        let mut t = 2001.0;
        for _ in 0..40 { assert!(m.busy); m.tick(t, &mut api); t += 500.0; }
        assert_eq!(api.got, 40);
        assert!(!m.busy && m.readout.l1 == "RESET DONE");
    }

    #[test]
    fn reset_all_other_answers() {
        for (reply, l1, bad, led) in [
            (Ok(Json::Obj(vec![("settings".into(), Json::Obj(vec![])), ("refused".into(), Json::Arr(vec![j("reset")]))])), "RESET NOT AVAILABLE", true, Led::Off),
            (Ok(Json::Obj(vec![("settings".into(), Json::Obj(vec![]))])), "RESET DONE", false, Led::Off),
            (Err("Feed error 500.".to_string()), "RESET FAILED", true, Led::Red),
        ] {
            let mut m = model();
            let mut api = Fake { posts: vec![reply], ..Default::default() };
            m.press_reset_all(0.0, &mut api);
            m.press_reset_all(1.0, &mut api);
            assert_eq!((m.readout.l1.as_str(), m.readout.bad, m.led_feed, m.busy), (l1, bad, led, false), "{l1}");
        }
        let mut m = model();
        let mut api = Fake { posts: vec![Err("Feed error 500.".into())], ..Default::default() };
        m.press_reset_all(0.0, &mut api);
        m.press_reset_all(1.0, &mut api);
        assert_eq!(m.readout.l2, "Feed error 500. Try: glitchwall reset");
    }

    #[test]
    fn the_follow_runs_every_3_s_and_leaves_pending_changes_alone() {
        let mut m = model();
        let mut other = m.s.clone();
        settings::set(&mut other, "glass", num(2.0));
        let seen = Json::Obj(vec![("settings".into(), Json::Obj(other))]);
        let mut api = Fake { gets: vec![Ok(seen.clone()), Ok(seen.clone()), Err("x".into())], ..Default::default() };
        m.start_follow(0.0);
        m.tick(2999.0, &mut api);
        assert_eq!(api.got, 0);
        m.set("grain", num(1.0), false, 3000.0);
        m.tick(3000.0, &mut api);
        assert_eq!(api.got, 0, "a change waiting to go out: skip this round");
        assert_eq!(m.val("glass"), kv(&m.d, "glass").as_ref());
        m.pending.clear(); m.due = None;
        m.tick(6000.0, &mut api);
        assert_eq!(m.val("glass"), Some(&num(2.0)), "another window changed it: the follow shows it");
        m.busy = true;
        m.tick(9000.0, &mut api);
        assert_eq!(api.got, 1, "not while a reset runs");
        m.busy = false;
        m.tick(12_000.0, &mut api);
        assert_eq!(m.led_feed, Led::Green);
        m.tick(15_000.0, &mut api);
        assert_eq!(m.led_feed, Led::Red, "an unreachable feed turns the light red");
        assert_eq!(m.next_due(), Some(18_000.0));
    }

    #[test]
    fn background_options_follow_the_background() {
        let mut m = model();
        let with_opts = m.c.iter().find(|(k, _)| k == "options").map(|(_, v)| v.entries().to_vec()).unwrap_or_default();
        let (bg, keys) = with_opts.iter().find(|(_, v)| !v.items().is_empty()).map(|(b, v)| (b.clone(), v.items().len())).expect("a background with options");
        m.set("rain", j(&bg), true, 0.0);
        assert_eq!(m.group("options").len(), keys);
        assert!(m.has_options() && m.opts_title == format!("{} OPTIONS", bg.to_uppercase()));
        let k = m.group("options")[0].clone();
        assert!(m.help_text(&k).is_some(), "an option knob explains itself");
        m.set(&k, j("x"), true, 1.0);
        assert_eq!(m.take_sounds().last(), Some(&Sound::Click));
        m.set("rain", j("theme"), true, 2.0);
        assert!(m.group("options").len() != keys || m.opts_title != format!("{} OPTIONS", bg.to_uppercase()) || m.active_bg() == Some(bg));
    }

    #[test]
    fn one_control_reset_leaves_mode_and_label() {
        let mut m = model();
        m.set("mode", j("art"), true, 0.0);
        m.set("label", j("x"), true, 0.0);
        m.set("glass", num(1.0), true, 0.0);
        assert!(!m.reset_one("mode", 1.0) && !m.reset_one("label", 1.0));
        assert!(m.reset_one("glass", 1.0) && !m.differs("glass"));
        assert!(!m.reset_one("glass", 2.0), "already the default");
        assert!(!m.reset_one("unknown", 2.0));
    }

    #[test]
    fn hostile_values_do_not_panic() {
        let mut m = model();
        let long = "x".repeat(10_000);
        for kind in ["theme", "palette", "rain", "font", "transition", "mode", "corner", "masked", "constructor", "", ":", "reset:", "theme:"] {
            for v in [long.as_str(), "", "💥", "theme", "__proto__"] {
                let _ = (m.opt_name(kind, v), m.opt_text(kind, v));
            }
            let _ = m.help_text(&format!("{kind}:{long}"));
            m.help(Some(kind));
        }
        let deep = Json::parse(&format!("{}1{}", "[".repeat(400), "]".repeat(400))).unwrap();
        m.set("glass", deep.clone(), true, 0.0);
        m.set("theme", Json::Null, true, 0.0);
        m.set("label", j(&long), true, 0.0);
        let _ = (m.drum_pos(), m.air_text(), m.active_bg());
        m.finish_flush(Ok(Json::Arr(vec![deep])));
        m.finish_flush(Ok(Json::Obj(vec![("settings".into(), j("no")), ("refused".into(), j("no"))])));
        let mut api = Fake { gets: vec![Ok(Json::Null)], ..Default::default() };
        m.start_follow(0.0);
        m.tick(3000.0, &mut api);
        m.help(Some("reset:nope"));
        m.reset_group("nope", 0.0);
        let mut empty = Model::new();
        empty.help(Some("theme"));
        let _ = (empty.drum_pos(), empty.air_text(), empty.opt_text("font", "x"));
    }

    #[test]
    fn js_values_print_like_javascript() {
        assert_eq!(js_str(Some(&num(5.0))), "5");
        assert_eq!(js_str(Some(&num(-0.0))), "0");
        assert_eq!(js_str(Some(&num(2.5))), "2.5");
        assert_eq!(js_str(Some(&Json::Bool(true))), "true");
        assert_eq!(js_str(None), "undefined");
        assert_eq!(js_str(Some(&Json::Null)), "null");
        assert_eq!(encode_uri_component("a b/é~"), "a%20b%2F%C3%A9~");
    }

    // ---- the client, against a fake feed on a scratch port (never the installed wallpaper)
    /// Serve one canned answer; returns the port and what the client sent.
    fn serve(answer: Vec<u8>) -> (u16, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" { break; }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") { len = n.trim().parse().unwrap_or(0); }
                head += &line;
            }
            let mut body = vec![0u8; len];
            r.read_exact(&mut body).ok();
            s.write_all(&answer).ok();
            head + &String::from_utf8_lossy(&body)
        });
        (port, h)
    }
    fn http(status: &str, body: &str) -> Vec<u8> { format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes() }
    fn client(port: u16) -> FeedClient { FeedClient::new(port, "k e/y", |_| true).unwrap() }

    #[test]
    fn the_client_asks_the_right_way() {
        let (port, h) = serve(http("200 OK", REPLY));
        let mut c = client(port);
        let got = c.post(&Json::Obj(vec![("glass".into(), num(3.0))])).unwrap();
        assert!(got.get("settings").entries().len() > 5);
        let sent = h.join().unwrap();
        assert!(sent.starts_with("POST /settings?key=k%20e%2Fy HTTP/1.1\r\n"), "{sent}");
        assert!(sent.contains(&format!("Host: 127.0.0.1:{port}\r\n")) && sent.contains(&format!("Origin: http://127.0.0.1:{port}\r\n")));
        assert!(sent.contains("Content-Type: application/json\r\n") && sent.ends_with("{\"glass\": 3}"), "{sent}");
        let (port, h) = serve(http("200 OK", "{}"));
        client(port).get().unwrap();
        let sent = h.join().unwrap();
        assert!(sent.starts_with("GET /settings?key=") && !sent.contains("Origin"), "{sent}");
    }

    #[test]
    fn the_client_refuses_a_port_that_is_not_ours() {
        assert!(FeedClient::new(1, "k", |_| false).is_err());
    }

    #[test]
    fn the_client_reports_errors_in_the_page_s_words() {
        for (status, body, want) in [
            ("403 Forbidden", "no", "Refused: open this with glitchwall settings."),
            ("500 Oops", "no", "Feed error 500."),
            ("404 Not Found", "{}", "Feed error 404."),
            ("302 Found", "{}", "Feed error 302."),
            ("200 OK", "not json", "The feed's answer was not readable."),
            ("200 OK", "", "The feed's answer was not readable."),
        ] {
            let (port, h) = serve(http(status, body));
            assert_eq!(client(port).get().unwrap_err(), want, "{status} {body}");
            h.join().unwrap();
        }
    }

    #[test]
    fn the_client_survives_hostile_answers() {
        // deep nesting: the parser refuses it, no crash
        let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        let (port, h) = serve(http("200 OK", &deep));
        assert!(client(port).get().is_err()); h.join().unwrap();
        // far too big
        let (port, h) = serve(http("200 OK", &format!("\"{}\"", "a".repeat(2 << 20))));
        assert_eq!(client(port).get().unwrap_err(), "The feed's answer is too big."); h.join().unwrap();
        // chunked, cut short, not HTTP, not UTF-8, wrong types
        let (port, h) = serve(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n".to_vec());
        assert!(client(port).get().is_err()); h.join().unwrap();
        let (port, h) = serve(b"HTTP/1.1 200 OK\r\nContent-Le".to_vec());
        assert!(client(port).get().is_err()); h.join().unwrap();
        let (port, h) = serve(b"garbage".to_vec());
        assert!(client(port).get().is_err()); h.join().unwrap();
        let (port, h) = serve([&b"HTTP/1.1 200 OK\r\n\r\n"[..], &[0xff, 0xfe][..]].concat());
        assert!(client(port).get().is_err()); h.join().unwrap();
        let (port, h) = serve(http("200 OK", "[1,2,3]"));
        let v = client(port).get().unwrap(); h.join().unwrap();
        let mut m = model();
        m.finish_flush(Ok(v));
        assert!(m.val("theme").is_some(), "a reply of the wrong shape changes nothing");
        // nothing listening
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        assert!(client(port).get().is_err());
    }
}
