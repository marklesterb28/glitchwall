//! Piece 7c: `glitchwall settings --shot FILE` draws the native settings window's look and frame (header, readout,
//! footer) to a PNG with no window. The expected colours are the average colour of the same regions in screenshots
//! of the old WebView2 settings page (removed in 7g; the screenshots are frozen) (headless Edge, 560x1050, a feed with
//! defaults), taken side by side when the frame was written. Loose tolerance: text and scan lines differ by a pixel or
//! two.

use crate::common::*;

type Box4 = (usize, usize, usize, usize);
const HEADER: Box4 = (0, 0, 560, 100);
const READOUT: Box4 = (14, 118, 546, 228);
const FOOTER: Box4 = (0, 980, 560, 1050);

/// one frame of the settings window for `theme`, as a PNG read back
pub fn shot(theme: &str, extra: &[&str]) -> Png {
    let d = tmp("gw-shot-");
    let out = d.join(format!("{theme}.png"));
    let mut args = vec!["settings", "--shot", out.to_str().unwrap(), "--theme", theme, "--loaded", "--wallpaper"];
    let w = wp();
    args.push(&w);
    args.extend_from_slice(extra);
    let mut c = std::process::Command::new(exe());
    c.args(&args).env("GLITCHWALL_HOME", &d).stdin(std::process::Stdio::null());
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let img = read_png(&out);
    let _ = std::fs::remove_dir_all(&d);
    img
}

pub fn near(got: [f64; 3], want: [f64; 3], delta: f64, what: &str) {
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() <= delta, "{what}: {got:?} vs {want:?}");
    }
}

#[test]
fn matches_the_page_for_dark_themes() {
    // average RGB of each region in the old WebView2 page
    let page: [(&str, [[f64; 3]; 3]); 2] = [
        ("phosphor", [[7.1, 26.0, 11.4], [4.1, 19.7, 8.3], [4.1, 16.3, 6.2]]),
        ("orb", [[22.2, 8.9, 9.3], [15.1, 12.8, 8.6], [13.7, 5.7, 6.4]]),
    ];
    for (theme, want) in page {
        let img = shot(theme, &[]);
        assert_eq!((img.w, img.h), (560, 1050));
        for ((name, region), rgb) in [("header", HEADER), ("readout", READOUT), ("footer", FOOTER)].into_iter().zip(want) {
            near(mean(&img, region), rgb, 6.0, &format!("{theme} {name}"));
        }
    }
}

#[test]
fn a_light_theme_is_paper() {
    let img = shot("newsprint", &[]);
    for (name, region) in [("header", HEADER), ("readout", READOUT), ("footer", FOOTER)] {
        assert!(mean(&img, region).iter().all(|&v| v > 190.0), "{name}");
    }
}

#[test]
fn size_follows_width_height_and_scale() {
    let img = shot("phosphor", &["--width", "400", "--height", "700", "--scale", "2"]);
    assert_eq!((img.w, img.h), (800, 1400));
}
