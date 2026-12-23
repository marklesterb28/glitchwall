//! The release zip and the one-command release prep (they replaced tools/build_release.py and tools/release.py).
//! The zip holds glitchwall.exe and wallpaper\** at the top, nothing else (never a config.js), with one fixed date on
//! every file. See docs/adr/0001-one-exe-zip-no-python.md.

use crate::{Res, root};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn out_dir() -> PathBuf { root().join("dist") }

fn git(args: &[&str]) -> Res<String> {
    let o = Command::new("git").args(args).current_dir(root()).output().map_err(|e| format!("git: {e}"))?;
    if !o.status.success() { return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr).trim())); }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// the version in renderer/Cargo.toml (its first `version = "..."` line)
pub fn version() -> Res<String> {
    let text = std::fs::read_to_string(root().join("renderer").join("Cargo.toml")).map_err(|e| e.to_string())?;
    text.lines().find_map(|l| l.strip_prefix("version = \"").and_then(|r| r.split('"').next()).map(String::from))
        .ok_or_else(|| "no version in renderer/Cargo.toml".into())
}

pub fn sha256(data: &[u8]) -> String { Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect() }

// ---------------------------------------------------------------- the zip

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 { c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }; }
        *t = c;
    }
    !data.iter().fold(!0u32, |c, &b| table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

/// every file under `dir`, as (path, name inside the zip with / between folders), sorted by path
fn files_under(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> Res {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        let name = format!("{prefix}{}", p.file_name().unwrap().to_string_lossy());
        if p.is_dir() {
            files_under(&p, &format!("{name}/"), out)?;
        } else if p.file_name().is_some_and(|n| n != "config.js") {
            out.push((p, name));
        }
    }
    Ok(())
}

/// writes the zip: glitchwall.exe, then wallpaper/** (never a config.js), deflated, all dated
/// 2026-01-01 00:00 (some font files are dated before 1980, which a zip can't hold)
pub fn build_zip(exe: &Path, wallpaper: &Path, out: &Path) -> Res {
    let mut items = vec![(exe.to_path_buf(), "glitchwall.exe".to_string())];
    files_under(wallpaper, "wallpaper/", &mut items)?;
    let (date, time): (u16, u16) = (((2026 - 1980) << 9) | (1 << 5) | 1, 0);
    let (mut zip, mut central) = (Vec::new(), Vec::new());
    for (path, name) in &items {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let packed = miniz_oxide::deflate::compress_to_vec(&data, 6);
        let (crc, at) = (crc32(&data), zip.len() as u32);
        let head = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend_from_slice(&sig.to_le_bytes());
            if central { h.extend_from_slice(&20u16.to_le_bytes()); }   // made by: version 2.0
            for v in [20u16, 0, 8, time, date] { h.extend_from_slice(&v.to_le_bytes()); }   // needs 2.0, no flags, deflate
            for v in [crc, packed.len() as u32, data.len() as u32] { h.extend_from_slice(&v.to_le_bytes()); }
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());   // no extra field
            if central {
                for v in [0u16, 0, 0] { h.extend_from_slice(&v.to_le_bytes()); }   // comment, disk, internal attributes
                for v in [0u32, at] { h.extend_from_slice(&v.to_le_bytes()); }    // external attributes, where it starts
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        zip.extend(head(0x0403_4b50, false));
        zip.extend_from_slice(&packed);
        central.extend(head(0x0201_4b50, true));
    }
    let (cd_at, cd_len, n) = (zip.len() as u32, central.len() as u32, items.len() as u16);
    zip.extend_from_slice(&central);
    zip.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, n, n] { zip.extend_from_slice(&v.to_le_bytes()); }
    for v in [cd_len, cd_at] { zip.extend_from_slice(&v.to_le_bytes()); }
    zip.extend_from_slice(&0u16.to_le_bytes());
    if let Some(dir) = out.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    std::fs::write(out, zip).map_err(|e| format!("{}: {e}", out.display()))
}

