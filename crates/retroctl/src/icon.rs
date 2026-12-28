//! `ICON.RAW` (64×64) and `BANNER.RAW` (160×120): RGB565 big-endian, see `GAME_FORMAT.md`.

use std::path::Path;

use anyhow::{Context, Result};
use image::{Rgb, RgbImage, imageops::FilterType};

use crate::font::{self, GLYPH_HEIGHT, GLYPH_WIDTH};
use crate::format::{BANNER_HEIGHT, BANNER_WIDTH, ICON_SIZE};

/// Loads an image file and converts it to raw pixels of the given size.
/// Transparent pixels are drawn over black.
pub fn from_file(path: &Path, width: u32, height: u32) -> Result<Vec<u8>> {
    let img = image::open(path).with_context(|| format!("reading image {}", path.display()))?;
    if img.width() != width || img.height() != height {
        eprintln!(
            "warning: {} is {}x{}, scaling it to {width}x{height}",
            path.display(),
            img.width(),
            img.height()
        );
    }
    let img = img
        .resize_exact(width, height, FilterType::Nearest)
        .into_rgba8();
    let rgb = RgbImage::from_fn(width, height, |x, y| {
        let [r, g, b, a] = img.get_pixel(x, y).0;
        let over_black = |c: u8| (c as u16 * a as u16 / 255) as u8;
        Rgb([over_black(r), over_black(g), over_black(b)])
    });
    Ok(to_raw(&rgb))
}

pub fn to_raw(img: &RgbImage) -> Vec<u8> {
    let mut out = Vec::with_capacity((img.width() * img.height() * 2) as usize);
    for &Rgb([r, g, b]) in img.pixels() {
        let px = ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3);
        out.extend_from_slice(&px.to_be_bytes());
    }
    out
}

/// The hue of a game's generated images, from its id so different games look different.
fn hue(id: &str) -> f32 {
    let hash = id.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    });
    (hash % 360) as f32
}

/// A framed tile in the game's colour, with the first letter of its name (or of its id, for a
/// name with nothing printable).
pub fn placeholder(id: &str, name: &str) -> RgbImage {
    let hue = hue(id);
    let accent = hsv(hue, 0.7, 1.0);
    let fill = hsv(hue, 0.6, 0.35);
    let mut img = RgbImage::from_fn(ICON_SIZE, ICON_SIZE, |x, y| {
        let edge = x.min(y).min(ICON_SIZE - 1 - x).min(ICON_SIZE - 1 - y);
        match edge {
            0..=3 => Rgb([0, 0, 0]),
            4..=7 => accent,
            _ => fill,
        }
    });

    let Some(letter) = name
        .chars()
        .chain(id.chars())
        .find(|c| c.is_ascii_graphic())
    else {
        return img;
    };
    // As big as fits inside the frame, which leaves 48 pixels.
    let scale = 6;
    let (width, height) = (GLYPH_WIDTH * scale, GLYPH_HEIGHT * scale);
    let left = ((ICON_SIZE - width) / 2) as i64;
    let top = ((ICON_SIZE - height) / 2) as i64;
    let text = letter.to_string();
    // A shadow of half the banner's, so it stays inside the frame.
    let offset = scale as i64 / 2;
    draw_text(
        &mut img,
        &text,
        left + offset,
        top + offset,
        scale,
        hsv(hue, 0.8, 0.1),
    );
    draw_text(&mut img, &text, left, top, scale, hsv(hue, 0.1, 1.0));
    img
}

/// A cover with the game's name over a sunset in its colour, matching [`placeholder`].
pub fn placeholder_banner(id: &str, name: &str) -> RgbImage {
    let (w, h) = (BANNER_WIDTH, BANNER_HEIGHT);
    let hue = hue(id);
    // The sky fades down to the horizon, under which stripes run to the bottom.
    let horizon = h * 3 / 4;
    let sky_top = hsv(hue, 0.75, 0.2);
    let sky_bottom = hsv(hue, 0.55, 0.65);
    let stripes = [
        hsv(hue, 0.7, 1.0),
        hsv((hue + 20.0) % 360.0, 0.7, 0.85),
        hsv((hue + 40.0) % 360.0, 0.7, 0.7),
    ];
    let mut img = RgbImage::from_fn(w, h, |_, y| {
        if y < horizon {
            mix(sky_top, sky_bottom, y as f32 / horizon as f32)
        } else {
            let band = ((y - horizon) * stripes.len() as u32 / (h - horizon)) as usize;
            // A dark line between bands.
            let row = (y - horizon) * stripes.len() as u32 % (h - horizon);
            if row < stripes.len() as u32 * 2 {
                sky_top
            } else {
                stripes[band]
            }
        }
    });

    // The largest scale at which the name fits above the horizon, with a margin.
    let margin = 10;
    let (lines, scale) = (1..=4)
        .rev()
        .find_map(|scale| {
            let per_line = ((w - 2 * margin) / ((GLYPH_WIDTH + 1) * scale)) as usize;
            let lines = font::wrap(name, per_line.max(1));
            let height = lines.len() as u32 * (GLYPH_HEIGHT + 2) * scale;
            (height + 2 * margin <= horizon).then_some((lines, scale))
        })
        .unwrap_or_else(|| (font::wrap(name, 24), 1));

    let line_height = (GLYPH_HEIGHT + 2) * scale;
    let text_height = (lines.len() as u32 * line_height).saturating_sub(2 * scale);
    let top = (horizon.saturating_sub(text_height) / 2) as i64;
    let text = hsv(hue, 0.1, 1.0);
    let shadow = hsv(hue, 0.8, 0.1);
    for (i, line) in lines.iter().enumerate() {
        let len = line.chars().count() as u32;
        let width = (len * (GLYPH_WIDTH + 1) - 1) * scale;
        let left = (w.saturating_sub(width) / 2) as i64;
        let y = top + (i as u32 * line_height) as i64;
        for (offset, color) in [(scale as i64, shadow), (0, text)] {
            draw_text(&mut img, line, left + offset, y + offset, scale, color);
        }
    }
    img
}

