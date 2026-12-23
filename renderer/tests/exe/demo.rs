//! `glitchwall demo` (piece 2c of docs/native-plan.md), in live (the scripted session), ambient and art mode, with a
//! fresh state folder whose settings.json changes the theme and a slider: the demo takes the look from the settings
//! plus what it is given (--rain stars) and everything else from the defaults. What it should say is saved in
//! tests/fixtures/demo.json, recorded from the Python demo (git tag python-last) when it was retired (piece 6c); the
//! fake keys in it carry the invisible marker of the fixture-text tool, taken out here.

use crate::common::*;
use serde_json::{Value, json};
use std::time::Duration;

const KINDS: [&str; 8] = ["$", "PS>", "read", "edit", "write", "find", "web", "agent"];
const FAKE_SECRETS: [&str; 3] = ["live_51HdemoNotARealKey", "demoDemoDemoDemoDemo", "hunter2"];

fn fx() -> Value {
    let text = std::fs::read_to_string(root().join("tests").join("fixtures").join("demo.json")).unwrap().replace('\u{e000}', "");
    serde_json::from_str(&text).unwrap()
}

struct Demo { mode: &'static str, port: u16, home: std::path::PathBuf, config: String, key: String, fx: Value, _kid: Kid }

/// `window.FEED = {...};` as config.js says it
fn feed_json(config: &str) -> Value {
    let inner = config.strip_prefix("window.FEED = ").and_then(|r| r.strip_suffix(";\n")).unwrap_or_else(|| panic!("config.js: {config}"));
    serde_json::from_str(inner).unwrap()
}

fn demo(mode: &'static str) -> Demo {
    let fx = fx();
    let home = tmp("gw-demo-");
    std::fs::write(home.join("settings.json"), fx["saved"].to_string()).unwrap();
    let port = free_port();
    let kid = spawn(&["demo", "--port", &port.to_string(), "--pace", "0.02", "--mode", mode, "--rain", "stars"],
                    &[("GLITCHWALL_HOME", &s(&home))]);
    let mut config = String::new();
    for _ in 0..100 {
        if let Ok(r) = get(port, "/config.js") {
            if r.status == 200 { config = r.text(); break; }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let key = feed_json(&config)["key"].as_str().unwrap().to_string();
    Demo { mode, port, home, config, key, fx, _kid: kid }
}

impl Demo {
    fn label(&self) -> String { self.fx[self.mode]["label"].as_str().unwrap().to_string() }
    fn feed(&self) -> (Value, String) {
        let r = get(self.port, &format!("/feed?key={}", self.key)).unwrap();
        assert_eq!(r.status, 200);
        (r.json(), r.text())
    }
}

fn config_js(mode: &'static str) {
    let d = demo(mode);
    let c = feed_json(&d.config);
    assert_eq!(c.as_object().unwrap().keys().collect::<Vec<_>>(), ["port", "key", "label"]);
    assert_eq!((&c["port"], &c["label"]), (&json!(d.port), &json!(format!("{}  [demo]", d.label()))));
    let key = c["key"].as_str().unwrap();   // random per run
    assert!(key.len() == 32 && key.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'), "{key}");
}

fn feed(mode: &'static str) {
    let d = demo(mode);
    let (mut v, mut raw) = d.feed();
    assert_eq!(v["mode"], json!(mode));
    let label = if d.label().is_empty() { String::new() } else { format!("{}  [demo]", d.label()) };
    assert_eq!(v["label"], json!(label));
    assert_eq!(v["look"], d.fx[mode]["look"]);
    assert_eq!((&v["tune"], &v["opts"], &v["paused"]), (&d.fx["tune"], &d.fx["opts"], &json!(false)));
    let mut evs = Vec::new();
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(50));
        (v, raw) = d.feed();
        evs = v["events"].as_array().unwrap().clone();
        if evs.len() >= 12 || mode == "art" { break; }
    }
    if mode == "art" {
        assert!(evs.is_empty());
        return;
    }
    assert!(evs.len() >= 4, "{evs:?}");
    let projects = &d.fx[if mode == "ambient" { "ambient_projects" } else { "demo_projects" }];
    for e in &evs {
        let kind = e["kind"].as_str().unwrap();
        assert!(KINDS.contains(&kind) || kind == "out" || kind == "err", "{e}");
        assert!(projects.as_array().unwrap().contains(&e["proj"]), "{e}");
    }
    if mode == "live" {
        let script: Vec<&Value> = d.fx["script"].as_array().unwrap().iter().flat_map(|s| [&s[1], &s[2]]).collect();
        for e in &evs {
            if !e["text"].as_str().unwrap().contains("••••") { assert!(script.contains(&&e["text"]), "{e}"); }
        }
        assert_eq!([&evs[0]["text"], &evs[1]["text"]], [&d.fx["script"][0][1], &d.fx["script"][0][2]]);
    }
    for sec in FAKE_SECRETS { assert!(!raw.contains(sec), "{sec} shown unmasked"); }
}

fn page_and_no_settings_window(mode: &'static str) {
    let d = demo(mode);
    let r = get(d.port, "/").unwrap();
    assert_eq!(r.status, 200);
    assert!(r.body == std::fs::read(wallpaper().join("index.html")).unwrap());
    assert_eq!(get(d.port, &format!("/settings?key={}", d.key)).unwrap().status, 404);
    let (host, me) = (format!("127.0.0.1:{}", d.port), format!("http://127.0.0.1:{}", d.port));
    let r = http(d.port, "POST", &format!("/settings?key={}", d.key), &[("Host", &host), ("Origin", &me), ("Content-Type", "application/json")],
                 Some(br#"{"paused": true}"#)).unwrap();
    assert_eq!(r.status, 404);
    assert_eq!(saved(&d.home), d.fx["saved"]);   // left alone
}

fn refusals(mode: &'static str) {
    let d = demo(mode);
    let (host, evil) = (format!("127.0.0.1:{}", d.port), format!("evil.example:{}", d.port));
    let (bad, good) = (format!("/feed?key={}", "x".repeat(32)), format!("/feed?key={}", d.key));
    let cases: [(&str, Vec<(&str, &str)>); 4] = [
        (&bad, vec![("Host", &host)]),
        (&good, vec![("Host", &host), ("Origin", "https://evil.example")]),
        (&good, vec![("Host", &evil)]),
        ("/index.html", vec![("Host", &evil)]),
    ];
    for (path, headers) in cases {
        let r = http(d.port, "GET", path, &headers, None).unwrap();
        assert_eq!((r.status, r.body.is_empty()), (403, true), "{path} {headers:?}");
    }
}

#[test] fn live_config_js() { config_js("live"); }
#[test] fn live_feed() { feed("live"); }
#[test] fn live_page_and_no_settings_window() { page_and_no_settings_window("live"); }
#[test] fn live_refusals() { refusals("live"); }
#[test] fn ambient_config_js() { config_js("ambient"); }
#[test] fn ambient_feed() { feed("ambient"); }
#[test] fn ambient_page_and_no_settings_window() { page_and_no_settings_window("ambient"); }
#[test] fn ambient_refusals() { refusals("ambient"); }
#[test] fn art_config_js() { config_js("art"); }
#[test] fn art_feed() { feed("art"); }
#[test] fn art_page_and_no_settings_window() { page_and_no_settings_window("art"); }
#[test] fn art_refusals() { refusals("art"); }
