//! The docs pictures, from the built exe's `demo` (fake data only) in headless Edge or Chrome, driven over the
//! DevTools protocol (they replaced tools/record_demo.py, screenshots.py and theme_gallery.py):
//! - `shots`: docs\shots\*.jpg, a hand-picked set of themes and modes for the README's "More screenshots"
//! - `gallery [OUTDIR]`: every theme, full size in OUTDIR (default: a temp folder), and docs\themes.png, 4 a row.
//!   Browser console errors are printed, so it doubles as a smoke test for every theme.
//! - `demo-gif`: docs\demo.gif, a few themes in turn, recorded in real time

use crate::{Res, root};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn exe() -> PathBuf {
    std::env::var_os("GLITCHWALL_EXE").map(PathBuf::from)
        .unwrap_or_else(|| root().join("renderer").join("target").join("release").join("glitchwall.exe"))
}

fn tmp(prefix: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("{prefix}{}-{}", std::process::id(), Instant::now().elapsed().as_nanos()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn browser() -> Res<PathBuf> {
    let mut c: Vec<PathBuf> = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
                               r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"].map(PathBuf::from).to_vec();
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for n in ["chromium", "google-chrome", "msedge", "chrome.exe"] { c.push(dir.join(n)); }
        }
    }
    c.into_iter().find(|p| p.is_file()).ok_or_else(|| "no Edge/Chrome/Chromium found".into())
}

/// `glitchwall demo` on `port` with a throwaway state folder
fn demo(port: u16, args: &[&str]) -> Res<Child> {
    let exe = exe();
    if !exe.is_file() { return Err(format!("{} not found: cargo build --release in renderer\\ first", exe.display())); }
    Command::new(exe).arg("demo").args(["--port", &port.to_string()]).args(args)
        .args(["--wallpaper", &root().join("wallpaper").to_string_lossy()])
        .env("GLITCHWALL_HOME", tmp("gw-home-")).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("demo: {e}"))
}

/// a plain GET on 127.0.0.1, the body as text
fn http_get(port: u16, path: &str) -> std::io::Result<String> {
    let mut c = TcpStream::connect(("127.0.0.1", port))?;
    c.set_read_timeout(Some(Duration::from_secs(2)))?;
    write!(c, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")?;
    let mut s = String::new();
    c.read_to_string(&mut s)?;
    Ok(s.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default())
}

/// a headless browser with its own throwaway profile, and its page's DevTools connection
struct Browser { proc: Child, profile: PathBuf, ws: tungstenite::WebSocket<TcpStream>, n: u64, pub errors: Vec<String> }

impl Browser {
    fn start(cdp_port: u16, w: u32, h: u32) -> Res<Browser> {
        let profile = tmp("glitchwall-rec-");
        let proc = Command::new(browser()?)
            .args(["--headless=new", &format!("--remote-debugging-port={cdp_port}"), &format!("--user-data-dir={}", profile.display()),
                   "--no-first-run", "--hide-scrollbars", &format!("--window-size={w},{h}"), "about:blank"])
            .stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("browser: {e}"))?;
        let mut url = None;
        for _ in 0..50 {
            if let Ok(body) = http_get(cdp_port, "/json/list") {
                // the body may be chunked; the JSON array is the part between the first [ and the last ]
                if let (Some(a), Some(b)) = (body.find('['), body.rfind(']'))
                    && let Ok(Value::Array(pages)) = serde_json::from_str::<Value>(&body[a..=b]) {
                    url = pages.iter().find(|p| p["type"] == "page").and_then(|p| p["webSocketDebuggerUrl"].as_str()).map(String::from);
                }
            }
            if url.is_some() { break; }
            std::thread::sleep(Duration::from_millis(200));
        }
        let mut b = Browser { proc, profile, ws: Self::connect(url.as_deref())?, n: 0, errors: Vec::new() };
        b.call("Runtime.enable", json!({}))?;
        b.call("Emulation.setDeviceMetricsOverride", json!({"width": w, "height": h, "deviceScaleFactor": 1, "mobile": false}))?;
        Ok(b)
    }

    fn connect(url: Option<&str>) -> Res<tungstenite::WebSocket<TcpStream>> {
        let url = url.ok_or("browser did not start")?;
        let hostport = url.trim_start_matches("ws://").split('/').next().unwrap_or("");
        let stream = TcpStream::connect(hostport).map_err(|e| e.to_string())?;
        let (ws, _) = tungstenite::client(url, stream).map_err(|e| format!("DevTools: {e}"))?;
        Ok(ws)
    }

    /// one DevTools call and its result; page errors seen on the way are kept in `errors`
    fn call(&mut self, method: &str, params: Value) -> Res<Value> {
        self.n += 1;
        let msg = json!({"id": self.n, "method": method, "params": params}).to_string();
        self.ws.send(tungstenite::Message::text(msg)).map_err(|e| e.to_string())?;
        loop {
            let m = self.ws.read().map_err(|e| e.to_string())?;
            let Ok(text) = m.to_text() else { continue };
            let Ok(v) = serde_json::from_str::<Value>(text) else { continue };
            match v["method"].as_str() {
                Some("Runtime.exceptionThrown") => self.errors.push(
                    v["params"]["exceptionDetails"]["exception"]["description"].as_str().unwrap_or("?").to_string()),
                Some("Runtime.consoleAPICalled") if v["params"]["type"] == "error" => self.errors.push(
                    v["params"]["args"].as_array().map(|a| a.iter().map(|x| x.get("value").or(x.get("description")).map(|s| s.to_string()).unwrap_or_default())
                        .collect::<Vec<_>>().join(" ")).unwrap_or_default()),
                _ => {}
            }
            if v["id"] == json!(self.n) { return Ok(v["result"].clone()); }
        }
    }

    fn open(&mut self, url: &str) -> Res { self.call("Page.navigate", json!({"url": url})).map(|_| ()) }

    /// the page as a PNG
    fn png(&mut self) -> Res<Vec<u8>> {
        let r = self.call("Page.captureScreenshot", json!({"format": "png", "fromSurface": true}))?;
        base64(r["data"].as_str().ok_or("no screenshot")?)
    }
}

