//! `glitchwall doctor [--yes]` (piece 4d) and the check `install` runs first: the Windows build, the WebView2
//! runtime and Claude Code's logs. It never downloads anything: for what's missing it can only open Microsoft's
//! download page (with --yes). Also `old_uv_install`, which `install` uses to point at an older uv-tool glitchwall.
use std::path::PathBuf;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;

const WEBVIEW2_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";
pub struct Check { pub name: &'static str, pub ok: bool, pub detail: String, pub required: bool, fix: Option<(&'static str, &'static str)>, hint: String }

fn reg_sz(hive: HKEY, path: &str, value: &str) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut n = (buf.len() * 2) as u32;
    let ok = unsafe { RegGetValueW(hive, &HSTRING::from(path), &HSTRING::from(value), RRF_RT_REG_SZ, None,
                                   Some(buf.as_mut_ptr().cast()), Some(&mut n)) }.is_ok();
    ok.then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
}

pub fn windows_build() -> u32 {
    reg_sz(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0)
}

pub fn webview2_version() -> Option<String> {
    let guid = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    [(HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{guid}")),
     (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{guid}")),
     (HKEY_CURRENT_USER, format!(r"Software\Microsoft\EdgeUpdate\Clients\{guid}"))]
        .into_iter().find_map(|(h, p)| reg_sz(h, &p, "pv").filter(|v| !v.is_empty() && v != "0.0.0.0"))
}

pub fn claude_logs() -> Option<PathBuf> {
    let base = std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|d| !d.is_empty()).map(|d| PathBuf::from(d.replace('/', "\\")))
        .unwrap_or_else(|| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".claude"));
    let p = base.join("projects");
    p.is_dir().then_some(p)
}

/// Where an older glitchwall installed with `uv tool install glitchwall` lives, if it is still there: uv's tools
/// folder (UV_TOOL_DIR, else XDG_DATA_HOME\uv\tools, else %APPDATA%\uv\tools) holds one folder per tool.
pub fn old_uv_install() -> Option<PathBuf> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty()).map(PathBuf::from);
    let tools = var("UV_TOOL_DIR").or_else(|| var("XDG_DATA_HOME").map(|d| d.join("uv").join("tools")))
        .or_else(|| var("APPDATA").map(|d| d.join("uv").join("tools")))?;
    let p = tools.join("glitchwall");
    p.is_dir().then_some(p)
}

/// The notice `install` prints when `old_uv_install` finds one. glitchwall never removes it itself.
pub fn old_uv_notice(found: &std::path::Path) -> String {
    format!("an older glitchwall, installed with uv, is still on this computer ({}). This one replaces it; to remove the old \
             program (never done for you), run: uv tool uninstall glitchwall", found.display())
}

/// a web page in the default browser
pub fn open_url(url: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL); }
}

/// what this exe needs: Windows, the WebView2 runtime, and (live mode) Claude Code's logs
pub fn checks(mode: &str) -> Vec<Check> {
    let mut out = Vec::new();
    let b = windows_build();
    out.push(Check { name: "Windows", ok: b >= 17134, detail: format!("build {b} (needs Windows 10 1803 or newer)"), required: true,
                     fix: None, hint: "update Windows".into() });
    let wv = webview2_version();
    out.push(Check { name: "WebView2 runtime", ok: wv.is_some(), required: true,
                     detail: wv.unwrap_or_else(|| "missing: the engine that draws the wallpaper behind your icons".into()),
                     fix: Some(("Open Microsoft's WebView2 download page? (Install the Evergreen runtime, then run install again.)", WEBVIEW2_PAGE)),
                     hint: WEBVIEW2_PAGE.into() });
    if mode == "live" {
        let logs = claude_logs();
        out.push(Check { name: "Claude Code logs", ok: logs.is_some(), required: false, fix: None, hint: String::new(),
                         detail: logs.map(|p| p.display().to_string()).unwrap_or_else(|| "not found: live mode shows nothing until you use Claude Code here. Ambient mode works without it (--mode ambient)".into()) });
    }
    out
}

/// prereqs.preflight: list the checks, offer the download page for what's missing (yes only with --yes: a windowed
/// exe can't ask at the keyboard), say what's still missing. True if everything required is there.
pub fn preflight(mode: &str, yes: bool) -> bool {
    let found = checks(mode);
    println!("checking what glitchwall needs:");
    for c in &found {
        println!("  {} {}: {}", if c.ok { "ok " } else if !c.required { "-- " } else { "XX " }, c.name, c.detail);
    }
    for c in found.iter().filter(|c| !c.ok) {
        let Some((prompt, url)) = c.fix else { continue };
        if yes {
            println!("{prompt} yes (--yes)");
            open_url(url);
            println!("  {}: still missing", c.name);   // until the person installs it
        } else {
            println!("{prompt} skipped (not interactive; --yes says yes to these)");
        }
    }
    let mut ok = true;
    for c in found.iter().filter(|c| !c.ok && c.required) {
        ok = false;
        println!("missing: {}. {}", c.name, if c.hint.is_empty() { String::new() } else { format!("To fix: {}", c.hint) });
    }
    ok
}

/// `doctor [--yes]`
pub fn doctor(mode: &str, yes: bool) -> i32 {
    let ok = preflight(mode, yes);
    println!("{}", if ok { "everything glitchwall needs is here" } else { "" });
    if ok { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_machine() {
        assert!(windows_build() >= 17134);
        assert!(checks("ambient").iter().all(|c| c.name != "Claude Code logs"));
        assert_eq!(checks("live").len(), 3);
        assert!(checks("live").iter().all(|c| !c.name.contains(".NET")));
    }

    #[test]
    fn finds_an_old_uv_install_only_when_its_folder_is_there() {
        let t = std::env::temp_dir().join(format!("gw-uv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        unsafe { std::env::set_var("UV_TOOL_DIR", &t); }
        assert_eq!(old_uv_install(), None);
        std::fs::create_dir_all(t.join("other")).unwrap();
        assert_eq!(old_uv_install(), None);   // another tool is not glitchwall
        std::fs::create_dir_all(t.join("glitchwall")).unwrap();
        let found = old_uv_install().unwrap();
        assert!(old_uv_notice(&found).contains("uv tool uninstall glitchwall"));
        assert!(t.join("glitchwall").is_dir());   // looked at, never touched
        unsafe { std::env::remove_var("UV_TOOL_DIR"); }
        let _ = std::fs::remove_dir_all(&t);
    }
}
