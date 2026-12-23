//! looks.js is the one list of themes, backgrounds, fonts and transitions; check it holds together with the page and
//! the bundled fonts. (The renderer's own reading of it is tested in looks.rs and settings.rs.)

use crate::common::*;
use serde_json::Value;

const SYSTEM_FONTS: [&str; 3] = ["lucida", "segoe", "mono"];   // menu options that say they are system fonts

fn page() -> String { std::fs::read_to_string(wallpaper().join("index.html")).unwrap() }

/// looks.js is a script for the page, but what it assigns to window.LOOKS is plain JSON
fn looks() -> Value {
    let text = std::fs::read_to_string(wallpaper().join("looks.js")).unwrap();
    let start = text.rfind("window.LOOKS =").unwrap() + "window.LOOKS =".len();
    serde_json::from_str(&text[start..text.rfind(';').unwrap()]).unwrap()
}

fn obj(v: &Value) -> &serde_json::Map<String, Value> { v.as_object().unwrap() }

fn text(v: &Value) -> &str { v.as_str().unwrap_or("") }

fn is_hex_color(s: &str) -> bool { s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit()) }

#[test]
fn page_loads_looks_before_its_script() {
    let p = page();
    assert!(p.find(r#"<script src="looks.js"></script>"#).unwrap() < p.find("const LOOKS = window.LOOKS;").unwrap());
}

#[test]
fn every_background_has_a_renderer() {
    let p = page();
    for r in obj(&looks()["backgrounds"]).keys() {
        assert!(p.contains(&format!("\n  {r}: {{")), "no STYLES.{r} renderer");
    }
}

#[test]
fn theme_fields() {
    let l = looks();
    let has = |list: &str, k: &Value| l[list].get(text(k)).is_some();
    for (name, t) in obj(&l["themes"]) {
        assert!(has("fonts", &t["display"]) && has("fonts", &t["mono"]), "{name}: fonts");
        assert!(has("backgrounds", &t["rain"]), "{name}: rain");
        assert!(has("transitions", &t["transition"]), "{name}: transition");
        assert!(["light", "dark"].contains(&text(&t["mode"])), "{name}: mode");
        assert!(!text(&t["about"]).is_empty() && !text(&t["palette"]).is_empty(), "{name}: about, palette");
        for k in ["bg", "surface", "ink", "muted", "faint", "acc", "acc2", "err", "dim", "hi"] {
            assert!(is_hex_color(text(&t[k])), "{name}.{k}");   // the page's rgb() needs #rrggbb
        }
        for k in ["display", "mono"] {
            assert!(!SYSTEM_FONTS.contains(&text(&t[k])), "{name}.{k}");
        }
    }
}

#[test]
fn transitions_have_keyframes() {
    let (l, p) = (looks(), page());
    for (name, a) in obj(&l["transitions"]) {
        assert!(!text(&a["about"]).is_empty(), "{name}");
        for k in ["in", "out"] {
            let first = text(&a[k]).split_whitespace().next().unwrap_or("");
            assert!(p.contains(&format!("@keyframes {first} ")), "{name}.{k}");
        }
        let place = a.get("place").map_or("any", text);
        assert!(["any", "dock", "stack"].contains(&place), "{name}.place");
    }
}

#[test]
fn fonts() {
    for (name, f) in obj(&looks()["fonts"]) {
        assert!(!text(&f["about"]).is_empty() && !text(&f["family"]).is_empty(), "{name}");
        assert!(f["scale"].as_f64().unwrap() > 0.0, "{name}.scale");
        let w = f["weight"].as_f64().unwrap();
        assert!((100.0..1000.0).contains(&w) && w % 100.0 == 0.0, "{name}.weight");
    }
}

#[test]
fn color_keys_are_theme_fields() {
    let l = looks();
    let fields: std::collections::HashSet<&String> = obj(&l["themes"]).values().flat_map(|t| obj(t).keys()).collect();
    for k in l["color_keys"].as_array().unwrap() {
        assert!(fields.contains(&text(k).to_string()) || text(k) == "off", "{k}");
    }
}

#[test]
fn bundled_fonts_exist_with_licenses() {
    let p = page();
    for part in p.split("url('").skip(1) {
        let url = part.split('\'').next().unwrap();
        if url.ends_with(".ttf") || url.ends_with(".otf") {
            assert!(wallpaper().join(url).is_file(), "{url}");
        }
    }
    let count = |dir: &std::path::Path, pre: &str, ext: &str| std::fs::read_dir(dir).unwrap()
        .filter(|e| { let n = e.as_ref().unwrap().file_name().to_string_lossy().into_owned(); n.starts_with(pre) && n.ends_with(ext) })
        .count();
    let ttfs = count(&wallpaper().join("fonts"), "", ".ttf");
    assert_eq!(ttfs, 15);
    assert_eq!(count(&wallpaper().join("fonts").join("licenses"), "OFL-", ".txt"), ttfs);
}