fn draw_text(img: &mut RgbImage, text: &str, left: i64, top: i64, scale: u32, color: Rgb<u8>) {
    for (i, c) in text.chars().enumerate() {
        let x0 = left + (i as u32 * (GLYPH_WIDTH + 1) * scale) as i64;
        for (row, bits) in font::glyph(c).into_iter().enumerate() {
            for col in 0..GLYPH_WIDTH {
                if bits >> (GLYPH_WIDTH - 1 - col) & 1 == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = x0 + (col * scale + dx) as i64;
                        let y = top + (row as u32 * scale + dy) as i64;
                        if (0..img.width() as i64).contains(&x)
                            && (0..img.height() as i64).contains(&y)
                        {
                            img.put_pixel(x as u32, y as u32, color);
                        }
                    }
                }
            }
        }
    }
}

fn mix(a: Rgb<u8>, b: Rgb<u8>, t: f32) -> Rgb<u8> {
    Rgb(std::array::from_fn(|i| {
        (a.0[i] as f32 + (b.0[i] as f32 - a.0[i] as f32) * t).round() as u8
    }))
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
    use crate::format::{BANNER_HEIGHT, BANNER_LEN, BANNER_WIDTH, ICON_LEN};

    #[test]
    fn raw_is_rgb565_be() {
        let mut img = RgbImage::new(ICON_SIZE, ICON_SIZE);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 0, 255]));
        let raw = to_raw(&img);
        assert_eq!(raw.len(), ICON_LEN);
        assert_eq!(&raw[..4], &[0xF8, 0x00, 0x00, 0x1F]);
        assert_eq!(to_raw(&placeholder("DEMO", "Demo")).len(), ICON_LEN);
    }

    #[test]
    fn icon_shows_the_first_letter() {
        let snake = placeholder("DEMO", "snake");
        assert_eq!(snake, placeholder("DEMO", "  Snake 2"));
        assert_ne!(snake, placeholder("DEMO", "Tetris"));
        // A name with nothing to draw falls back to the id.
        assert_eq!(placeholder("DEMO", "  "), placeholder("DEMO", "Demo"));
        // The letter stays inside the frame.
        let blank = placeholder("DEMO", "");
        for y in 0..ICON_SIZE {
            for x in 0..ICON_SIZE {
                let edge = x.min(y).min(ICON_SIZE - 1 - x).min(ICON_SIZE - 1 - y);
                if edge < 8 {
                    assert_eq!(snake.get_pixel(x, y), blank.get_pixel(x, y));
                }
            }
        }
    }

    #[test]
    fn banner_shows_the_name() {
        let blank = placeholder_banner("DEMO", "");
        assert_eq!(to_raw(&blank).len(), BANNER_LEN);
        for name in [
            "X",
            "Snake",
            "A Name Of 24 Characters!",
            "Abcdefghijklmnopqrstuvwx",
        ] {
            let banner = placeholder_banner("DEMO", name);
            assert_eq!(banner.dimensions(), (BANNER_WIDTH, BANNER_HEIGHT));
            assert_ne!(banner, blank, "{name:?} isn't drawn");
            // Nothing is drawn in the margins.
            for y in 0..BANNER_HEIGHT {
                for x in (0..4).chain(BANNER_WIDTH - 4..BANNER_WIDTH) {
                    assert_eq!(banner.get_pixel(x, y), blank.get_pixel(x, y), "{name:?}");
                }
            }
        }
    }

    #[test]
    fn scales_to_the_requested_size() {
        let path = std::env::temp_dir().join(format!("retroctl-test-{}.png", std::process::id()));
        RgbImage::from_pixel(32, 24, Rgb([255, 0, 0]))
            .save(&path)
            .unwrap();
        let raw = from_file(&path, BANNER_WIDTH, BANNER_HEIGHT);
        std::fs::remove_file(&path).unwrap();
        let raw = raw.unwrap();
        assert_eq!(raw.len(), BANNER_LEN);
        assert!(raw.chunks(2).all(|px| px == [0xF8, 0x00]));
    }
}
