//! `glitchwall install|uninstall`, run as the exe with --no-start. Nothing real is touched: it gets its own
//! GLITCHWALL_HOME, its own APPDATA (the Start menu shortcut) and its own throwaway HKCU key (GLITCHWALL_REG_ROOT),
//! deleted afterwards.

use crate::common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const MENU_KEY: &str = r"Software\Classes\DesktopBackground\Shell\glitchwall";
const ARGS: [&str; 8] = ["install", "--port", "47901", "--commands-only", "--mode", "ambient", "--screens", "primary"];

struct Setup { home: PathBuf, appdata: PathBuf, uvtools: PathBuf, reg: RegRoot }

fn setup() -> Setup {
    let t = tmp("gw-install-");
    // UV_TOOL_DIR: where an old uv-tool glitchwall would be: nothing, unless a test puts one
    Setup { home: t.join("home"), appdata: t.join("appdata"), uvtools: t.join("uvtools"), reg: RegRoot::new() }
}

impl Setup {
    fn reg_value(&self, sub: &str, name: &str) -> Option<String> { reg_get(&format!(r"{}\{sub}", self.reg.0), name) }

    fn rust(&self, args: &[&str], exe_path: Option<&Path>) -> (i64, String) {
        let mut c = std::process::Command::new(exe_path.map_or(PathBuf::from(exe()), Path::to_path_buf));
        c.args(args);
        if args[0] == "install" { c.arg("--no-start"); }
        c.args(["--wallpaper", &wp()]).stdin(std::process::Stdio::null())
            .env("GLITCHWALL_HOME", &self.home).env("APPDATA", &self.appdata)
            .env("GLITCHWALL_REG_ROOT", &self.reg.0).env("UV_TOOL_DIR", &self.uvtools);
        let o = c.output().unwrap();
        let mut out = String::from_utf8(o.stdout).unwrap().replace(&s(&self.home), "<HOME>");
        if args[0] == "install" {   // the prerequisite check (doctor.rs) prints indented lines in between
            assert!(out.contains("checking what glitchwall needs:\n"), "{out}");
            out = out.split_inclusive('\n').filter(|l| !(l.starts_with("  ") || l.starts_with("checking what"))).collect();
        }
        (o.status.code().unwrap_or(-1) as i64, out)
    }
}

fn lines(s: &str) -> Vec<&str> { s.lines().collect() }

fn lnk(path: &Path) -> Value {
    let ps = format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');\
                      @{{t=$s.TargetPath;a=$s.Arguments;d=$s.Description;w=$s.WorkingDirectory;i=$s.IconLocation}} | ConvertTo-Json",
                     path.display());
    serde_json::from_str(&powershell(&ps)).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let dest = to.join(p.file_name().unwrap());
        if p.is_dir() { copy_dir(&p, &dest) } else { std::fs::copy(&p, &dest).unwrap(); }
    }
}

#[test]
fn install_then_uninstall() {
    let st = setup();
    let (rc, ro) = st.rust(&ARGS, None);
    assert_eq!(rc, 0, "{ro}");
    assert!(!ro.contains("installed with uv"));
    let (bin_exe, bin_wp) = (st.home.join("bin").join("glitchwall.exe"), st.home.join("bin").join("wallpaper"));
    let l = lines(&ro);
    assert_eq!(l[..5], [
        "mode: ambient (made-up but realistic coding sessions; reads nothing, no agent needed)",
        "state dir: <HOME>",
        &format!("autostart: HKCU\\{RUN}\\glitchwall"),
        "Start menu: glitchwall settings",
        "desktop right-click menu: glitchwall settings"]);
    assert_eq!(l[5..], ["copied glitchwall.exe to <HOME>\\bin", "copied wallpaper to <HOME>\\bin"]);
    let sv = saved(&st.home);
    assert_eq!((&sv["port"], &sv["commands_only"], &sv["mode"], &sv["screens"]), (&json!(47901), &json!(true), &json!("ambient"), &json!("primary")));
    assert!(sv.get("renderer").is_none());
    assert!(std::fs::read_to_string(st.home.join("key")).unwrap().trim().len() >= 32);
    assert!(bin_exe.is_file() && bin_wp.join("looks.js").is_file());

    // autostart runs the installed exe's own `run`
    assert_eq!(st.reg_value(RUN, "glitchwall"), Some(list2cmdline(&[&s(&bin_exe), "run", "--which", "primary", "--wallpaper", &s(&bin_wp)])));
    // the desktop right-click entry and the Start menu shortcut open the installed exe's `settings`
    assert_eq!(st.reg_value(MENU_KEY, "").as_deref(), Some("glitchwall settings"));
    assert_eq!(st.reg_value(&format!(r"{MENU_KEY}\command"), ""), Some(list2cmdline(&[&s(&bin_exe), "settings"])));
    let link = st.appdata.join(r"Microsoft\Windows\Start Menu\Programs\glitchwall settings.lnk");
    let got = lnk(&link);
    assert_eq!((&got["t"], &got["a"], &got["d"]), (&json!(s(&bin_exe)), &json!("settings"), &json!("glitchwall settings")));

    let (rc, ro) = st.rust(&["uninstall"], None);
    assert_eq!(rc, 0);
    let l = lines(&ro);
    assert_eq!(l[0..3], ["removed autostart entry", "removed the Start menu shortcut",
                         "removed glitchwall settings from the desktop right-click menu"]);
    assert_eq!(l[3..], ["deleted <HOME> (key, settings, logs, programs)", "Your agents' logs were never modified."]);
    assert_eq!(st.reg_value(RUN, "glitchwall"), None);
    assert_eq!(st.reg_value(MENU_KEY, "MUIVerb"), None);
    assert!(!(link.exists() || st.home.exists()));
}

