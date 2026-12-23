//! glitchwall's typed commands (config, themes, reset, export) and the lifecycle ones (start, stop, status, pause,
//! resume). Their expected output is saved in tests/fixtures/cli.json, recorded from the Python program (git tag
//! python-last) when it was retired (docs/native-plan.md, piece 6c): the same lines, minus the `renderer` setting
//! that went with `renderer = web`. Every state folder and registry key is throwaway.

use crate::common::*;
use serde_json::{Value, json};
use std::path::Path;

const RUN_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn fx(name: &str) -> Value { fixture("cli")[name].clone() }

fn settings_of(f: &Value) -> Option<Value> { (!f["settings"].is_null()).then(|| f["settings"].clone()) }

fn strs(v: &Value) -> Vec<String> { v.as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect() }

/// runs a typed command on the state folder h, with h's path written as H (and its file:// address as U)
fn typed(args: &[&str], h: &Path) -> (i64, String) {
    let (code, out) = run(args, &[("GLITCHWALL_HOME", &s(h))]);
    let long = s(&resolve(h));
    let uri = format!("file:///{}", long.replace('\\', "/"));
    (code, out.replace(&long, "H").replace(&uri, "U").replace(&s(h), "H"))
}

fn check(name: &str, args: &[&str]) -> std::path::PathBuf {
    let f = fx(name);
    let h = home("gw-cli-", settings_of(&f).as_ref());
    let (code, out) = typed(args, &h);
    assert_eq!(json!([code, out]), f["result"]);
    assert_eq!(saved(&h), f["saved"]);
    h
}

#[test]
fn config_lists_every_setting() { check("config_defaults", &["config"]); }

#[test]
fn config_changes() {
    let args = strs(&fx("config_changes")["args"]);
    let h = check("config_changes", &args.iter().map(String::as_str).collect::<Vec<_>>());
    let s = saved(&h);
    assert_eq!((&s["mode"], &s["linger"], &s["agent_gemini"]), (&json!("ambient"), &json!(9), &json!(true)));
}

#[test]
fn themes() {
    check("themes", &["themes"]);
    assert!(fx("themes")["result"][1].as_str().unwrap().contains("* amber"));
}

#[test]
fn reset_settings() {
    // reset ends by starting glitchwall again, so the port is one this test holds: the start is refused, and
    // nothing real is ever launched
    let f = fx("reset");
    let (_srv, port) = taken_port();
    let mut settings = f["settings"].clone();
    settings["port"] = json!(port);
    let h = home("gw-cli-", Some(&settings));
    let (code, out) = typed(&["reset"], &h);
    assert_eq!(code, 1);
    assert!(out.starts_with(f["result"][1].as_str().unwrap()), "{out}");
    assert!(out.contains(&format!("port {port} is in use by another program")), "{out}");
    let mut want = f["saved"].clone();
    want["port"] = json!(port);
    assert_eq!(saved(&h), want);
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        out.push(s(p.strip_prefix(base).unwrap()));
        if p.is_dir() { walk(&p, base, out); }
    }
}

#[test]
fn export() {
    let f = fx("export");
    let h = home("gw-cli-", settings_of(&f).as_ref());
    let out = h.join("out");
    let (code, text) = typed(&["export", &s(&out)], &h);
    assert_eq!(json!([code, text]), f["result"]);
    let mut files = Vec::new();
    walk(&out, &out, &mut files);
    files.sort();
    assert_eq!(json!(files), f["files"]);
    assert_eq!(json!(std::fs::read_to_string(out.join("config.js")).unwrap()), f["config_js"]);
}

#[test]
fn refuses_nonsense() {
    let (code, _) = typed(&["config", "--mode", "loud"], &home("gw-cli-", None));
    assert_eq!(code, 2);
}

#[test]
fn no_renderer_setting_any_more() {
    let h = home("gw-cli-", Some(&json!({"renderer": "web"})));   // an old settings file: the key is dropped on the next save
    assert_eq!(typed(&["config", "--renderer", "web", "--linger", "9"], &h).0, 0);
    assert!(saved(&h).get("renderer").is_none());
}

// ---------------------------------------------------------------- start, stop, status, pause, resume
// Every state folder and the registry key are throwaway: no real wallpaper is started, stopped or read, and
// autostart is looked up under a made-up HKCU key.

fn life(args: &[&str], h: &Path, reg: &RegRoot) -> (i64, String) {
    run(args, &[("GLITCHWALL_HOME", &s(h)), ("GLITCHWALL_REG_ROOT", &reg.0)])
}

