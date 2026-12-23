//! HTTP checks of the feed (`glitchwall feed`, piece 2a of docs/native-plan.md). One feed for all of them, on its own
//! port with a fresh state folder (key, settings.json), fed events through a seed file it follows; the checks take
//! turns, and each looks only at what it adds. It ends with this test run (--parent).
//!
//! What the feed should say for a given settings file is saved in tests/fixtures/feed.json, recorded from the Python
//! feed (git tag python-last) when it was retired (piece 6c).

use crate::common::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime};

const SECRET: &str = "abc123secretvalue";
const AMBIENT_KINDS: [&str; 8] = ["$", "PS>", "read", "edit", "write", "find", "web", "agent"];

struct Feed { home: PathBuf, seed: PathBuf, port: u16, turn: Mutex<()>, bump: AtomicU64, _kid: Mutex<Kid> }

fn fx() -> &'static Value {
    static FX: OnceLock<Value> = OnceLock::new();
    FX.get_or_init(|| fixture("feed"))
}

fn feed() -> &'static Feed {
    static F: OnceLock<Feed> = OnceLock::new();
    F.get_or_init(|| {
        let home = home("gw-parity-", Some(&json!({})));
        let seed = home.join("seed.jsonl");
        std::fs::write(&seed, "").unwrap();
        let port = free_port();
        let kid = spawn(&["feed", "--port", &port.to_string(), "--seed", &s(&seed), "--parent", &std::process::id().to_string()],
                        &[("GLITCHWALL_HOME", &s(&home))]);
        up(port, 10.0);
        Feed { home, seed, port, turn: Mutex::new(()), bump: AtomicU64::new(0), _kid: Mutex::new(kid) }
    })
}

/// the shared feed, for this check alone; settings go back to {} when the check ends, passed or not
struct Turn { f: &'static Feed, _g: MutexGuard<'static, ()> }
impl Drop for Turn { fn drop(&mut self) { self.settings(&json!({})); } }

fn turn() -> Turn {
    let f = feed();
    Turn { f, _g: f.turn.lock().unwrap_or_else(|e| e.into_inner()) }
}

impl Turn {
    fn port(&self) -> u16 { self.f.port }
    fn host(&self) -> String { format!("127.0.0.1:{}", self.f.port) }
    fn me(&self) -> String { format!("http://127.0.0.1:{}", self.f.port) }

    /// writes settings.json with a new modification time every time, however fast the writes come
    fn settings(&self, v: &Value) { self.write_settings(&v.to_string()); }

    fn write_settings(&self, text: &str) {
        let f = self.f.home.join("settings.json");
        std::fs::write(&f, text).unwrap();
        let bump = self.f.bump.fetch_add(1, Ordering::Relaxed) + 1;
        let t = SystemTime::now() + Duration::from_secs(bump);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(t).unwrap();
    }

    fn get(&self, path: &str, headers: &[(&str, &str)]) -> Resp { http(self.port(), "GET", path, headers, None).unwrap() }

    fn get_plain(&self, path: &str) -> Resp { let h = self.host(); self.get(path, &[("Host", &h)]) }

    fn fetch(&self, since: &str) -> Value { self.get_plain(&format!("/feed?key={KEY}&since={since}")).json() }

    fn last(&self) -> u64 { self.fetch("0")["last"].as_u64().unwrap() }

    fn add(&self, evs: &[Value]) {
        let mut f = std::fs::OpenOptions::new().append(true).open(&self.f.seed).unwrap();
        for e in evs { writeln!(f, "{e}").unwrap(); }
    }

    fn settle(&self) { std::thread::sleep(Duration::from_millis(400)); }   // the seed file is followed every 50 ms

    fn new_events(&self, since: &str) -> Vec<String> {
        self.fetch(since)["events"].as_array().unwrap().iter().map(|e| e["text"].as_str().unwrap().to_string()).collect()
    }

    /// the settings window's API: origin None (no Origin header), "me" (the feed's own address) or any other
    fn settings_req(&self, method: &str, key: &str, body: Option<&[u8]>, origin: Option<&str>, ctype: &str, host: Option<&str>) -> (u16, Value) {
        let me = self.me();
        let host = host.map(String::from).unwrap_or_else(|| self.host());
        let mut hd: Vec<(&str, &str)> = vec![("Host", &host)];
        if let Some(o) = origin { hd.push(("Origin", if o == "me" { &me } else { o })); }
        if body.is_some() { hd.push(("Content-Type", ctype)); }
        let r = http(self.port(), method, &format!("/settings?key={key}"), &hd, body).unwrap();
        (r.status, if r.body.is_empty() { Value::Null } else { r.json() })
    }

