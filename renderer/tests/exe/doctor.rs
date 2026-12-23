//! `glitchwall doctor` prints the checks (Windows build, Claude Code's logs) and `glitchwall demo` refuses a port
//! in use. Read-only: the checks only read the registry and look for the Claude logs folder.

use crate::common::*;
use serde_json::{Value, json};

fn run_exe(args: &[&str], settings: Option<Value>, env: &[(&str, &str)]) -> (i64, Vec<String>) {
    let h = tmp("gw-doctor-");
    if let Some(st) = settings { std::fs::write(h.join("settings.json"), st.to_string()).unwrap(); }
    let hs = s(&h);
    let mut envs = env.to_vec();
    envs.push(("GLITCHWALL_HOME", &hs));
    let (code, out) = run(args, &envs);
    (code, out.lines().map(String::from).collect())
}

#[test]
fn doctor_live() {
    let (_, lines) = run_exe(&["doctor"], None, &[]);
    assert_eq!(lines[0], "checking what glitchwall needs:");
    assert!(!lines.iter().any(|l| l.contains("WebView2")));
    assert!(lines.iter().any(|l| l.starts_with("  ok  Windows:")));
    assert!(!lines.iter().any(|l| l.contains("Python") || l.contains("pywebview")));
}

#[test]
fn doctor_no_claude_logs() {
    let empty = tmp("gw-noclaude-");
    let (_, lines) = run_exe(&["doctor"], None, &[("CLAUDE_CONFIG_DIR", &s(&empty))]);
    assert!(lines.iter().any(|l| l.starts_with("  --  Claude Code logs: not found")), "{lines:?}");
}

#[test]
fn doctor_ambient_skips_the_logs() {
    let (_, lines) = run_exe(&["doctor"], Some(json!({"mode": "ambient"})), &[]);
    assert!(!lines.iter().any(|l| l.contains("Claude Code logs")));
}

#[test]
fn demo_port_in_use() {
    let (_srv, port) = taken_port();
    let p = port.to_string();
    assert_eq!(run_exe(&["demo", "--port", &p], None, &[]), (1, vec![format!("port {port} is in use; try --port N")]));
}