/// the names in a zip written by build_zip (or any zip without a comment)
pub fn names_in(zip: &[u8]) -> Vec<String> {
    let end = zip.len() - 22;
    let n = u16::from_le_bytes([zip[end + 10], zip[end + 11]]) as usize;
    let mut at = u32::from_le_bytes(zip[end + 16..end + 20].try_into().unwrap()) as usize;
    let mut names = Vec::new();
    for _ in 0..n {
        let len = u16::from_le_bytes([zip[at + 28], zip[at + 29]]) as usize;
        let extra = u16::from_le_bytes([zip[at + 30], zip[at + 31]]) as usize;
        let comment = u16::from_le_bytes([zip[at + 32], zip[at + 33]]) as usize;
        names.push(String::from_utf8_lossy(&zip[at + 46..at + 46 + len]).into_owned());
        at += 46 + len + extra + comment;
    }
    names
}

/// `cargo xtask zip`: builds the renderer (release) and dist\glitchwall-<version>-windows-x64.zip; its path
pub fn zip() -> Res<PathBuf> {
    if !cfg!(windows) { return Err("build the release on Windows: the renderer is a Windows exe".into()); }
    println!("$ cargo build --release");
    let ok = Command::new("cargo").args(["build", "--release"]).current_dir(root().join("renderer")).status()
        .map_err(|e| format!("cargo: {e}"))?.success();
    if !ok { return Err("cargo build --release failed".into()); }
    let out = out_dir();
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(&out).map_err(|e| e.to_string())?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("glitchwall-") && n.ends_with(".zip") { let _ = std::fs::remove_file(e.path()); }
    }
    let path = out.join(format!("glitchwall-{}-windows-x64.zip", version()?));
    let exe = root().join("renderer").join("target").join("release").join("glitchwall.exe");
    build_zip(&exe, &root().join("wallpaper"), &path)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let names = names_in(&bytes);
    if !(names.iter().any(|n| n == "glitchwall.exe") && names.iter().any(|n| n == "wallpaper/looks.js")) {
        return Err("zip incomplete".into());
    }
    println!("\n{}\n{:.1} MB  sha256 {}", path.display(), bytes.len() as f64 / 1e6, sha256(&bytes));
    Ok(path)
}

// ---------------------------------------------------------------- release

/// today's local date, yyyy-mm-dd
fn today() -> String {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    }
    #[cfg(not(windows))]
    {
        let days = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() / 86_400) as i64;
        let (z, era) = (days + 719_468, (days + 719_468).div_euclid(146_097));
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
        format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
    }
}

/// the text with the version on the line after the first line that is `after` (or, with no `after`, on the first
/// `version = "..."` line) set to `new`; line endings kept
pub fn bump(text: &str, after: Option<&str>, new: &str) -> Res<String> {
    let mut out = String::with_capacity(text.len());
    let (mut done, mut armed) = (false, after.is_none());
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if !done && armed && bare.starts_with("version = \"") {
            out.push_str(&format!("version = \"{new}\"{}", &line[bare.len()..]));
            done = true;
            continue;
        }
        armed = after.is_none_or(|a| bare == a);
        out.push_str(line);
    }
    if done { Ok(out) } else { Err(format!("no version to bump{}", after.map(|a| format!(" after {a}")).unwrap_or_default())) }
}