    fn read_window(&self, origin: Option<&str>) -> (u16, Value) { self.settings_req("GET", KEY, None, origin, "", None) }

    fn post(&self, body: &Value) -> (u16, Value) {
        self.settings_req("POST", KEY, Some(body.to_string().as_bytes()), Some("me"), "application/json", None)
    }

    fn expected_window(&self, settings: &Value, refused: &Value) -> Value {
        let mut w = json!({"settings": settings, "refused": refused});
        for (k, v) in fx()["window_static"].as_object().unwrap() { w[k] = v.clone(); }
        w["running"] = json!(true);
        w["restarting"] = json!(false);
        w
    }
}

fn pick(d: &Value, keys: &Value) -> Value {
    let mut out = json!({});
    for k in keys.as_object().unwrap().keys() { out[k] = d[k].clone(); }
    out
}

// ---------------------------------------------------------------- the checks

#[test]
fn good_request_redacts() {
    let t = turn();
    let last = t.last();
    t.add(&[json!({"kind": "$", "ref": "a1", "text": format!("export API_TOKEN={SECRET}"), "proj": "p"}),
            json!({"kind": "out", "ref": "a1", "text": "ok", "proj": "p"})]);
    t.settle();
    let r = t.get_plain(&format!("/feed?key={KEY}&since={last}"));
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Content-Type"), Some("application/json"));
    assert_eq!(r.header("Cache-Control"), Some("no-store"));
    let d = r.json();
    let evs = d["events"].as_array().unwrap();
    assert_eq!(evs.iter().map(|e| e["kind"].clone()).collect::<Vec<_>>(), vec![json!("$"), json!("out")]);
    assert_eq!(evs.iter().map(|e| e["id"].clone()).collect::<Vec<_>>(), vec![json!(last + 1), json!(last + 2)]);
    assert_eq!(d["last"], json!(last + 2));
    assert!(!r.text().contains(SECRET));
    assert_eq!(d["paused"], json!(false));
    assert_eq!(d["mode"], json!("live"));
}

#[test]
fn cors_echo_only_for_allowed_origin() {
    let t = turn();
    let host = t.host();
    for origin in ["null".to_string(), format!("http://127.0.0.1:{}", t.port()), format!("http://localhost:{}", t.port())] {
        let r = t.get(&format!("/feed?key={KEY}"), &[("Host", &host), ("Origin", &origin)]);
        assert_eq!(r.status, 200, "{origin}");
        assert_eq!(r.header("Access-Control-Allow-Origin"), Some(origin.as_str()));
        assert_eq!(r.header("Vary"), Some("Origin"));
    }
    assert_eq!(t.get_plain(&format!("/feed?key={KEY}")).header("Access-Control-Allow-Origin"), None);
}

#[test]
fn safe_headers_everywhere() {
    let t = turn();
    for path in [format!("/feed?key={KEY}"), "/feed".into(), "/nope".into()] {
        let r = t.get_plain(&path);
        assert_eq!(r.header("X-Content-Type-Options"), Some("nosniff"), "{path}");
        assert_eq!(r.header("X-Frame-Options"), Some("SAMEORIGIN"), "{path}");
        assert_eq!(r.header("Content-Security-Policy"), Some("frame-ancestors 'self'"), "{path}");
        assert_eq!(r.header("Referrer-Policy"), Some("no-referrer"), "{path}");
    }
}

#[test]
fn refusals() {
    let t = turn();
    let p = t.port();
    let host = t.host();
    let evil = format!("evil.example:{p}");
    let short = format!("/feed?key={}", &KEY[..KEY.len() - 1]);
    let good = format!("/feed?key={KEY}");
    let cases: Vec<(&str, &str, Vec<(&str, &str)>)> = vec![
        ("no key", "/feed", vec![("Host", &host)]),
        ("bad key", "/feed?key=nope", vec![("Host", &host)]),
        ("short key", &short, vec![("Host", &host)]),
        ("no host", &good, vec![("X-None", "1")]),
        ("rebinding host", &good, vec![("Host", &evil)]),
        ("web origin", &good, vec![("Host", &host), ("Origin", "https://evil.example")]),
        ("other local server", &good, vec![("Host", &host), ("Origin", "http://localhost:3000")]),
    ];
    for (name, path, headers) in cases {
        let r = t.get(path, &headers);
        assert_eq!(r.status, 403, "{name}");
        assert!(r.body.is_empty(), "{name}");
        assert_eq!(r.header("Access-Control-Allow-Origin"), None, "{name}");
    }
    let log = std::fs::read_to_string(t.f.home.join("last-refused.txt")).unwrap();
    assert!(log.contains("origin=http://localhost:3000"), "{log}");   // the last one turned away
    assert!(!log.contains(KEY));
}