impl Drop for Browser {
    /// Edge's launcher hands off to a new process and exits, so also end every process using the throwaway profile;
    /// otherwise a few runs leave hundreds of headless renderers behind (that once slowed a whole PC to a crawl)
    fn drop(&mut self) {
        let _ = self.proc.kill();
        let _ = self.proc.wait();
        let profile = self.profile.to_string_lossy().into_owned();
        if cfg!(windows) {
            let ps = "Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and $_.CommandLine.Contains($env:GW_PROFILE) } \
                      | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }";
            let _ = Command::new("powershell").args(["-NoProfile", "-Command", ps]).env("GW_PROFILE", &profile)
                .stdout(Stdio::null()).stderr(Stdio::null()).status();
        } else {
            let _ = Command::new("pkill").args(["-f", &profile]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

struct Kill(Child);
impl Drop for Kill { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

fn base64(s: &str) -> Res<Vec<u8>> {
    let val = |c: u8| match c { b'A'..=b'Z' => Some(c - b'A'), b'a'..=b'z' => Some(c - b'a' + 26), b'0'..=b'9' => Some(c - b'0' + 52),
                                b'+' => Some(62), b'/' => Some(63), _ => None };
    let (mut out, mut acc, mut bits) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes().filter(|&c| c != b'=' && !c.is_ascii_whitespace()) {
        acc = (acc << 6) | val(c).ok_or("bad base64")? as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); }
    }
    Ok(out)
}

fn rgb(png: &[u8]) -> Res<image::RgbImage> {
    Ok(image::load_from_memory_with_format(png, image::ImageFormat::Png).map_err(|e| e.to_string())?.to_rgb8())
}

fn sleep(secs: f64) { std::thread::sleep(Duration::from_secs_f64(secs)); }

// ---------------------------------------------------------------- shots

/// (file name, URL query). Order is the order in the README.
const SHOTS: [(&str, &str); 20] = [
    ("phosphor", "theme=phosphor"), ("drafting", "theme=drafting"), ("notebook", "theme=notebook"), ("sleeve", "theme=sleeve"),
    ("duplicator", "theme=duplicator"), ("newsprint", "theme=newsprint"), ("oracle", "theme=oracle"),
    ("art-oracle", "theme=oracle&mode=art"), ("orb", "theme=orb"), ("art-orb", "theme=orb&mode=art"), ("scope", "theme=scope"),
    ("art-scope", "theme=scope&mode=art"), ("chalkboard", "theme=chalkboard"), ("art-chalkboard", "theme=chalkboard&mode=art"),
    ("neon", "theme=neon"), ("bsod", "theme=bsod"), ("art-synthwave", "theme=synthwave&mode=art"),
    ("art-starburst", "theme=sleeve&rain=starburst&mode=art"), ("art-halftone", "theme=duplicator&mode=art"),
    ("art-testcard", "theme=fieldops&rain=testcard&mode=art"),
];

pub fn shots() -> Res {
    const DEMO_PORT: u16 = 47842;
    let (w, h) = (1600, 900);   // roomy enough that 4 cards sit apart, small enough that the text reads in a README
    let out = root().join("docs").join("shots");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let _demo = Kill(demo(DEMO_PORT, &["--pace", "0.3", "--mode", "ambient"])?);
    let mut b = Browser::start(9335, w, h)?;
    for (name, query) in SHOTS {
        b.errors.clear();
        // ?still: cards type instantly and stay, so the screen fills up to the 4-card limit
        b.open(&format!("http://127.0.0.1:{DEMO_PORT}/?still&{query}"))?;
        sleep(if query.contains("mode=art") { 6.0 } else { 16.0 });
        let img = rgb(&b.png()?)?;
        let p = out.join(format!("{name}.jpg"));
        let mut f = std::fs::File::create(&p).map_err(|e| e.to_string())?;
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 88).encode_image(&img).map_err(|e| e.to_string())?;
        let kb = std::fs::metadata(&p).map(|m| m.len() / 1024).unwrap_or(0);
        println!("{name:14} {kb} KB{}", if b.errors.is_empty() { String::new() } else { format!("   ERRORS: {:?}", b.errors) });
    }
    Ok(())
}

// ---------------------------------------------------------------- gallery

/// every theme's name, in looks.js order
fn theme_names() -> Res<Vec<String>> {
    let text = std::fs::read_to_string(root().join("wallpaper").join("looks.js")).map_err(|e| e.to_string())?;
    let start = text.rfind("window.LOOKS =").ok_or("looks.js: no window.LOOKS")? + "window.LOOKS =".len();
    let end = text.rfind(';').ok_or("looks.js: no ;")?;
    let v: Value = serde_json::from_str(&text[start..end]).map_err(|e| format!("looks.js: {e}"))?;
    Ok(v["themes"].as_object().ok_or("looks.js: no themes")?.keys().cloned().collect())
}

pub fn gallery(outdir: Option<PathBuf>) -> Res {
    const DEMO_PORT: u16 = 47841;
    let outdir = outdir.unwrap_or_else(|| tmp("glitchwall-themes-"));
    std::fs::create_dir_all(&outdir).map_err(|e| e.to_string())?;
    let names = theme_names()?;
    let mut shots = Vec::new();
    {
        let _demo = Kill(demo(DEMO_PORT, &["--pace", "0.35"])?);
        let mut b = Browser::start(9334, 1280, 720)?;
        for name in &names {
            b.errors.clear();
            b.open(&format!("http://127.0.0.1:{DEMO_PORT}/?still&theme={name}"))?;
            sleep(9.0);
            let p = outdir.join(format!("theme-{name}.png"));
            std::fs::write(&p, b.png()?).map_err(|e| e.to_string())?;
            println!("{name:10} {}{}", p.display(), if b.errors.is_empty() { String::new() } else { format!("   ERRORS: {:?}", b.errors) });
            shots.push((name.clone(), p));
        }
    }
    println!("{}", sheet(&shots)?.display());
    Ok(())
}

/// docs\themes.png: the shots scaled down, 4 a row, each named under it in Departure Mono
fn sheet(shots: &[(String, PathBuf)]) -> Res<PathBuf> {
    use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
    let (tw, th, pad, cap, cols) = (420u32, 236u32, 10u32, 26u32, 4u32);
    let rows = (shots.len() as u32).div_ceil(cols);
    let mut img = image::RgbImage::from_pixel(cols * tw + (cols + 1) * pad, rows * (th + cap) + (rows + 1) * pad, image::Rgb([0x0b, 0x0b, 0x0b]));
    let font = FontVec::try_from_vec(std::fs::read(root().join("wallpaper").join("DepartureMono-Regular.otf")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let sf = font.as_scaled(PxScale::from(16.0));
    let ink = [0x9b, 0xe7, 0xa9];
    for (i, (name, p)) in shots.iter().enumerate() {
        let (x, y) = (pad + (i as u32 % cols) * (tw + pad), pad + (i as u32 / cols) * (th + cap + pad));
        let shot = rgb(&std::fs::read(p).map_err(|e| e.to_string())?)?;
        let small = image::imageops::resize(&shot, tw, th, image::imageops::FilterType::Lanczos3);
        image::imageops::replace(&mut img, &small, x as i64, y as i64);
        let (mut pen, base) = ((x + 2) as f32, (y + th + 5) as f32 + sf.ascent());
        for ch in name.chars() {
            let g = sf.scaled_glyph(ch);
            let adv = sf.h_advance(g.id);
            if let Some(o) = font.outline_glyph(ab_glyph::Glyph { position: ab_glyph::point(pen, base), ..g }) {
                let bb = o.px_bounds();
                o.draw(|gx, gy, c| {
                    let (px, py) = (bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32);
                    if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                        let dst = img.get_pixel_mut(px as u32, py as u32);
                        for (d, i) in dst.0.iter_mut().zip(ink) { *d = (*d as f32 * (1.0 - c) + i as f32 * c).round() as u8; }
                    }
                });
            }
            pen += adv;
        }
    }
    let out = root().join("docs").join("themes.png");
    img.save(&out).map_err(|e| e.to_string())?;
    Ok(out)
}

// ---------------------------------------------------------------- demo-gif

pub fn demo_gif() -> Res {
    const DEMO_PORT: u16 = 47840;
    let (w, h, out_w) = (1280u32, 720u32, 880u32);   // browser viewport, GIF width
    let (warmup, seconds, fps) = (6.0, 6.0, 12.0);   // per theme: let cards build up unrecorded, then record
    let themes = ["phosphor", "sleeve", "drafting", "neon"];   // a spread, not all nineteen
    let mut segments: Vec<Vec<(image::RgbImage, Instant)>> = Vec::new();
    {
        let _demo = Kill(demo(DEMO_PORT, &["--pace", "0.55"])?);
        let mut b = Browser::start(9333, w, h)?;
        let step = Duration::from_secs_f64(1.0 / fps);
        for theme in themes {
            b.open(&format!("http://127.0.0.1:{DEMO_PORT}/?theme={theme}"))?;
            sleep(warmup);
            let (mut frames, t0) = (Vec::new(), Instant::now());
            while t0.elapsed().as_secs_f64() < seconds {
                let t = Instant::now();
                frames.push((rgb(&b.png()?)?, t));
                if let Some(rest) = step.checked_sub(t.elapsed()) { std::thread::sleep(rest); }
            }
            segments.push(frames);
        }
    }
    let out_h = (h as f64 * out_w as f64 / w as f64).round() as u32;
    let path = root().join("docs").join("demo.gif");
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut enc = gif::Encoder::new(std::io::BufWriter::new(file), out_w as u16, out_h as u16, &[]).map_err(|e| e.to_string())?;
    enc.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
    let mut count = 0;
    for frames in &segments {
        let small: Vec<image::RgbImage> = frames.iter()
            .map(|(f, _)| image::imageops::resize(f, out_w, out_h, image::imageops::FilterType::Lanczos3)).collect();
        // one palette per theme, from a few of its frames: small and flicker-free, and each theme keeps its colors
        let mut sample = Vec::new();
        for f in small.iter().step_by((small.len() / 4).max(1)).take(4) {
            for p in f.pixels() { sample.extend_from_slice(&[p.0[0], p.0[1], p.0[2], 255]); }
        }
        let nq = color_quant::NeuQuant::new(10, 128, &sample);
        let palette = nq.color_map_rgb();
        for (i, f) in small.iter().enumerate() {
            let ms = match frames.get(i + 1) { Some(next) => (next.1 - frames[i].1).as_millis().max(20) as u64, None => (1000.0 / fps) as u64 };
            let idx: Vec<u8> = f.pixels().map(|p| nq.index_of(&[p.0[0], p.0[1], p.0[2], 255]) as u8).collect();
            let mut fr = gif::Frame::from_palette_pixels(out_w as u16, out_h as u16, idx, palette.clone(), None);
            fr.delay = (ms / 10) as u16;
            fr.dispose = gif::DisposalMethod::Keep;
            enc.write_frame(&fr).map_err(|e| e.to_string())?;
            count += 1;
        }
    }
    drop(enc);
    let mb = std::fs::metadata(&path).map(|m| m.len() as f64 / 1e6).unwrap_or(0.0);
    println!("{}  {count} frames  {mb:.1} MB", path.display());
    Ok(())
}


#[cfg(test)]
mod tests {
    #[test]
    fn base64_decodes() { assert_eq!(super::base64("aGVsbG8gd29ybGQ=").unwrap(), b"hello world"); }

    #[test]
    fn every_theme_is_named() { assert!(super::theme_names().unwrap().contains(&"phosphor".to_string())); }
}