fn is_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// `cargo xtask release X.Y.Z`
pub fn release(args: &[&str]) -> Res {
    let [new] = args else { return Err("usage: cargo xtask release X.Y.Z".into()) };
    if !is_version(new) { return Err("usage: cargo xtask release X.Y.Z".into()); }
    if !git(&["status", "--porcelain"])?.is_empty() { return Err("working tree not clean; commit or stash first".into()); }
    let last = git(&["describe", "--tags", "--abbrev=0"])?;
    if last == format!("v{new}") { return Err(format!("v{new} already exists")); }
    let log = git(&["log", &format!("{last}..HEAD"), "--no-merges", "--format=%s"])?;
    let subjects: Vec<&str> = log.lines().filter(|s| !s.is_empty()).collect();
    if subjects.is_empty() { return Err(format!("no commits since {last}")); }

    let write = |p: &Path, t: &str| std::fs::write(p, t).map_err(|e| format!("{}: {e}", p.display()));
    let read = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let cargo = root().join("renderer").join("Cargo.toml");
    write(&cargo, &bump(&read(&cargo)?, None, new)?)?;
    let lock = root().join("renderer").join("Cargo.lock");
    write(&lock, &bump(&read(&lock)?, Some("name = \"glitchwall\""), new)?)?;

    let bullets: Vec<String> = subjects.iter().rev().map(|s| format!("- {s}")).collect();
    let entry = format!("## v{new} ({})\n\n{}\n", today(), bullets.join("\n"));
    let log_file = root().join("CHANGELOG.md");
    let old = read(&log_file).unwrap_or_else(|_| "# Changelog\n".into());
    let (head, rest) = old.split_once('\n').unwrap_or((&old, ""));
    write(&log_file, &format!("{head}\n\n{entry}\n{}", rest.trim_start()))?;

    let zp = zip()?;
    let digest = sha256(&std::fs::read(&zp).map_err(|e| e.to_string())?);
    let name = zp.file_name().unwrap().to_string_lossy();
    write(&out_dir().join("release-notes.md"), &format!("{entry}\nSHA-256 of `{name}`: `{digest}`\n"))?;

    git(&["add", "CHANGELOG.md", "renderer/Cargo.toml", "renderer/Cargo.lock"])?;
    git(&["commit", "-m", &format!("release v{new}")])?;
    git(&["tag", "-a", &format!("v{new}"), "-m", &format!("v{new}")])?;
    println!("\ncommitted and tagged v{new} (not pushed). Next: push main and v{new}, then publish the GitHub release \
              with {} and dist\\release-notes.md", zp.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gw-xtask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn zip_holds_the_three_things_at_the_top() {
        let t = tmp("zip");
        std::fs::create_dir_all(t.join("wp").join("fonts")).unwrap();
        for f in ["wp/looks.js", "wp/fonts/a.woff2", "wp/config.js"] { std::fs::write(t.join(f), "x").unwrap(); }
        std::fs::write(t.join("g.exe"), "exe").unwrap();
        build_zip(&t.join("g.exe"), &t.join("wp"), &t.join("out").join("g.zip")).unwrap();
        let bytes = std::fs::read(t.join("out").join("g.zip")).unwrap();
        let mut names = names_in(&bytes);
        names.sort();
        assert_eq!(names, ["glitchwall.exe", "wallpaper/fonts/a.woff2", "wallpaper/looks.js"]);
        // the exe's bytes come back out: the first entry's deflated data inflates to "exe"
        let (len, extra) = (u16::from_le_bytes([bytes[26], bytes[27]]) as usize, u16::from_le_bytes([bytes[28], bytes[29]]) as usize);
        let size = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
        let data = &bytes[30 + len + extra..30 + len + extra + size];
        assert_eq!(miniz_oxide::inflate::decompress_to_vec(data).unwrap(), b"exe");
        assert_eq!(u32::from_le_bytes(bytes[14..18].try_into().unwrap()), crc32(b"exe"));
    }

    #[test]
    fn version_comes_from_cargo() { assert!(is_version(&version().unwrap())); }

    #[test]
    fn crc32_is_the_zip_one() { assert_eq!(crc32(b"123456789"), 0xCBF4_3926); }

    #[test]
    fn bump_changes_only_the_right_version() {
        let toml = "[package]\r\nname = \"glitchwall\"\r\nversion = \"0.6.3\"\r\n[dependencies]\r\nwindows = { version = \"0.58\" }\r\n";
        assert_eq!(bump(toml, None, "0.7.0").unwrap(), toml.replace("0.6.3", "0.7.0"));
        let lock = "[[package]]\nname = \"fancy-regex\"\nversion = \"0.14.0\"\n\n[[package]]\nname = \"glitchwall\"\nversion = \"0.6.3\"\n";
        assert_eq!(bump(lock, Some("name = \"glitchwall\""), "0.7.0").unwrap(), lock.replace("0.6.3", "0.7.0"));
        assert!(bump("nothing here\n", None, "1.0.0").is_err());
    }
}
