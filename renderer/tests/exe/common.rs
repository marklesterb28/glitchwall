//! What the exe tests share: running glitchwall.exe (cargo builds it for these tests), throwaway state folders,
//! a plain HTTP client for the feed, the fixtures, and a small PNG and WAV reader. Standard library plus serde_json.
#![allow(dead_code)]

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

pub const KEY: &str = "kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk"; // 43 k's, the tests' feed key

pub fn exe() -> &'static str { env!("CARGO_BIN_EXE_glitchwall") }

pub fn root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf() }

pub fn wallpaper() -> PathBuf { root().join("wallpaper") }

pub fn wp() -> String { wallpaper().to_string_lossy().into_owned() }

pub fn fixture(name: &str) -> Value {
    let text = std::fs::read_to_string(root().join("tests").join("fixtures").join(format!("{name}.json"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// a path as Python's Path.resolve() gives it: long names, no \\?\ in front
pub fn resolve(p: &Path) -> PathBuf {
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = c.to_string_lossy();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string())
}

/// a new, empty folder under %TEMP%, by its long name
pub fn tmp(prefix: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().subsec_nanos();
    let d = std::env::temp_dir().join(format!("{prefix}{}-{}-{nanos}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    resolve(&d)
}

/// a state folder with the tests' key and, if given, a settings.json
pub fn home(prefix: &str, settings: Option<&Value>) -> PathBuf {
    let h = tmp(prefix);
    std::fs::write(h.join("key"), KEY).unwrap();
    if let Some(s) = settings { std::fs::write(h.join("settings.json"), s.to_string()).unwrap(); }
    h
}

pub fn saved(h: &Path) -> Value {
    match std::fs::read_to_string(h.join("settings.json")) {
        Ok(t) => serde_json::from_str(&t).unwrap(),
        Err(_) => Value::Null,
    }
}

pub fn s(p: &Path) -> String { p.to_string_lossy().into_owned() }

/// runs the exe to the end with `--wallpaper` added: (exit code, stdout)
pub fn run(args: &[&str], envs: &[(&str, &str)]) -> (i64, String) {
    let mut c = Command::new(exe());
    c.args(args).args(["--wallpaper", &wp()]).stdin(Stdio::null());
    for (k, v) in envs { c.env(k, v); }
    let o = c.output().unwrap();
    (o.status.code().unwrap_or(-1) as i64, String::from_utf8(o.stdout).unwrap())
}

/// a process that is killed when the test is done with it
pub struct Kid(pub Child);
impl Kid {
    pub fn pid(&self) -> u32 { self.0.id() }
    pub fn alive(&mut self) -> bool { matches!(self.0.try_wait(), Ok(None)) }
    pub fn kill(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
    /// waits up to `secs` for it to end by itself: its exit code, or None if it is still running
    pub fn wait(&mut self, secs: f64) -> Option<i32> {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            if let Ok(Some(st)) = self.0.try_wait() { return Some(st.code().unwrap_or(-1)); }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
}
impl Drop for Kid { fn drop(&mut self) { self.kill(); } }

/// starts the exe in the background (no window, output thrown away), `--wallpaper` added
pub fn spawn(args: &[&str], envs: &[(&str, &str)]) -> Kid {
    let mut c = Command::new(exe());
    c.args(args).args(["--wallpaper", &wp()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    for (k, v) in envs { c.env(k, v); }
    no_window(&mut c);
    Kid(c.spawn().unwrap())
}

pub fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}

/// a process that just waits (a parent for --parent): ping, for about `secs` seconds
pub fn sleeper(secs: u32) -> Kid {
    let mut c = Command::new("ping");
    c.args(["-n", &(secs + 1).to_string(), "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    no_window(&mut c);
    Kid(c.spawn().unwrap())
}

/// a process that `stop`, `start` and `status` take for glitchwall's: a real glitchwall feed on a spare port,
/// with a state folder of its own
pub fn glitchwall_sleeper() -> Kid {
    let h = home("gw-sleeper-", None);
    let port = free_port().to_string();
    spawn(&["feed", "--port", &port, "--parent", &std::process::id().to_string()], &[("GLITCHWALL_HOME", &s(&h))])
}

pub fn free_port() -> u16 { TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port() }

/// a port bound and listening by this test until the listener is dropped
pub fn taken_port() -> (TcpListener, u16) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let p = l.local_addr().unwrap().port();
    (l, p)
}

// ---------------------------------------------------------------- HTTP

pub struct Resp { pub status: u16, pub headers: Vec<(String, String)>, pub body: Vec<u8> }

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn json(&self) -> Value { serde_json::from_slice(&self.body).unwrap() }
    pub fn text(&self) -> String { String::from_utf8_lossy(&self.body).into_owned() }
}

/// one request, sent exactly as given (no Host added; Content-Length added when there is a body)
pub fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> std::io::Result<Resp> {
    let mut c = TcpStream::connect(("127.0.0.1", port))?;
    c.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut req = format!("{method} {path} HTTP/1.1\r\n");
    for (k, v) in headers { req.push_str(&format!("{k}: {v}\r\n")); }
    if let Some(b) = body { req.push_str(&format!("Content-Length: {}\r\n", b.len())); }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    if let Some(b) = body { bytes.extend_from_slice(b); }
    c.write_all(&bytes)?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break i; }
        let n = c.read(&mut chunk)?;
        if n == 0 { return Err(std::io::Error::other("connection closed before the headers")); }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let status: u16 = lines.next().unwrap_or("").split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let mut body = buf[head_end + 4..].to_vec();
    let len = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse::<usize>().ok());
    match len {
        Some(n) => while body.len() < n {
            let r = c.read(&mut chunk)?;
            if r == 0 { break; }
            body.extend_from_slice(&chunk[..r]);
        },
        None => loop {
            match c.read(&mut chunk) { Ok(0) | Err(_) => break, Ok(r) => body.extend_from_slice(&chunk[..r]) }
        },
    }
    body.truncate(len.unwrap_or(body.len()));
    Ok(Resp { status, headers, body })
}

/// GET with only a Host header for this port
pub fn get(port: u16, path: &str) -> std::io::Result<Resp> {
    let host = format!("127.0.0.1:{port}");
    http(port, "GET", path, &[("Host", &host)], None)
}

pub fn fetch(port: u16) -> std::io::Result<Value> { Ok(get(port, &format!("/feed?key={KEY}"))?.json()) }

/// the feed's first answer, waiting up to `secs` for it
pub fn up(port: u16, secs: f64) -> Value {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    loop {
        if let Ok(r) = get(port, &format!("/feed?key={KEY}")) {
            if r.status == 200 { return r.json(); }
        }
        assert!(Instant::now() < end, "the feed on port {port} never answered");
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------- PNG and WAV

pub struct Png { pub w: usize, pub h: usize, pub bpp: usize, pub rows: Vec<Vec<u8>> }

/// an 8-bit, non-interlaced RGB or RGBA PNG
pub fn read_png(path: &Path) -> Png {
    let data = std::fs::read(path).unwrap();
    assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
    let (mut pos, mut idat, mut w, mut h, mut ctype) = (8, Vec::new(), 0usize, 0usize, 0u8);
    while pos + 8 <= data.len() {
        let n = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body = &data[pos + 8..pos + 8 + n];
        if kind == b"IHDR" {
            w = u32::from_be_bytes(body[0..4].try_into().unwrap()) as usize;
            h = u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;
            ctype = body[9];
            assert!(body[8] == 8 && (ctype == 2 || ctype == 6) && body[12] == 0, "unsupported PNG");
        } else if kind == b"IDAT" {
            idat.extend_from_slice(body);
        }
        pos += 12 + n;
    }
    let bpp = if ctype == 2 { 3 } else { 4 };
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat).unwrap();
    let stride = w * bpp;
    let mut rows = Vec::with_capacity(h);
    let mut prev = vec![0u8; stride];
    for y in 0..h {
        let f = raw[y * (stride + 1)];
        let mut line = raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)].to_vec();
        for i in 0..stride {
            let a = if i >= bpp { line[i - bpp] as i32 } else { 0 };
            let b = prev[i] as i32;
            let c = if i >= bpp { prev[i - bpp] as i32 } else { 0 };
            let add = match f {
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
                }
                _ => 0,
            };
            line[i] = (line[i] as i32 + add) as u8;
        }
        prev = line.clone();
        rows.push(line);
    }
    Png { w, h, bpp, rows }
}

/// the average R, G, B of the box [x0, x1) x [y0, y1)
pub fn mean(img: &Png, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> [f64; 3] {
    let (mut n, mut s) = (0f64, [0f64; 3]);
    for y in y0..y1 {
        for x in x0..x1 {
            for k in 0..3 { s[k] += img.rows[y][x * img.bpp + k] as f64; }
            n += 1.0;
        }
    }
    s.map(|v| v / n)
}

pub struct Wav { pub channels: u16, pub rate: u32, pub bits: u16, pub samples: Vec<i16> }

pub fn read_wav(path: &Path) -> Wav {
    let d = std::fs::read(path).unwrap();
    assert!(&d[0..4] == b"RIFF" && &d[8..12] == b"WAVE", "not a WAV file");
    let (mut pos, mut fmt, mut samples) = (12, None, Vec::new());
    while pos + 8 <= d.len() {
        let id = &d[pos..pos + 4];
        let n = u32::from_le_bytes(d[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &d[pos + 8..(pos + 8 + n).min(d.len())];
        if id == b"fmt " {
            fmt = Some((u16::from_le_bytes([body[2], body[3]]), u32::from_le_bytes(body[4..8].try_into().unwrap()), u16::from_le_bytes([body[14], body[15]])));
        } else if id == b"data" {
            samples = body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        }
        pos += 8 + n + (n & 1);
    }
    let (channels, rate, bits) = fmt.expect("no fmt chunk");
    Wav { channels, rate, bits, samples }
}

// ---------------------------------------------------------------- Windows bits

/// Python's subprocess.list2cmdline: how Windows quotes a command line
pub fn list2cmdline(args: &[&str]) -> String {
    let mut out = String::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 { out.push(' '); }
        let quote = a.is_empty() || a.contains(' ') || a.contains('\t');
        if quote { out.push('"'); }
        let mut slashes = 0;
        for ch in a.chars() {
            match ch {
                '\\' => slashes += 1,
                '"' => { out.push_str(&"\\".repeat(slashes * 2 + 1)); out.push('"'); slashes = 0; }
                _ => { out.push_str(&"\\".repeat(slashes)); out.push(ch); slashes = 0; }
            }
        }
        out.push_str(&"\\".repeat(if quote { slashes * 2 } else { slashes }));
        if quote { out.push('"'); }
    }
    out
}

pub fn powershell(script: &str) -> String {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", script]).stdin(Stdio::null());
    no_window(&mut c);
    String::from_utf8_lossy(&c.output().unwrap().stdout).into_owned()
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

/// a string value under HKCU\<sub> ("" names the key's default value), or None
pub fn reg_get(sub: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    use windows::core::PCWSTR;
    let (sub_w, name_w) = (wide(sub), wide(name));
    let mut buf = vec![0u16; 4096];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), PCWSTR(name_w.as_ptr()), RRF_RT_REG_SZ, None,
                     Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    if r.is_err() { return None; }
    let n = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

pub fn reg_set(sub: &str, name: &str, value: &str) {
    use windows::Win32::System::Registry::*;
    use windows::core::PCWSTR;
    let (sub_w, name_w, val_w) = (wide(sub), wide(name), wide(value));
    let r = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), PCWSTR(name_w.as_ptr()), REG_SZ.0,
                        Some(val_w.as_ptr().cast()), (val_w.len() * 2) as u32)
    };
    assert!(r.is_ok(), "could not write HKCU\\{sub}");
}

/// deletes HKCU\<sub> and everything under it, when it is there
pub fn reg_delete_tree(sub: &str) {
    use windows::Win32::System::Registry::*;
    use windows::core::PCWSTR;
    let w = wide(sub);
    unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())); }
    let parent = wide(sub.rsplit_once('\\').map_or("", |(p, _)| p));
    let leaf = wide(sub.rsplit('\\').next().unwrap_or(sub));
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(parent.as_ptr()), 0, KEY_ALL_ACCESS, &mut k).is_ok() {
            let _ = RegDeleteKeyW(k, PCWSTR(leaf.as_ptr()));
            let _ = RegCloseKey(k);
        }
    }
}

/// a throwaway HKCU key name, deleted (with everything under it) when this is dropped
pub struct RegRoot(pub String);
impl RegRoot {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        RegRoot(format!(r"Software\glitchwall-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
    }
}
impl Drop for RegRoot { fn drop(&mut self) { reg_delete_tree(&self.0); } }