#[test]
fn pause_and_resume() {
    let reg = RegRoot::new();
    for cmd in ["pause", "resume"] {
        let f = fx(cmd);
        let h = home("gw-cli-", settings_of(&f).as_ref());
        let (code, out) = life(&[cmd], &h, &reg);
        assert_eq!(json!([code, out]), f["result"]);
        assert_eq!(saved(&h), f["saved"]);
        assert_eq!(saved(&h)["paused"], json!(cmd == "pause"));
    }
}

#[test]
fn stop_ends_the_feed_and_forgets_its_pid() {
    let (reg, h) = (RegRoot::new(), home("gw-cli-", None));
    let mut g = glitchwall_sleeper();
    std::fs::write(h.join("feed.pid"), g.pid().to_string()).unwrap();
    assert_eq!(life(&["stop"], &h, &reg), (0, "feed stopped\n".into()));
    assert!(g.wait(10.0).is_some(), "the process is still running");
    assert!(!h.join("feed.pid").exists());
}

#[test]
fn stop_when_nothing_runs() {
    let (reg, h) = (RegRoot::new(), home("gw-cli-", None));
    std::fs::write(h.join("feed.pid"), "999999").unwrap();
    assert_eq!(life(&["stop"], &h, &reg), (0, "feed was not running\n".into()));
}

#[test]
fn stop_leaves_a_process_that_is_not_glitchwall() {
    // the pid in feed.pid belongs to something else now (an old install's python feed, or a reused pid): left alone
    let (reg, h) = (RegRoot::new(), home("gw-cli-", None));
    let mut other = sleeper(30);
    std::fs::write(h.join("feed.pid"), other.pid().to_string()).unwrap();
    assert_eq!(life(&["stop"], &h, &reg), (0, "feed was not running\n".into()));
    assert!(other.alive());
}

#[test]
fn start_says_so_when_it_is_already_running() {
    let reg = RegRoot::new();
    let h = home("gw-cli-", Some(&json!({"port": 47898})));
    let g = glitchwall_sleeper();
    std::fs::write(h.join("feed.pid"), g.pid().to_string()).unwrap();
    assert_eq!(life(&["start"], &h, &reg), (0, format!("feed already running (pid {}) on 127.0.0.1:47898\n", g.pid())));
}

#[test]
fn start_refuses_a_port_in_use() {
    let reg = RegRoot::new();
    let (_srv, port) = taken_port();
    let (code, out) = life(&["start"], &home("gw-cli-", Some(&json!({"port": port}))), &reg);
    assert_eq!(code, 1);
    assert!(out.contains(&format!("port {port} is in use by another program")), "{out}");
}

/// `status` on h, its lines after the version line. The "showing" line reads the real desktop (whether the
/// wallpaper's windows are up on this PC right now), so it is checked for its form and then written as "no".
fn status(h: &Path, reg: &RegRoot) -> (i64, Vec<String>) {
    let (code, out) = life(&["status"], h, reg);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("glitchwall "), "{out}");   // the version line is the exe's own
    let shown = |l: &str| l == "  showing     no" || (l.starts_with("  showing     yes, on ") && l.contains(" screen"));
    (code, lines[1..].iter().map(|l| if l.starts_with("  showing ") {
        assert!(shown(l), "{l}");
        "  showing     no".to_string()
    } else { l.replace(&s(h), "H") }).collect())
}

#[test]
fn status_stopped() {
    let f = fx("status_stopped");
    let lines = strs(&f["lines"]);
    assert_eq!(status(&home("gw-cli-", settings_of(&f).as_ref()), &RegRoot::new()), (f["code"].as_i64().unwrap(), lines.clone()));
    assert!(lines.contains(&"  feed        stopped (127.0.0.1:47897)".to_string()));
    assert!(lines.contains(&"  autostart   off".to_string()));
}

#[test]
fn status_running_with_autostart_and_a_refused_request() {
    let f = fx("status_running");
    let reg = RegRoot::new();
    reg_set(&format!(r"{}\{RUN_PATH}", reg.0), "glitchwall", r#""C:\x y\glitchwall.exe" run --which all"#);
    let h = home("gw-cli-", settings_of(&f).as_ref());
    let g = glitchwall_sleeper();
    std::fs::write(h.join("feed.pid"), g.pid().to_string()).unwrap();
    std::fs::write(h.join("last-refused.txt"), "GET /x: bad key\n").unwrap();
    let (code, lines) = status(&h, &reg);
    let want: Vec<String> = strs(&f["lines"]).iter().map(|l| l.replace("{pid}", &g.pid().to_string())).collect();
    assert_eq!((code, &lines), (f["code"].as_i64().unwrap(), &want));
    assert!(lines.contains(&format!("  feed        running, pid {} (127.0.0.1:47833)", g.pid())));
    assert!(lines.contains(&r#"  autostart   "C:\x y\glitchwall.exe" run --which all"#.to_string()));
    assert!(lines.contains(&"  reads       no agent (live mode shows nothing)".to_string()));
}
