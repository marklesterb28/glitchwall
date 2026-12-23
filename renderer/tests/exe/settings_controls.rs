//! Piece 7d: the controls band of the native settings window (theme drum, knobs, faders, switches) drawn by
//! `glitchwall settings --shot`. Expected colours are the average colour of the same regions in screenshots of the
//! old WebView2 settings page (removed in 7g; the screenshots are frozen) (headless Edge, 560x1050, a feed with
//! defaults). Loose tolerance: text and scan lines differ by a pixel or two. Also checks that a focus ring or hover
//! changes only the control it is on.

use crate::common::*;
use crate::settings_face::{near, shot};

type Box4 = (usize, usize, usize, usize);
const DRUM: Box4 = (26, 264, 534, 316);
const KNOBS: Box4 = (14, 380, 546, 465);
const PIXEL: Box4 = (14, 493, 546, 578);
const FADERS: Box4 = (14, 606, 546, 700);
const FEED: Box4 = (14, 738, 546, 828);

#[test]
fn bands_match_the_page() {
    let page: [(&str, [(&str, Box4, [f64; 3]); 5]); 2] = [
        ("phosphor", [("knobs", KNOBS, [4.8, 21.8, 9.7]), ("pixel", PIXEL, [5.1, 22.7, 10.1]), ("faders", FADERS, [6.4, 25.9, 11.4]),
                      ("feed", FEED, [4.3, 19.8, 8.7]), ("drum", DRUM, [18.4, 36.8, 28.0])]),
        ("orb", [("knobs", KNOBS, [15.7, 12.0, 10.0]), ("pixel", PIXEL, [16.4, 12.0, 10.0]), ("faders", FADERS, [20.0, 13.8, 9.3]),
                 ("feed", FEED, [13.8, 11.3, 9.2]), ("drum", DRUM, [34.8, 27.4, 27.8])]),
    ];
    for (theme, want) in page {
        let img = shot(theme, &[]);
        for (name, region, rgb) in want {
            near(mean(&img, region), rgb, 8.0, &format!("{theme} {name}"));
        }
    }
}

#[test]
fn focus_changes_only_its_own_control() {
    let (plain, focus) = (shot("phosphor", &[]), shot("phosphor", &["--focus", "fader:0"]));
    assert_ne!(mean(&plain, FADERS), mean(&focus, FADERS));
    for (name, region) in [("drum", DRUM), ("knobs", KNOBS), ("feed", FEED)] {
        assert_eq!(mean(&plain, region), mean(&focus, region), "{name}");
    }
}

#[test]
fn hover_lights_a_knob() {
    let (plain, hover) = (shot("orb", &[]), shot("orb", &["--hover", "knob:palette"]));
    assert_ne!(mean(&plain, KNOBS), mean(&hover, KNOBS));
    assert_eq!(mean(&plain, FADERS), mean(&hover, FADERS));
}

#[test]
fn label_focus_changes_only_the_feed_band() {
    let (plain, focus) = (shot("phosphor", &[]), shot("phosphor", &["--focus", "label"]));
    let label_row: Box4 = (14, 880, 546, 930);   // the label box sits under the feed band
    assert_ne!(mean(&plain, label_row), mean(&focus, label_row));
    for (name, region) in [("drum", DRUM), ("knobs", KNOBS), ("pixel", PIXEL), ("faders", FADERS), ("feed", FEED)] {
        assert_eq!(mean(&plain, region), mean(&focus, region), "{name}");
    }
}

#[test]
fn glow_and_scan_lines_follow_the_theme() {
    let (dark, light) = (shot("phosphor", &[]), shot("newsprint", &[]));
    // the brand's cursor block is lit in a still frame (clock 0): the header has bright pixels on a dark theme
    let brightest = (0..100).flat_map(|y| (0..560).map(move |x| (y, x)))
        .map(|(y, x)| dark.rows[y][x * dark.bpp..x * dark.bpp + 3].iter().map(|&v| v as u32).sum::<u32>()).max().unwrap();
    assert!(brightest > 300);
    // scan lines: every third row pair is a little darker than its neighbour on a dark theme
    let row = |img: &Png, y: usize| mean(img, (14, y, 546, y + 1)).iter().sum::<f64>();
    assert_ne!(row(&dark, 2), row(&dark, 3));
    // a light theme stays paper with no glow halo
    assert!(mean(&light, (0, 0, 560, 100)).iter().all(|&v| v > 190.0));
}
