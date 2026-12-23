//! glitchwall's dev tools, in Rust like the program itself. Run from the repo root:
//!
//!     cargo xtask zip                 the release zip (glitchwall.exe, wallpaper\) in dist\, with its SHA-256
//!     cargo xtask release X.Y.Z       bump, changelog, zip, release notes, commit and tag locally (pushes nothing);
//!                                     then push main and the tag, and publish the release with the zip and notes
//!     cargo xtask site [OUT]          the GitHub Pages site (default _site\)
//!     cargo xtask icon                wallpaper\glitchwall.ico and glitchwall.png, plus build\icon-preview.png
//!     cargo xtask hide-fakes FILE..   puts the invisible marker into fake keys in fixture files (see fakes.rs)
//!     cargo xtask shots               docs\shots\*.jpg (README "More screenshots")
//!     cargo xtask gallery [OUTDIR]    docs\themes.png, every theme (full-size shots go to OUTDIR)
//!     cargo xtask demo-gif            docs\demo.gif
//!
//! The pictures run the built exe's `demo` (fake data only) in headless Edge or Chrome; build it first with
//! `cargo build --release` in renderer\, or point GLITCHWALL_EXE at one.

mod fakes;
mod icon;
mod png;
mod record;
mod release;
mod site;

use std::path::PathBuf;

pub type Res<T = ()> = Result<T, String>;

/// the repo's root folder (xtask\ sits in it)
pub fn root() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf() }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let result = match args.first().map(String::as_str) {
        Some("zip") => release::zip().map(|_| ()),
        Some("release") => release::release(&rest),
        Some("site") => site::build(rest.first().map(PathBuf::from).unwrap_or_else(|| root().join("_site"))),
        Some("icon") => icon::make(),
        Some("hide-fakes") => fakes::run(&rest),
        Some("shots") => record::shots(),
        Some("gallery") => record::gallery(rest.first().map(PathBuf::from)),
        Some("demo-gif") => record::demo_gif(),
        _ => {
            eprintln!("{}", include_str!("main.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!").strip_prefix(' ').unwrap_or("")).collect::<Vec<_>>().join("\n"));
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
