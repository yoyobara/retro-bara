//! Drawings made of rectangles.

use embedded_graphics::Drawable as _;
use embedded_graphics::geometry::{Point, Size};
use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::{Rgb565, Rgb888};
use embedded_graphics::primitives::{Circle, Primitive as _, PrimitiveStyle, Rectangle};
use embedded_graphics::text::Alignment;

use super::strip::Strip;
use super::text;
use super::theme::{BLACK, INK, Theme, WHITE, YELLOW, mix, rgb};
use super::{WIDTH, draw_rect, rect};

pub const ICON_SIZE: u32 = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Neutral,
    Sad,
    Dead,
}

/// Size of [`sd_card`], including its outline.
pub const SD_CARD_SIZE: Size = Size::new(72, 88);

/// An SD card with a face.
pub fn sd_card(strip: &mut Strip, top_left: Point, color: Rgb888, face: Face) {
    let Point { x, y } = top_left;
    let light = mix(color, rgb(0xFFFFFF), 110);
    let dark = mix(color, INK, 110);

    // The body has a chamfered top right corner, so it's drawn row by row.
    let mut body = |inset: i32, color: Rgb565| {
        let Size { width, height } = SD_CARD_SIZE;
        let size = Size::new(width - 2 * inset as u32, height - 2 * inset as u32);
        let area = Rectangle::new(top_left + Point::new_equal(inset), size);
        strip.for_each_row(area, |row_y, left, row| {
            let chamfer = (18 - (row_y - y - inset)).max(0) / 2 * 2;
            let right = area.top_left.x + size.width as i32 - chamfer;
            let len = (right - left).clamp(0, row.len() as i32);
            row[..len as usize].fill(color);
        });
    };
    body(0, BLACK);
    body(3, color.into());

    draw_rect(strip, rect(x + 3, y + 3, 3, 82), light);
    draw_rect(strip, rect(x + 3, y + 81, 66, 4), dark);
    for i in 0..5 {
        draw_rect(strip, rect(x + 11 + i * 9, y + 8, 6, 14), BLACK);
        draw_rect(strip, rect(x + 11 + i * 9, y + 8, 5, 13), YELLOW);
    }

    draw_rect(strip, rect(x + 10, y + 30, 52, 44), dark);
    draw_rect(strip, rect(x + 12, y + 32, 48, 40), rgb(0xFFF6E0));
    draw_face(strip, Point::new(x + 36, y + 51), face);
}

fn draw_face(strip: &mut Strip, center: Point, face: Face) {
    const CHEEK: Rgb888 = rgb(0xFF9DB0);

    let mut dot = |x: i32, y: i32, w, h, color: Rgb888| {
        draw_rect(strip, rect(center.x + x, center.y + y, w, h), color);
    };
    for side in [-1, 1] {
        let eye = side * 11;
        if face == Face::Dead {
            for i in -2..=2 {
                dot(eye + i * 2 - 1, -7 + i * 2, 2, 2, INK);
                dot(eye + i * 2 - 1, -7 - i * 2, 2, 2, INK);
            }
        } else {
            dot(eye - 3, -11, 6, 9, INK);
            dot(eye - 2, -10, 2, 3, rgb(0xFFFFFF));
        }
        dot(side * 18 - 3, 1, 6, 3, CHEEK);
        if face != Face::Neutral {
            dot(side * 7 - 1, 9, 2, 3, INK);
        }
    }
    match face {
        Face::Neutral => dot(-5, 5, 10, 2, INK),
        Face::Sad | Face::Dead => dot(-6, 7, 12, 2, INK),
    }
    if face == Face::Sad {
        // A tear.
        dot(12, 0, 4, 6, rgb(0x4DB8FF));
        dot(13, -2, 2, 2, rgb(0x4DB8FF));
    }
}

/// The slot the SD card goes into.
pub fn card_slot(strip: &mut Strip, center: Point) {
    let Point { x, y } = center;
    draw_rect(strip, rect(x - 56, y - 7, 112, 14), BLACK);
    draw_rect(strip, rect(x - 54, y - 5, 108, 10), rgb(0x5A4B8A));
    draw_rect(strip, rect(x - 54, y - 5, 108, 2), rgb(0x9A8AD0));
    draw_rect(strip, rect(x - 40, y - 2, 80, 4), BLACK);
}

