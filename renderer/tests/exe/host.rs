//! `glitchwall feed`, `host` and `run`: the feed alone, the feed and the windows in one process, and the supervisor
//! that keeps `host` going. Ending with a parent, restarts, giving up.

use crate::common::*;
use serde_json::json;
use std::time::{Duration, Instant};

fn base() -> (std::path::PathBuf, String, u16) {
    let h = home("gw-host-", None);
    let hs = s(&h);
    (h, hs, free_port())
}

/// the pids of a process's children
fn children(pid: u32) -> Vec<u32> {
    powershell(&format!("(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}').ProcessId"))
        .split_whitespace().filter_map(|x| x.parse().ok()).collect()
}

fn is_running(pid: u32) -> bool {
    let mut c = std::process::Command::new("tasklist");
    c.args(["/FI", &format!("PID eq {pid}"), "/NH"]);
    no_window(&mut c);
    String::from_utf8_lossy(&c.output().unwrap().stdout).contains("glitchwall")
}

#[test]
fn feed_ends_with_its_parent() {
    let (_h, hs, port) = base();
    let mut parent = sleeper(30);
    let mut child = spawn(&["feed", "--port", &port.to_string(), "--parent", &parent.pid().to_string()], &[("GLITCHWALL_HOME", &hs)]);
    assert_eq!(up(port, 8.0)["mode"], json!("live"));
    assert!(child.alive());
    parent.kill();
    assert!(child.wait(6.0).is_some(), "the feed outlived its parent");   // it looks every 2 s
}

#[test]
fn host_serves_and_ends_with_its_parent() {
    // `host`: the feed and the windows in one process, no children. --peek: a small window, not the desktop, and
    // no hot corner or tray icon.
    let (_h, hs, port) = base();
    let mut parent = sleeper(30);
    let mut child = spawn(&["host", "--port", &port.to_string(), "--parent", &parent.pid().to_string(), "--peek"], &[("GLITCHWALL_HOME", &hs)]);
    assert_eq!(up(port, 8.0)["mode"], json!("live"));
    assert_eq!(get(port, "/feed?key=wrong").unwrap().status, 403);
    assert!(child.alive());
    parent.kill();
    assert!(child.wait(6.0).is_some(), "the host outlived its parent");   // it looks every 2 s
}

#[test]
fn run_notes_its_pid_restarts_host_and_ends_it() {
    let (h, hs, port) = base();
    let mut sup = spawn(&["run", "--port", &port.to_string(), "--peek"], &[("GLITCHWALL_HOME", &hs)]);
    assert_eq!(up(port, 8.0)["mode"], json!("live"));
    assert_eq!(std::fs::read_to_string(h.join("feed.pid")).unwrap().trim(), sup.pid().to_string());   // where stop and status look
    let first = children(sup.pid());
    assert_eq!(first.len(), 1, "{first:?}");
    let mut kill = std::process::Command::new("taskkill");
    kill.args(["/F", "/PID", &first[0].to_string()]);
    no_window(&mut kill);
    let _ = kill.output();   // it crashes: started again
    std::thread::sleep(Duration::from_secs(1));
    up(port, 8.0);
    let again = children(sup.pid());
    assert_eq!(again.len(), 1, "{again:?}");
    assert_ne!(again, first);
    sup.kill();   // glitchwall stop: the host goes with it (it looks every 2 s)
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && is_running(again[0]) { std::thread::sleep(Duration::from_millis(500)); }
    assert!(Instant::now() < deadline, "the host outlived the supervisor");
}

#[test]
fn run_gives_up_when_host_cannot_run() {
    let (h, hs, port) = base();
    // bound, not listening: host can't have the port and exits
    let taken = bound_not_listening(port);
    let mut sup = spawn(&["run", "--port", &port.to_string(), "--peek"], &[("GLITCHWALL_HOME", &hs)]);
    assert_eq!(sup.wait(30.0), Some(1));   // three starts within a minute, then it ends
    assert!(!h.join("feed.pid").exists());   // and forgets its pid
    assert!(std::fs::read_to_string(h.join("render.log")).unwrap().contains("host kept ending"));
    drop(taken);
}

/// a socket bound to 127.0.0.1:port that never listens (what Python's socket().bind() leaves)
fn bound_not_listening(port: u16) -> Bound {
    use windows::Win32::Networking::WinSock::*;
    unsafe {
        let mut data = WSADATA::default();
        WSAStartup(0x0202, &mut data);
        let sock = socket(AF_INET.0 as i32, SOCK_STREAM, IPPROTO_TCP.0).expect("socket");
        let addr = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: port.to_be(),
            sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes([127, 0, 0, 1]) } },
            sin_zero: [0; 8],
        };
        let r = bind(sock, &addr as *const _ as *const SOCKADDR, std::mem::size_of::<SOCKADDR_IN>() as i32);
        assert_eq!(r, 0, "could not bind port {port}");
        Bound(sock)
    }
}

struct Bound(windows::Win32::Networking::WinSock::SOCKET);
impl Drop for Bound { fn drop(&mut self) { unsafe { windows::Win32::Networking::WinSock::closesocket(self.0); } } }
