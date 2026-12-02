//! The settings window's sounds (piece 7f): the clicks, clacks and radio squelch the old page made with Web Audio,
//! made here as plain numbers and handed to Windows' own player. No audio files, no extra crates.
//!
//! Each sound is a short mono recording built on the spot from filtered noise and bent tones (the same recipes
//! as the page, so they sound alike, not identical: the noise is a fixed pseudo-random sequence here). The seven
//! recordings are made once, kept for the life of the program and played with `PlaySoundW` from memory. They play
//! only in the settings window, never on the wallpaper. The on/off choice is saved in `settings-sound` in
//! glitchwall's state folder ("off" means silent), the way the page kept it in its browser storage.
use crate::settingsmodel::Sound;
use std::f64::consts::PI;
use std::sync::OnceLock;

pub const RATE: u32 = 22050;

/// A tiny repeatable noise source (xorshift), so the tests and the recordings never change between runs.
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5;
        self.0 as f64 / u32::MAX as f64 * 2.0 - 1.0
    }
}

#[derive(Clone, Copy)]
enum Filter { Low, High, Band }

/// One biquad filter (the standard "audio EQ cookbook" shapes the browser also uses).
fn biquad(kind: Filter, freq: f64, q: f64, x: &mut [f64]) {
    let w0 = 2.0 * PI * freq / RATE as f64;
    let (s, c) = (w0.sin(), w0.cos());
    let a = s / (2.0 * q.max(0.01));
    let (b0, b1, b2) = match kind {
        Filter::Low => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0),
        Filter::High => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0),
        Filter::Band => (a, 0.0, -a),   // constant 0 dB peak
    };
    let (a0, a1, a2) = (1.0 + a, -2.0 * c, 1.0 - a);
    let (b0, b1, b2, a1, a2) = (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    for v in x.iter_mut() {
        let y = b0 * *v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        x2 = x1; x1 = *v; y2 = y1; y1 = y; *v = y;
    }
}

struct Mix { buf: Vec<f64>, rng: Rng }
impl Mix {
    fn new(seconds: f64) -> Mix { Mix { buf: vec![0.0; (seconds * RATE as f64) as usize], rng: Rng(0x9E37_79B9) } }
    /// A burst of noise that dies away quickly, run through a filter.
    fn noise(&mut self, t: f64, dur: f64, kind: Filter, freq: f64, q: f64, gain: f64) {
        let len = (RATE as f64 * dur).ceil() as usize;
        let mut v: Vec<f64> = (0..len).map(|i| self.rng.next() * (1.0 - i as f64 / len as f64).powi(3)).collect();
        // the browser's low/high-pass Q is in decibels, the band-pass Q is plain
        let q = match kind { Filter::Band => q, _ => 10f64.powf(q / 20.0) };
        biquad(kind, freq, q, &mut v);
        self.add(t, &v, gain);
    }
    /// A tone sliding from `f0` to `f1` while it fades out.
    fn tone(&mut self, t: f64, f0: f64, f1: f64, dur: f64, gain: f64, square: bool) {
        let len = (RATE as f64 * dur) as usize;
        let mut phase = 0.0;
        let v: Vec<f64> = (0..len).map(|i| {
            let p = i as f64 / len as f64;
            phase += 2.0 * PI * f0 * (f1 / f0).powf(p) / RATE as f64;
            let wave = if square { if phase.sin() >= 0.0 { 1.0 } else { -1.0 } } else { phase.sin() };
            wave * 0.001f64.powf(p)   // exponential fade to 0.001, as the page's gain ramp
        }).collect();
        self.add(t, &v, gain);
    }
    fn add(&mut self, t: f64, v: &[f64], gain: f64) {
        let at = (t * RATE as f64) as usize;
        for (i, x) in v.iter().enumerate() { if let Some(b) = self.buf.get_mut(at + i) { *b += x * gain; } }
    }
    fn done(self) -> Vec<i16> { self.buf.iter().map(|v| (v.clamp(-1.0, 1.0) * 30000.0) as i16).collect() }
}

/// The recording for one sound (the recipes come straight from the page).
pub fn render(s: Sound) -> Vec<i16> {
    use Filter::*;
    match s {
        Sound::Tick => { let mut m = Mix::new(0.03); m.noise(0.0, 0.012, High, 3500.0, 0.7, 0.12); m.done() }
        Sound::Click => { let mut m = Mix::new(0.06); m.noise(0.0, 0.03, Band, 2600.0, 3.0, 0.5); m.noise(0.018, 0.02, Band, 1700.0, 3.0, 0.25); m.done() }
        Sound::Drum => { let mut m = Mix::new(0.08); m.noise(0.0, 0.04, Band, 1500.0, 2.5, 0.55); m.tone(0.0, 260.0, 140.0, 0.05, 0.08, false); m.done() }
        Sound::Clack => { let mut m = Mix::new(0.1); m.noise(0.0, 0.05, Low, 1400.0, 1.0, 0.7); m.tone(0.0, 190.0, 90.0, 0.07, 0.25, false); m.done() }
        Sound::Thunk => { let mut m = Mix::new(0.2); m.tone(0.0, 120.0, 45.0, 0.16, 0.55, false); m.noise(0.0, 0.06, Low, 700.0, 1.0, 0.6); m.done() }
        // PAUSE as a radio: going off air, a burst of squelch and one falling beep; back on air, squelch and two rising chirps
        Sound::OffAir => { let mut m = Mix::new(0.3); m.noise(0.0, 0.16, Band, 1900.0, 1.2, 0.35); m.tone(0.12, 1250.0, 700.0, 0.14, 0.05, true); m.done() }
        Sound::OnAir => { let mut m = Mix::new(0.34); m.noise(0.0, 0.12, Band, 1900.0, 1.2, 0.3); m.tone(0.1, 820.0, 1300.0, 0.07, 0.05, true); m.tone(0.2, 1050.0, 1650.0, 0.08, 0.05, true); m.done() }
    }
}