#[test]
fn unknown_path_404() {
    let t = turn();
    for p in ["/../key", "/feedx", "/nope.js", "/fonts", "/fonts/", "/fonts/../../settings.py", "/..%2f..%2fsettings.py",
              "/%2e%2e/settings.py", "/..\\settings.py", "/C:/Windows/win.ini", "/fonts/licenses/../../../key"] {
        let r = t.get_plain(p);
        assert_eq!((r.status, r.body.is_empty()), (404, true), "{p}");
    }
}

// ---- piece 2b: the page, the settings window, the settings in the feed

#[test]
fn static_files() {
    let t = turn();
    for (p, name) in [("/", "index.html"), ("/index.html", "index.html"), ("/looks.js", "looks.js"),
                      ("/fonts/VT323-Regular.ttf", "fonts/VT323-Regular.ttf"), ("/index.html?screen=1", "index.html")] {
        let r = t.get_plain(p);
        assert_eq!(r.status, 200, "{p}");
        assert!(r.body == std::fs::read(wallpaper().join(name)).unwrap(), "{p}: not the file's bytes");
        assert_eq!(r.header("Cache-Control"), Some("no-store"), "{p}");
        assert_eq!(r.header("Access-Control-Allow-Origin"), None, "{p}");
    }
    assert_eq!(t.get_plain("/index.html").header("Content-Type"), Some("text/html"));
    assert!(t.get_plain("/looks.js").header("Content-Type").unwrap().contains("javascript"));
    let r = t.get_plain("/config.js");   // the key stays in the page address (#key=), out of every file
    assert_eq!((r.status, r.body.as_slice()), (200, b"// the key is in the page address\n".as_slice()));
    let evil = format!("evil.example:{}", t.port());
    for headers in [vec![("Host", evil.as_str())], vec![("X-None", "1")]] {
        let r = t.get("/index.html", &headers);
        assert_eq!((r.status, r.body.is_empty()), (403, true), "{headers:?}");
    }
}

#[test]
fn feed_fields_from_settings() {
    let t = turn();
    for case in fx()["feed_cases"].as_array().unwrap() {
        t.settings(&case["settings"]);
        assert_eq!(pick(&t.fetch("0"), &case["expected"]), case["expected"], "{}", case["settings"]);
    }
}

#[test]
fn broken_file_keeps_last_good() {
    let t = turn();
    t.settings(&json!({"theme": "neon", "paused": false}));
    assert_eq!(t.fetch("0")["look"]["theme"], json!("neon"));
    t.write_settings("{oops");
    let d = t.fetch("0");
    assert_eq!((&d["look"]["theme"], &d["paused"]), (&json!("neon"), &json!(false)));
    let (_, w) = t.read_window(Some("me"));   // the window reads the file itself: unreadable counts as paused
    assert_eq!(w["settings"]["paused"], json!(true));
    t.write_settings("\u{feff}{\"theme\": \"neon\", \"paused\": true}");   // PowerShell's BOM is fine
    assert_eq!(t.fetch("0")["paused"], json!(true));
}

// ---- the settings window's API

#[test]
fn settings_read() {
    let t = turn();
    for case in fx()["window_cases"].as_array().unwrap() {
        t.settings(&case["settings"]);
        let mut last = Value::Null;
        for origin in [None, Some("me"), Some("null")] {
            let (st, d) = t.read_window(origin);
            assert_eq!(st, 200);
            assert_eq!(d, t.expected_window(&case["window_settings"], &json!([])), "{} {origin:?}", case["settings"]);
            last = d;
        }
        assert!(!last["settings"].to_string().to_lowercase().replace("mask", "").contains("key"));
    }
}

