//! `cargo xtask site [OUT]`: the GitHub Pages site (it replaced tools/build_site.py). site\ holds the landing page.
//! Next to it this puts:
//! - demo\: the real wallpaper page from wallpaper\, unchanged, with a config.js that plays made-up tool calls
//!   (tools\site_steps.json) in the visitor's browser. The page asks its feed for events with fetch(); config.js
//!   answers those calls itself, so the site never contacts anything, not even 127.0.0.1. Every line in
//!   site_steps.json went through glitchwall's own redactor when the file was made (from the last Python version,
//!   git tag python-last: the demo script and ambient episodes, seeded, masked as the feed would), so the file holds
//!   no unmasked secret and building needs no glitchwall code.
//! - img\: the theme screenshots and the settings GIF from docs\.

use crate::{Res, root};
use std::path::Path;

const CSP: &str = "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data:; font-src 'self'; frame-src 'self'; connect-src 'none'; base-uri 'none'; form-action 'none'";

const SHIM: &str = r#"// glitchwall's web demo. The wallpaper page asks its feed for new events with fetch();
// this answers those calls right here with made-up ones, so nothing is ever sent anywhere.
window.FEED = { port: 0, key: 'web-demo', label: 'demo: a made-up session' };
(() => {
  const STEPS = @STEPS@;   // [kind, text, output, failed, project, side agent], masked at build time
  const Q = new URLSearchParams(location.search);
  const masked = ['dots', 'words', 'blocks', 'stars', 'noise'].includes(Q.get('masked')) ? Q.get('masked') : 'dots';
  const events = [];
  let id = 0, i = Math.floor(Math.random() * STEPS.length);
  const add = (kind, text, s, ref) => {
    events.push({ id: ++id, ts: new Date().toISOString(), proj: s[4], session: 'demo', side: s[5], kind, ref, text });
    if (events.length > 60) events.shift();
  };
  const wait = ms => new Promise(r => setTimeout(r, ms));
  (async () => {
    for (;;) {
      const s = STEPS[i++ % STEPS.length], ref = Math.random().toString(16).slice(2, 14);
      add(s[0], s[1], s, ref);
      await wait(1200 + Math.random() * 1800);
      if (s[2]) { add(s[3] ? 'err' : 'out', s[2], s, ref); await wait(1000 + Math.random() * 2500); }
    }
  })();
  const own = window.fetch.bind(window);
  window.fetch = (url, opts) => {
    const u = String(url);
    if (!u.startsWith('http://127.0.0.1:')) return own(url, opts);
    const since = Number(new URL(u).searchParams.get('since')) || 0;
    const body = { events: events.filter(e => e.id > since), last: id, mode: 'live', masked,
                   label: 'demo: a made-up session' };
    return Promise.resolve(new Response(JSON.stringify(body), { headers: { 'Content-Type': 'application/json' } }));
  };
})();
"#;

fn copy_tree(from: &Path, to: &Path) -> Res {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let (p, name) = (e.path(), e.file_name());
        if name == "config.js" { continue; }
        let dest = to.join(&name);
        if p.is_dir() { copy_tree(&p, &dest)? } else { std::fs::copy(&p, &dest).map_err(|e| format!("{}: {e}", p.display()))?; }
    }
    Ok(())
}

/// the made-up session as one line of JSON, safe inside a <script>
pub fn steps_js() -> Res<String> {
    let text = std::fs::read_to_string(root().join("tools").join("site_steps.json")).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("site_steps.json: {e}"))?;
    Ok(serde_json::to_string(&v).unwrap().replace("</", "<\\/"))
}

pub fn build(dest: std::path::PathBuf) -> Res {
    let r = root();
    if dest.exists() { std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?; }
    copy_tree(&r.join("site"), &dest)?;
    copy_tree(&r.join("wallpaper"), &dest.join("demo"))?;
    let w = |p: &Path, t: &str| std::fs::write(p, t).map_err(|e| format!("{}: {e}", p.display()));
    w(&dest.join("demo").join("config.js"), &SHIM.replace("@STEPS@", &steps_js()?))?;
    // the browser holds the page to "no requests": only this site's own files, and no connections at all
    let page = dest.join("demo").join("index.html");
    let html = std::fs::read_to_string(&page).map_err(|e| e.to_string())?;
    let head = "<meta charset=\"utf-8\">";
    if html.matches(head).count() != 1 { return Err("the wallpaper page's <head> changed: update xtask/src/site.rs".into()); }
    w(&page, &html.replacen(head, &format!("{head}<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP}\">"), 1))?;
    let img = dest.join("img");
    std::fs::create_dir_all(&img).map_err(|e| e.to_string())?;
    let cp = |from: &Path, to: &Path| std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{}: {e}", from.display()));
    let mut shots: Vec<_> = std::fs::read_dir(r.join("docs").join("shots")).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
    shots.sort();
    for f in shots.iter().filter(|p| p.extension().is_some_and(|x| x == "jpg")) { cp(f, &img.join(f.file_name().unwrap()))?; }
    cp(&r.join("docs").join("gifs").join("settings.gif"), &img.join("settings.gif"))?;
    cp(&r.join("docs").join("banner.gif"), &img.join("banner.gif"))?;
    w(&dest.join(".nojekyll"), "")?;
    println!("site built in {}", dest.display());
    Ok(())
}