#[test]
fn install_from_an_unzipped_folder_replaces_an_older_copy() {
    // The zip's two things (exe, wallpaper folder) are copied into <HOME>\bin over an older install, and the 0.5.x
    // name of the exe is removed.
    let st = setup();
    let unz = tmp("gw-unzipped-");
    std::fs::copy(exe(), unz.join("glitchwall.exe")).unwrap();
    copy_dir(&wallpaper(), &unz.join("wallpaper"));
    let b = st.home.join("bin");
    std::fs::create_dir_all(b.join("wallpaper")).unwrap();
    std::fs::write(b.join("WebView2Loader.dll"), "old loader").unwrap();
    std::fs::write(b.join("glitchwall.exe"), "old").unwrap();
    std::fs::write(b.join("glitchwall-render.exe"), "older").unwrap();
    std::fs::write(b.join("wallpaper").join("stale.js"), "x").unwrap();
    let (rc, out) = st.rust(&ARGS, Some(&unz.join("glitchwall.exe")));
    assert_eq!(rc, 0, "{out}");
    assert!(std::fs::read(b.join("glitchwall.exe")).unwrap() == std::fs::read(unz.join("glitchwall.exe")).unwrap());
    assert!(!b.join("WebView2Loader.dll").exists());   // the old loader is removed
    assert!(b.join("wallpaper").join("looks.js").is_file());
    assert!(!(b.join("glitchwall-render.exe").exists() || b.join("wallpaper").join("stale.js").exists()));
    assert!(!out.contains("WebView2Loader"));
    assert!(st.reg_value(RUN, "glitchwall").unwrap().contains("glitchwall.exe"));
    let _ = std::fs::remove_dir_all(&unz);
}

#[test]
fn install_points_at_an_old_uv_install_and_leaves_it_alone() {
    let st = setup();
    let old = st.uvtools.join("glitchwall");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("keep.txt"), "x").unwrap();
    let (rc, out) = st.rust(&ARGS, None);
    assert_eq!(rc, 0, "{out}");
    let notice: Vec<&str> = out.lines().filter(|l| l.contains("installed with uv")).collect();
    assert_eq!(notice.len(), 1, "{out}");
    assert!(notice[0].contains("uv tool uninstall glitchwall"));
    assert!(old.join("keep.txt").is_file());
    st.rust(&["uninstall"], None);
    assert!(old.join("keep.txt").is_file());   // uninstall leaves it too
}

#[test]
fn uninstall_with_nothing_there() {
    let st = setup();
    assert_eq!(st.rust(&["uninstall"], None), (0, "nothing to remove\nYour agents' logs were never modified.\n".into()));
}

#[test]
fn no_autostart() {
    let st = setup();
    let mut args = ARGS.to_vec();
    args.push("--no-autostart");
    let (rc, ro) = st.rust(&args, None);
    assert_eq!(rc, 0, "{ro}");
    assert_eq!(lines(&ro)[2], "autostart: skipped (--no-autostart)");
    assert_eq!(st.reg_value(RUN, "glitchwall"), None);
}