#[test]
fn settings_change_saves() {
    let t = turn();
    let f = &fx()["post_change"];
    let (st, d) = t.post(&f["body"]);
    assert_eq!(st, 200);
    assert_eq!(d, t.expected_window(&f["settings"], &f["refused"]));
    assert_eq!((&d["settings"]["cards"], &d["settings"]["mask_email"], &d["settings"]["label"]), (&json!(2), &json!(false), &json!("héllo ☃")));
    let text = std::fs::read_to_string(t.f.home.join("settings.json")).unwrap();
    assert_eq!(json!(text), f["file_text"]);   // byte for byte as the Python wrote it
    assert!(!std::fs::read_dir(&t.f.home).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
    assert_eq!(pick(&t.fetch("0"), &f["feed"]), f["feed"]);
    let (st, d) = t.post(&json!([1, 2]));   // not an object: no changes, saved as it is
    assert_eq!((st, &d["refused"]), (200, &json!([])));
}

#[test]
fn settings_reset_all() {
    let t = turn();
    let f = &fx()["post_reset"];
    t.post(&json!({"theme": "neon", "cards": 1, "font": "doto", "mask_user": false, "mode": "ambient", "paused": true}));
    let (st, d) = t.post(&json!({"reset": true, "glass": 30, "linger": 0}));
    assert_eq!(st, 200);
    let got = pick(&d["settings"], &json!({"theme": 0, "cards": 0, "font": 0, "mask_user": 0, "mode": 0, "paused": 0, "glass": 0}));
    assert_eq!(got, json!({"theme": "phosphor", "cards": 4, "font": "theme", "mask_user": true,
                           "mode": "ambient", "paused": true, "glass": 30}));   // mode and pause are kept
    assert_eq!(d, t.expected_window(&f["settings"], &f["refused"]));
    assert_eq!(d["restarting"], json!(false));   // no built-in host here, so nothing to restart
    let (_, d) = t.post(&json!({"reset": "yes", "cards": 2}));   // only true resets
    assert_eq!((&d["settings"]["cards"], &d["settings"]["glass"]), (&json!(2), &json!(30)));
}

#[test]
fn settings_refusals() {
    let t = turn();
    t.settings(&json!({}));
    let paused = br#"{"paused": true}"#.as_slice();
    let x43 = "x".repeat(43);
    let evil = format!("evil.example:{}", t.port());
    let j = "application/json";
    let cases: Vec<(&str, &str, &str, Option<&[u8]>, Option<&str>, &str, Option<&str>)> = vec![
        ("wrong key", "POST", &x43, Some(paused), Some("me"), j, None),
        ("no origin", "POST", KEY, Some(paused), None, j, None),
        ("other site", "POST", KEY, Some(paused), Some("https://evil.example"), j, None),
        ("file page", "POST", KEY, Some(paused), Some("null"), j, None),   // or a sandboxed frame
        ("other local server", "POST", KEY, Some(paused), Some("http://localhost:3000"), j, None),
        ("form post", "POST", KEY, Some(b"paused=true"), Some("me"), "application/x-www-form-urlencoded", None),
        ("text post", "POST", KEY, Some(paused), Some("me"), "text/plain", None),
        ("json-ish post", "POST", KEY, Some(paused), Some("me"), "application/json-x", None),
        ("rebinding", "POST", KEY, Some(paused), Some("me"), j, Some(&evil)),
        ("read, wrong key", "GET", &x43, None, Some("me"), j, None),
        ("read, other site", "GET", KEY, None, Some("https://evil.example"), j, None),
        ("read, rebinding", "GET", KEY, None, Some("me"), j, Some(&evil)),
    ];
    for (name, method, key, body, origin, ctype, host) in cases {
        assert_eq!(t.settings_req(method, key, body, origin, ctype, host), (403, Value::Null), "{name}");
    }
    assert_eq!(t.settings_req("POST", KEY, Some(paused), Some("me"), "application/json; charset=utf-8", None).0, 200);
    t.settings(&json!({}));
    assert_eq!(t.settings_req("POST", KEY, Some(b"{nope"), Some("me"), j, None).0, 400);
    assert_eq!(t.settings_req("POST", KEY, Some(b"\xff{\"paused\": true}"), Some("me"), j, None).0, 400);
    assert_eq!(t.settings_req("POST", KEY, Some(&[b'x'; 8193]), Some("me"), j, None).0, 400);   // too long
    let (host, me) = (t.host(), t.me());
    for length in ["abc", "0", "-1", "8193"] {   // a Content-Length that won't do
        let r = http(t.port(), "POST", &format!("/settings?key={KEY}"),
                     &[("Host", &host), ("Origin", &me), ("Content-Type", j), ("Content-Length", length)], None).unwrap();
        assert_eq!(r.status, 400, "Content-Length {length}");
    }
    assert_eq!(t.fetch("0")["paused"], json!(false));
}

#[test]
fn commands_only_and_pause() {
    let t = turn();
    let last = t.last().to_string();
    t.add(&[json!({"kind": "$", "text": "cmd"}), json!({"kind": "out", "text": "its output"}), json!({"kind": "err", "text": "e"})]);
    t.settle();
    t.settings(&json!({"commands_only": true}));
    assert_eq!(t.new_events(&last), vec!["cmd"]);
    t.settings(&json!({"paused": true}));
    let d = t.fetch(&last);
    assert_eq!((&d["events"], &d["paused"]), (&json!([]), &json!(true)));
}

#[test]
fn resume_never_replays_the_pause() {
    let t = turn();
    let last = t.last().to_string();
    t.add(&[json!({"kind": "$", "text": "queued, not yet shown"})]);
    t.settle();
    t.settings(&json!({"paused": true}));
    assert_eq!(t.fetch(&last)["events"], json!([]));
    t.add(&[json!({"kind": "$", "text": "typed while paused"})]);
    t.settle();
    t.settings(&json!({}));
    t.add(&[json!({"kind": "$", "text": "after resume"})]);
    t.settle();
    assert_eq!(t.new_events(&last), vec!["after resume"]);
    let last = t.last().to_string();
    t.settings(&json!({"mode": "art"}));   // art mode clears the screen the same way
    t.add(&[json!({"kind": "$", "text": "during art"})]);
    t.settle();
    let d = t.fetch(&last);
    assert_eq!((&d["events"], &d["mode"]), (&json!([]), &json!("art")));
    t.settings(&json!({"mode": "live"}));
    assert!(t.new_events(&last).is_empty());
}

#[test]
fn batch_and_keep() {
    let t = turn();
    let last = t.last().to_string();
    t.add(&(0..70).map(|i| json!({"kind": "$", "text": format!("n{i}")})).collect::<Vec<_>>());
    std::thread::sleep(Duration::from_millis(800));
    let d = t.fetch(&last);
    let evs = d["events"].as_array().unwrap();
    assert_eq!(evs.len(), 60);                                     // BATCH: the newest 60
    assert_eq!(evs.last().unwrap()["text"], json!("n69"));
    assert_eq!(t.new_events("junk").last().unwrap(), "n69");      // a since that isn't a number reads as 0
}

// ---- piece 2c: ambient mode follows the setting, no restart

fn is_hex(s: &str, n: usize) -> bool { s.len() == n && s.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) }