/// The samples as a WAV file in memory (16-bit mono PCM).
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut o = Vec::with_capacity(44 + data as usize);
    o.extend_from_slice(b"RIFF"); o.extend_from_slice(&(36 + data).to_le_bytes()); o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes()); o.extend_from_slice(&1u16.to_le_bytes()); o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&RATE.to_le_bytes()); o.extend_from_slice(&(RATE * 2).to_le_bytes());
    o.extend_from_slice(&2u16.to_le_bytes()); o.extend_from_slice(&16u16.to_le_bytes());
    o.extend_from_slice(b"data"); o.extend_from_slice(&data.to_le_bytes());
    for s in samples { o.extend_from_slice(&s.to_le_bytes()); }
    o
}

const ALL: [Sound; 7] = [Sound::Drum, Sound::OffAir, Sound::OnAir, Sound::Clack, Sound::Tick, Sound::Click, Sound::Thunk];

fn recordings() -> &'static Vec<Vec<u8>> {
    static R: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    R.get_or_init(|| ALL.iter().map(|s| wav(&render(*s))).collect())
}

/// `settings --sounds DIR`: write each sound as `<name>.wav` (for checking without a speaker).
pub fn write_all(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for (s, w) in ALL.iter().zip(recordings()) { std::fs::write(dir.join(format!("{}.wav", s.name())), w).map_err(|e| e.to_string())?; }
    Ok(())
}

/// Play one sound now (it cuts any sound still playing). Rapid ticks are thinned to one per 35 ms, as on the page.
pub fn play(s: Sound) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static LAST_TICK: AtomicU64 = AtomicU64::new(0);
    if s == Sound::Tick {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        if now.saturating_sub(LAST_TICK.load(Relaxed)) < 35 { return; }
        LAST_TICK.store(now, Relaxed);
    }
    let Some(i) = ALL.iter().position(|x| *x == s) else { return };
    let wav = &recordings()[i];   // lives for the whole program, as async playback needs
    unsafe {
        use windows::Win32::Media::Audio::*;
        let _ = PlaySoundW(windows::core::PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

// ---------------------------------------------------------------- the on/off choice

pub fn mute_file() -> std::path::PathBuf { crate::server::state_dir().join("settings-sound") }
/// Only the word "off" means silent; anything else (or no file) means sound on.
pub fn parse_muted(text: &str) -> bool { text.trim().eq_ignore_ascii_case("off") }
pub fn load_muted() -> bool { std::fs::read_to_string(mute_file()).map(|t| parse_muted(&t)).unwrap_or(false) }
pub fn save_muted(muted: bool) {
    let p = mute_file();
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = std::fs::write(p, if muted { "off" } else { "on" });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn peak(v: &[i16]) -> i32 { v.iter().map(|x| (*x as i32).abs()).max().unwrap_or(0) }

    #[test]
    fn every_sound_is_short_audible_and_within_range() {
        for s in ALL {
            let v = render(s);
            assert!(v.len() > 200 && v.len() < RATE as usize / 2, "{} length {}", s.name(), v.len());
            assert!(peak(&v) > 600, "{} is silent", s.name());
            assert!(peak(&v) < 32000, "{} clips", s.name());
        }
    }
    #[test]
    fn recordings_are_repeatable_and_fade_to_quiet() {
        for s in ALL {
            let a = render(s);
            assert_eq!(a, render(s), "{} changes between runs", s.name());
            let tail = &a[a.len() - 20..];
            assert!(peak(tail) < 400, "{} ends abruptly (peak {})", s.name(), peak(tail));
        }
    }
    #[test]
    fn the_radio_sounds_are_longer_than_a_tick() {
        assert!(render(Sound::OffAir).len() > render(Sound::Tick).len() * 5);
    }
    #[test]
    fn wav_header_is_well_formed() {
        let w = wav(&[1, -1, 2]);
        assert_eq!(&w[0..4], b"RIFF"); assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 6);
        assert_eq!(w.len(), 50);
    }
    #[test]
    fn only_off_means_muted() {
        assert!(parse_muted("off")); assert!(parse_muted(" OFF\r\n"));
        for t in ["on", "", "0", "offf", "\u{0}"] { assert!(!parse_muted(t), "{t:?}"); }
    }
}
