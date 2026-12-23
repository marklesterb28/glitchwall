//! `cargo xtask icon`: glitchwall's icon, a pixel-art G in phosphor green with an RGB split and one glitched slice
//! (it replaced tools/make_icon.py). Drawn on a 16x16 grid and scaled by whole numbers, so every size stays sharp.
//! Writes wallpaper\glitchwall.ico (16-256 px, each size a PNG inside) and glitchwall.png (256 px), and a preview of
//! the sizes side by side in build\icon-preview.png.

use crate::{Res, png, root};
use std::collections::BTreeMap;

type Rgba = [u8; 4];
const BG: Rgba = [6, 16, 9, 255];
const EDGE: Rgba = [22, 74, 36, 255];
const GREEN: Rgba = [0, 255, 65, 255];
const MAGENTA: Rgba = [255, 43, 214, 255];
const CYAN: Rgba = [0, 229, 255, 255];

/// row -> filled columns
fn letter() -> Vec<(i32, Vec<i32>)> {
    vec![
        (3, (6..11).collect()),
        (4, (5..12).collect()),
        (5, vec![4, 5, 6, 10, 11]),
        (6, vec![4, 5]),
        (7, vec![4, 5, 8, 9, 10, 11]),
        (8, vec![4, 5, 8, 9, 10, 11]),
        (9, vec![4, 5, 10, 11]),
        (10, vec![4, 5, 6, 10, 11]),
        (11, (5..12).collect()),
        (12, (6..11).collect()),
    ]
}

/// rows pushed sideways: the glitch
fn slice(y: i32) -> i32 { if y == 7 || y == 8 { 1 } else { 0 } }

fn grid() -> BTreeMap<(i32, i32), Rgba> {
    let mut px = BTreeMap::new();
    for y in 0..16 {
        for x in 0..16 {
            let corner = (x == 0 || x == 15) && (y == 0 || y == 15);
            if !corner { px.insert((x, y), if x == 0 || x == 15 || y == 0 || y == 15 { EDGE } else { BG }); }
        }
    }
    for (y, xs) in letter() {
        let xs: Vec<i32> = xs.iter().map(|x| x + slice(y)).collect();
        let (lo, hi) = (*xs.iter().min().unwrap(), *xs.iter().max().unwrap());
        px.insert((lo - 1, y), MAGENTA);   // the RGB split: magenta just left of each row, cyan just right
        if hi > 8 { px.insert((hi + 1, y), CYAN); }   // not where the row ends inside the letter's opening
        for x in xs { px.insert((x, y), GREEN); }
    }
    px
}

/// the icon at `size` px (a multiple of 16), RGBA rows
pub fn render(size: u32) -> Vec<u8> {
    let (s, k) = (size as i32, size as i32 / 16);
    let mut img = vec![0u8; (size * size * 4) as usize];
    let mut put = |x: i32, y: i32, c: Rgba| {
        if (0..s).contains(&x) && (0..s).contains(&y) {
            let i = ((y * s + x) * 4) as usize;
            img[i..i + 4].copy_from_slice(&c);
        }
    };
    for (&(x, y), &c) in &grid() {
        for py in y * k..(y + 1) * k { for px in x * k..(x + 1) * k { put(px, py, c); } }
    }
    if k >= 8 {   // faint scanlines, only where there's room for them (drawn over, as Pillow did: not blended)
        let mut y = k;
        while y < s - k {
            for x in k..s - k { put(x, y, [0, 0, 0, 40]); }
            y += k / 2;
        }
    }
    img
}

/// an .ico file holding each size as a PNG
fn ico(sizes: &[u32]) -> Vec<u8> {
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|&s| png::encode(s, s, &render(s))).collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut at = 6 + 16 * sizes.len() as u32;
    for (&s, p) in sizes.iter().zip(&pngs) {
        let b = if s >= 256 { 0 } else { s as u8 };
        out.extend_from_slice(&[b, b, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());   // planes
        out.extend_from_slice(&32u16.to_le_bytes());  // bits per pixel
        out.extend_from_slice(&(p.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        at += p.len() as u32;
    }
    for p in pngs { out.extend(p); }
    out
}

pub fn make() -> Res {
    let wp = root().join("wallpaper");
    let w = |p: std::path::PathBuf, b: &[u8]| std::fs::write(&p, b).map_err(|e| format!("{}: {e}", p.display()));
    w(wp.join("glitchwall.png"), &png::encode(256, 256, &render(256)))?;
    w(wp.join("glitchwall.ico"), &ico(&[16, 32, 48, 64, 128, 256]))?;
    let (pw, ph) = (16 + 32 + 48 + 64 + 256 + 60u32, 256u32);
    let mut preview: Vec<u8> = [32u8, 32, 32, 255].repeat((pw * ph) as usize);
    let mut x = 0u32;
    for s in [16u32, 32, 48, 64, 256] {
        let img = render(s);
        for row in 0..s {
            for col in 0..s {
                let (src, dst) = (((row * s + col) * 4) as usize, (((ph - s + row) * pw + x + col) * 4) as usize);
                preview[dst..dst + 4].copy_from_slice(&img[src..src + 4]);   // pasted, as Pillow's paste does
            }
        }
        x += s + 12;
    }
    std::fs::create_dir_all(root().join("build")).map_err(|e| e.to_string())?;
    w(root().join("build").join("icon-preview.png"), &png::encode(pw, ph, &preview))?;
    println!("wrote {} {}", wp.join("glitchwall.ico").display(), wp.join("glitchwall.png").display());
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_letter_is_green_on_a_dark_square() {
        let img = super::render(16);
        let at = |x: usize, y: usize| &img[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4];
        assert_eq!(at(0, 0), [0, 0, 0, 0]);          // corners are clear
        assert_eq!(at(7, 3), super::GREEN);          // top of the G
        assert_eq!(at(5, 3), super::MAGENTA);        // the split, left of it
        assert_eq!(at(1, 1), super::BG);
        assert_eq!(super::render(256).len(), 256 * 256 * 4);
    }
}
