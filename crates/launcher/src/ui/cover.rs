//! Game covers: the large pictures in the carousel.

use embedded_graphics::geometry::Point;
use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::{IntoStorage as _, Rgb565};
use static_cell::ConstStaticCell;

use super::sprites;
use super::strip::Strip;
use super::theme::{BLACK, INK, Theme, mix, rgb, shade};
use super::{WIDTH, draw_rect, rect};

/// Half the screen in both directions.
pub const COVER_WIDTH: u32 = 160;
pub const COVER_HEIGHT: u32 = 120;
pub const COVER_LEN: usize = (COVER_WIDTH * COVER_HEIGHT * 2) as usize;

/// Row-major big-endian RGB565, the format of images on the SD card.
pub type Cover = [u8; COVER_LEN];

/// The selected game and its two neighbours.
const CACHED: usize = 3;

struct Slot {
    game: Option<usize>,
    pixels: &'static mut Cover,
}

/// Keeps the covers around the selected game in memory, so scrolling never waits for the card.
pub struct Covers([Slot; CACHED]);

impl Covers {
    /// Panics if called more than once.
    pub fn new() -> Self {
        static PIXELS: ConstStaticCell<[Cover; CACHED]> =
            ConstStaticCell::new([[0; COVER_LEN]; CACHED]);
        Self(
            PIXELS
                .take()
                .each_mut()
                .map(|pixels| Slot { game: None, pixels }),
        )
    }

    pub fn get(&self, game: usize) -> Option<&Cover> {
        let slot = self.0.iter().find(|slot| slot.game == Some(game))?;
        Some(slot.pixels)
    }

    /// The most important game to load next: the selected one, then its neighbours.
    pub fn next_missing(&self, selected: usize, total: usize) -> Option<usize> {
        [
            Some(selected),
            selected.checked_add(1),
            selected.checked_sub(1),
        ]
        .into_iter()
        .flatten()
        .find(|&game| game < total && self.get(game).is_none())
    }

    /// Memory for the cover of `game`, replacing the one furthest from `selected`.
    pub fn insert(&mut self, game: usize, selected: usize) -> &mut Cover {
        let slot = self
            .0
            .iter_mut()
            .max_by_key(|slot| slot.game.map_or(usize::MAX, |game| game.abs_diff(selected)))
            .unwrap();
        slot.game = Some(game);
        slot.pixels
    }
}

/// Where and how to draw a cover.
pub struct Placement {
    pub center_x: i32,
    /// First row below the picture.
    pub bottom: i32,
    /// 256 is full size.
    pub scale: u32,
    /// 256 is full brightness.
    pub brightness: u32,
    /// Height of the reflection on the floor.
    pub reflection_rows: u32,
}