/// A game cartridge, 104×112, with an `ICON_SIZE` icon (raw big-endian RGB565) on its label.
pub fn cartridge(strip: &mut Strip, center: Point, theme: &Theme, icon: Option<&[u8]>) {
    let (x, y) = (center.x - 52, center.y - 56);
    let plastic = rgb(0xD5CFE2);
    let light = rgb(0xF6F2FF);
    let dark = rgb(0x8F86AB);

    draw_rect(strip, rect(x + 2, y, 100, 112), BLACK);
    draw_rect(strip, rect(x, y + 2, 104, 108), BLACK);
    draw_rect(strip, rect(x + 3, y + 3, 98, 106), plastic);
    draw_rect(strip, rect(x + 3, y + 3, 98, 3), light);
    draw_rect(strip, rect(x + 3, y + 3, 3, 106), light);
    draw_rect(strip, rect(x + 98, y + 3, 3, 106), dark);
    draw_rect(strip, rect(x + 3, y + 106, 98, 3), dark);
    for i in 0..3 {
        for side in [x + 10, x + 76] {
            draw_rect(strip, rect(side, y + 9 + i * 4, 18, 2), dark);
        }
    }
    draw_rect(strip, rect(x + 34, y + 8, 36, 12), dark);
    draw_rect(strip, rect(x + 36, y + 10, 32, 8), theme.accent);

    let label = rect(x + 16, y + 24, 72, 72);
    draw_rect(strip, label, BLACK);
    draw_rect(strip, rect(x + 18, y + 26, 68, 68), theme.accent);
    let screen = rect(x + 20, y + 28, ICON_SIZE, ICON_SIZE);
    match icon {
        Some(icon) => strip.for_each_row(screen, |row_y, left, row| {
            let y = (row_y - screen.top_left.y) as usize;
            let x = (left - screen.top_left.x) as usize;
            let bytes = icon[(y * ICON_SIZE as usize + x) * 2..].chunks_exact(2);
            for (out, px) in row.iter_mut().zip(bytes) {
                *out = RawU16::new(u16::from_be_bytes([px[0], px[1]])).into();
            }
        }),
        None => {
            draw_rect(strip, screen, theme.sky_top);
            let top_center = Point::new(center.x, y + 36);
            text::heading_centered(strip, "?", 6, top_center, theme.accent);
        }
    }

    // Arrow showing which way it goes in.
    for i in 0..6 {
        let half = 6 - i;
        let row = rect(center.x - half, y + 99 + i, 2 * half as u32, 1);
        draw_rect(strip, row, dark);
    }
}

/// A round button with a letter on it, followed by what it does.
pub fn button_hint(strip: &mut Strip, top_left: Point, letter: &str, color: Rgb888, label: &str) {
    const HEIGHT: u32 = 19;
    if !strip.overlaps(&rect(0, top_left.y, WIDTH, HEIGHT)) {
        return;
    }
    let mut disc = |offset: i32, color: Rgb888| {
        let Ok(()) = Circle::new(top_left + Point::new(0, offset), 17)
            .into_styled(PrimitiveStyle::with_fill(Rgb565::from(color)))
            .draw(strip);
    };
    disc(2, mix(color, INK, 150));
    disc(0, color);
    let letter_at = top_left + Point::new(6, 2);
    text::small(strip, letter, letter_at, Alignment::Left, WHITE);
    let label_at = top_left + Point::new(22, 3);
    text::small(strip, label, label_at, Alignment::Left, WHITE);
}

/// A triangle, 7×13, pointing left (`direction` -1) or right (1).
pub fn arrow(strip: &mut Strip, tip: Point, direction: i32, color: impl Into<Rgb565>) {
    let color = color.into();
    for i in 0..7 {
        let column = rect(tip.x - direction * i, tip.y - i, 1, 2 * i as u32 + 1);
        draw_rect(strip, column, color);
    }
}
