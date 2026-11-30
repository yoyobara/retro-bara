//! `ICON.RAW`: 64×64 RGB565 big-endian, see `GAME_FORMAT.md`.

use std::path::Path;

use anyhow::{Context, Result};
use image::{Rgb, RgbImage, imageops::FilterType};

use crate::format::{ICON_LEN, ICON_SIZE};

/// Loads an image file and converts it to `ICON.RAW` bytes.
/// Transparent pixels are drawn over black, the menu background.
pub fn from_file(path: &Path) -> Result<Vec<u8>> {
    let img = image::open(path).with_context(|| format!("reading icon {}", path.display()))?;
    if img.width() != ICON_SIZE || img.height() != ICON_SIZE {
        eprintln!(
            "warning: {} is {}x{}, scaling it to {ICON_SIZE}x{ICON_SIZE}",
            path.display(),
            img.width(),
            img.height()
        );
    }
    let img = img
        .resize_exact(ICON_SIZE, ICON_SIZE, FilterType::Nearest)
        .into_rgba8();
    let rgb = RgbImage::from_fn(ICON_SIZE, ICON_SIZE, |x, y| {
        let [r, g, b, a] = img.get_pixel(x, y).0;
        let over_black = |c: u8| (c as u16 * a as u16 / 255) as u8;
        Rgb([over_black(r), over_black(g), over_black(b)])
    });
    Ok(to_raw(&rgb))
}

pub fn to_raw(img: &RgbImage) -> Vec<u8> {
    let mut out = Vec::with_capacity(ICON_LEN);
    for &Rgb([r, g, b]) in img.pixels() {
        let px = ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3);
        out.extend_from_slice(&px.to_be_bytes());
    }
    out
}

/// A simple framed tile, coloured from the game id so different games look different.
pub fn placeholder(id: &str) -> RgbImage {
    let hash = id.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    });
    let hue = (hash % 360) as f32;
    let accent = hsv(hue, 0.7, 1.0);
    let fill = hsv(hue, 0.6, 0.35);
    RgbImage::from_fn(ICON_SIZE, ICON_SIZE, |x, y| {
        let edge = x.min(y).min(ICON_SIZE - 1 - x).min(ICON_SIZE - 1 - y);
        match edge {
            0..=3 => Rgb([0, 0, 0]),
            4..=7 => accent,
            _ => fill,
        }
    })
}

fn hsv(h: f32, s: f32, v: f32) -> Rgb<u8> {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to_u8 = |f: f32| ((f + m) * 255.0).round() as u8;
    Rgb([to_u8(r), to_u8(g), to_u8(b)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_is_rgb565_be() {
        let mut img = RgbImage::new(ICON_SIZE, ICON_SIZE);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 0, 255]));
        let raw = to_raw(&img);
        assert_eq!(raw.len(), ICON_LEN);
        assert_eq!(&raw[..4], &[0xF8, 0x00, 0x00, 0x1F]);
        assert_eq!(to_raw(&placeholder("DEMO")).len(), ICON_LEN);
    }
}