/// Draws a framed cover standing on a floor that can be shiny. A cover that isn't loaded yet is left blank.
pub fn draw(strip: &mut Strip, cover: Option<&Cover>, theme: &Theme, at: &Placement) {
    const FRAME: i32 = 3;
    const OUTLINE: i32 = FRAME + 2;

    let width = (COVER_WIDTH * at.scale / 256) as i32;
    let height = (COVER_HEIGHT * at.scale / 256) as i32;
    let left = at.center_x - width / 2;
    let top = at.bottom - height;

    let frame_color = shade(mix(theme.accent, rgb(0xFFFFFF), 130).into(), at.brightness);
    for (border, color) in [(OUTLINE, BLACK), (FRAME, frame_color)] {
        // Two overlapping rectangles make notched corners.
        for (x, y) in [(border, border - 2), (border - 2, border)] {
            let (w, h) = ((width + 2 * x) as u32, (height + 2 * y) as u32);
            draw_rect(strip, rect(left - x, top - y, w, h), color);
        }
    }

    // Fills `out` with row `y` of the scaled picture, starting at column `x`.
    let blank = Rgb565::from(mix(theme.floor, theme.sky_top, 128));
    let step = (COVER_WIDTH << 16) / width as u32;
    let copy_row = |x: i32, y: i32, brightness: u32, out: &mut [Rgb565]| {
        let Some(cover) = cover else {
            out.fill(shade(blank, brightness));
            return;
        };
        let row_len = COVER_WIDTH as usize * 2;
        let row = (y as u32 * COVER_HEIGHT / height as u32) as usize * row_len;
        let row = &cover[row..row + row_len];
        let mut source_x = x as u32 * step;
        for out in out {
            let i = (source_x >> 16) as usize * 2;
            let color = RawU16::new(u16::from_be_bytes([row[i], row[i + 1]]));
            *out = shade(color.into(), brightness);
            source_x += step;
        }
    };

    let picture = rect(left, top, width as u32, height as u32);
    strip.for_each_row(picture, |y, row_left, row| {
        copy_row(row_left - left, y - top, at.brightness, row);
    });

    let reflection_top = at.bottom + OUTLINE + 1;
    let reflection = rect(left, reflection_top, width as u32, at.reflection_rows);
    strip.for_each_row(reflection, |y, row_left, row| {
        let depth = y - reflection_top;
        let fade = (at.reflection_rows - depth as u32) * 160 / at.reflection_rows;
        let brightness = at.brightness * fade / 256;
        let mut mirrored = [BLACK; COVER_WIDTH as usize];
        let mirrored = &mut mirrored[..row.len()];
        copy_row(row_left - left, height - 1 - depth, brightness, mirrored);
        // Every other pixel is see-through.
        let first = (row_left + y) as usize % 2;
        for (out, color) in row.iter_mut().zip(mirrored).skip(first).step_by(2) {
            *out = *color;
        }
    });
}

/// Fills `cover` with generated art for a game without a banner: a cartridge with the game's icon
/// (raw pixels, like a cover) on its label.
pub fn generate(cover: &mut Cover, game: usize, icon: Option<&[u8]>) {
    let theme = Theme::of(game);
    let center = Point::new(COVER_WIDTH as i32 / 2, COVER_HEIGHT as i32 / 2);
    for (y, bytes) in (0..).zip(cover.chunks_exact_mut(COVER_WIDTH as usize * 2)) {
        let mut row = [BLACK; COVER_WIDTH as usize];
        let mut strip = Strip::new(rect(0, y, COVER_WIDTH, 1), &mut row);
        draw_pattern(&mut strip, game, &theme);
        sprites::cartridge(&mut strip, center, &theme, icon);
        for (bytes, color) in bytes.chunks_exact_mut(2).zip(row) {
            bytes.copy_from_slice(&color.into_storage().to_be_bytes());
        }
    }
}

fn draw_pattern(strip: &mut Strip, game: usize, theme: &Theme) {
    /// Directions 22.5° apart, covering half a turn.
    const RAYS: [(i32, i32); 8] = [
        (100, 0),
        (92, 38),
        (71, 71),
        (38, 92),
        (0, 100),
        (-38, 92),
        (-71, 71),
        (-92, 38),
    ];

    let light = Rgb565::from(mix(theme.accent, theme.sky_bottom, 100));
    let dark = Rgb565::from(mix(theme.sky_bottom, INK, 110));
    let area = rect(0, 0, WIDTH, COVER_HEIGHT);
    strip.for_each_row(area, |y, left, row| {
        for (x, out) in (left..).zip(row) {
            let is_light = match game % 3 {
                0 => {
                    let (dx, dy) = (x - COVER_WIDTH as i32 / 2, y - COVER_HEIGHT as i32 / 2);
                    let passed = RAYS.iter().filter(|(rx, ry)| rx * dy > ry * dx).count();
                    passed % 2 == 0
                }
                1 => (x + y) / 16 % 2 == (x - y + 160) / 16 % 2,
                _ => (x + y) / 14 % 2 == 0,
            };
            *out = if is_light { light } else { dark };
        }
    });
}
