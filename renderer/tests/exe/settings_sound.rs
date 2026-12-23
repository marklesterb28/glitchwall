//! Piece 7f: the native settings window's sounds. `glitchwall settings --sounds DIR` writes the seven recordings as
//! WAV files; no speaker needed. Checks that each is a short, audible, unclipped 16-bit mono file and that two runs
//! write the same bytes.

use crate::common::*;
use std::path::Path;

const NAMES: [&str; 7] = ["drum", "offair", "onair", "clack", "tick", "click", "thunk"];

fn write(d: &Path) {
    let o = std::process::Command::new(exe()).args(["settings", "--sounds", d.to_str().unwrap()]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn each_sound_is_a_short_audible_wav() {
    let d = tmp("gw-sounds-");
    write(&d);
    for n in NAMES {
        let w = read_wav(&d.join(format!("{n}.wav")));
        assert_eq!((w.channels, w.bits), (1, 16), "{n}");
        let secs = w.samples.len() as f64 / w.rate as f64;
        assert!(0.01 < secs && secs < 0.5, "{n} lasts {secs}s");
        let peak = w.samples.iter().map(|&x| (x as i32).abs()).max().unwrap();
        assert!(600 < peak && peak < 32000, "{n}: peak {peak}");
    }
}

#[test]
fn same_bytes_every_time() {
    let (a, b) = (tmp("gw-sounds-a-"), tmp("gw-sounds-b-"));
    write(&a);
    write(&b);
    for n in NAMES {
        let f = format!("{n}.wav");
        assert!(std::fs::read(a.join(&f)).unwrap() == std::fs::read(b.join(&f)).unwrap(), "{n}");
    }
}
