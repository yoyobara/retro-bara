//! Colours. Each game gets one of [`THEMES`], and the whole launcher takes on its colours while
//! the game is selected.

use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::{IntoStorage as _, Rgb565, Rgb888, RgbColor as _};
use embedded_graphics::primitives::Rectangle;

use super::strip::Strip;

pub const WHITE: Rgb565 = Rgb565::WHITE;
pub const BLACK: Rgb565 = Rgb565::BLACK;
pub const INK: Rgb888 = rgb(0x120A26);
pub const DIM: Rgb888 = rgb(0xA79CC8);
pub const RED: Rgb888 = rgb(0xFF3B4E);
pub const ORANGE: Rgb888 = rgb(0xFF9A2E);
pub const YELLOW: Rgb888 = rgb(0xFFE14D);
pub const GREEN: Rgb888 = rgb(0x2ED47A);
pub const BLUE: Rgb888 = rgb(0x2E9BFF);

#[derive(Clone, Copy)]
pub struct Theme {
    pub sky_top: Rgb888,
    pub sky_bottom: Rgb888,
    pub floor: Rgb888,
    pub accent: Rgb888,
}

const THEMES: [Theme; 6] = [
    // Sunset
    Theme {
        sky_top: rgb(0x2A0E5C),
        sky_bottom: rgb(0xFF5C8A),
        floor: rgb(0x2B0B45),
        accent: rgb(0xFF4FC3),
    },
    // Ocean
    Theme {
        sky_top: rgb(0x06184F),
        sky_bottom: rgb(0x18C5D9),
        floor: rgb(0x04234A),
        accent: rgb(0x35F0FF),
    },
    // Lava
    Theme {
        sky_top: rgb(0x4A0B2B),
        sky_bottom: rgb(0xFF8A2B),
        floor: rgb(0x3D0A1C),
        accent: rgb(0xFFC933),
    },
    // Jungle
    Theme {
        sky_top: rgb(0x04304A),
        sky_bottom: rgb(0x52D05A),
        floor: rgb(0x05302C),
        accent: rgb(0xB4FF4A),
    },
    // Grape
    Theme {
        sky_top: rgb(0x1B0F6B),
        sky_bottom: rgb(0xB45CFF),
        floor: rgb(0x1F0D52),
        accent: rgb(0xC9A0FF),
    },
    // Candy
    Theme {
        sky_top: rgb(0x0C3C8C),
        sky_bottom: rgb(0xFF8FB8),
        floor: rgb(0x3A1560),
        accent: rgb(0xFF7A8A),
    },
];

impl Theme {
    pub fn of(game: usize) -> Self {
        THEMES[game % THEMES.len()]
    }

    /// `t` is 0 (all `self`) to 256 (all `other`).
    pub fn blend(self, other: Self, t: u32) -> Self {
        Self {
            sky_top: mix(self.sky_top, other.sky_top, t),
            sky_bottom: mix(self.sky_bottom, other.sky_bottom, t),
            floor: mix(self.floor, other.floor, t),
            accent: mix(self.accent, other.accent, t),
        }
    }
}

pub const fn rgb(hex: u32) -> Rgb888 {
    Rgb888::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `t` is 0 (all `a`) to 256 (all `b`).
pub fn mix(a: Rgb888, b: Rgb888, t: u32) -> Rgb888 {
    let channel = |a: u8, b: u8| ((a as u32 * (256 - t) + b as u32 * t) >> 8) as u8;
    Rgb888::new(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

/// Scales the brightness of `color` by `t`/256.
///
/// This runs for every pixel of the covers, so all channels are scaled with one multiplication:
/// they are spread out over 32 bits, leaving room for a 5-bit factor.
pub fn shade(color: Rgb565, t: u32) -> Rgb565 {
    const SPREAD: u32 = 0x07E0_F81F;
    let color = color.into_storage() as u32;
    let color = (color | color << 16) & SPREAD;
    let color = ((color * (t / 8)) >> 5) & SPREAD;
    RawU16::new((color | color >> 16) as u16).into()
}

/// Vertical gradient made of a few flat bands with dithered transitions, like on a 16-bit console.
pub fn gradient(strip: &mut Strip, area: Rectangle, top: Rgb888, bottom: Rgb888, bands: u32) {
    const BAYER: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

    let height = area.size.height.max(1);
    strip.for_each_row(area, |y, left, row| {
        let level = (y - area.top_left.y) as u32 * bands * 16 / height;
        let pattern = BAYER[y as usize % 4].map(|threshold| {
            let band = (level + threshold) / 16;
            Rgb565::from(mix(top, bottom, (band * 256 / bands).min(256)))
        });
        for (x, pixel) in (left as usize..).zip(row) {
            *pixel = pattern[x % 4];
        }
    });
}