#[test]
fn ambient_mode() {
    let t = turn();
    let last = t.last().to_string();
    t.settings(&json!({"mode": "ambient"}));
    let mut evs = Vec::new();
    for _ in 0..40 {   // the mode is looked at once a second; an episode's first call comes at once
        std::thread::sleep(Duration::from_millis(100));
        evs = t.fetch(&last)["events"].as_array().unwrap().clone();
        if !evs.is_empty() { break; }
    }
    assert!(!evs.is_empty());
    let d = t.fetch(&last);
    assert_eq!((&d["mode"], &d["label"]), (&json!("ambient"), &fx()["ambient_label"]));
    let projects = fx()["ambient_projects"].as_array().unwrap();
    for e in &evs {
        let kind = e["kind"].as_str().unwrap();
        assert!(AMBIENT_KINDS.contains(&kind) || kind == "out" || kind == "err", "{e}");
        assert!(projects.contains(&e["proj"]), "{e}");
        assert!(is_hex(e["session"].as_str().unwrap(), 4), "{e}");
        assert!(is_hex(e["ref"].as_str().unwrap(), 12), "{e}");
        assert_eq!(e["side"], json!(kind == "agent"), "{e}");
        let ts = e["ts"].as_str().unwrap();
        assert!(ts.ends_with("+00:00") || ts.ends_with('Z'), "{e}: not UTC");
        let mut keys: Vec<&String> = e.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, ["id", "kind", "proj", "ref", "session", "side", "text", "ts"], "{e}");
    }
    t.settings(&json!({}));
    std::thread::sleep(Duration::from_millis(1500));   // back in live mode: the made-up sessions stop before the next check counts events
}

#[test]
fn long_text_clipped() {
    let t = turn();
    let last = t.last().to_string();
    t.add(&[json!({"kind": "out", "text": "é".repeat(2000), "proj": "p".repeat(100)})]);
    t.settle();
    let e = t.fetch(&last)["events"][0].clone();
    assert_eq!((e["text"].as_str().unwrap().chars().count(), e["proj"].as_str().unwrap().chars().count()), (1600, 60));
}
