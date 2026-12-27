//! The synthwave landscape behind the carousel and the message screens.

use embedded_graphics::geometry::{Point, Size};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::primitives::Rectangle;

use super::strip::Strip;
use super::theme::{self, Theme, WHITE, YELLOW, gradient, mix, rgb};
use super::{CENTER_X, WIDTH, draw_rect, rect};

pub const HORIZON: i32 = 128;
pub const FLOOR: Rectangle = rect(0, HORIZON, WIDTH, 46);

const SUN_RADIUS: i32 = 56;
const SUN_CENTER_Y: i32 = HORIZON - 18;

const STARS: [Point; 22] = [
    Point::new(14, 42),
    Point::new(38, 36),
    Point::new(63, 50),
    Point::new(22, 74),
    Point::new(82, 36),
    Point::new(9, 104),
    Point::new(104, 52),
    Point::new(47, 92),
    Point::new(133, 38),
    Point::new(161, 33),
    Point::new(188, 44),
    Point::new(70, 112),
    Point::new(214, 36),
    Point::new(239, 54),
    Point::new(263, 38),
    Point::new(291, 46),
    Point::new(309, 76),
    Point::new(252, 88),
    Point::new(276, 108),
    Point::new(306, 116),
    Point::new(92, 82),
    Point::new(226, 104),
];

/// Everything between `top` and the end of the floor.
pub fn draw(strip: &mut Strip, theme: &Theme, top: i32, tick: u32, with_sun: bool) {
    let sky = rect(0, top, WIDTH, (HORIZON - top) as u32);
    gradient(strip, sky, theme.sky_top, theme.sky_bottom, 9);
    for (i, &star) in STARS.iter().enumerate() {
        draw_star(strip, star, star_size(i, tick));
    }
    if with_sun {
        draw_sun(strip);
    }
    draw_floor(strip, theme, tick);
}

/// The area of the only star that looks different at `tick` than one tick earlier.
pub fn twinkling_star(tick: u32) -> Rectangle {
    let star = STARS[tick as usize % STARS.len()];
    Rectangle::with_center(star, Size::new_equal(5))
}

/// 0 to 2; changes when `tick` is `i` modulo the number of stars.
fn star_size(i: usize, tick: u32) -> i32 {
    let count = STARS.len();
    let changes = (tick as usize + count - i) / count;
    [0, 1, 2, 1][(changes + i * 3) % 4]
}

fn draw_star(strip: &mut Strip, center: Point, size: i32) {
    let arm = (2 * size + 1) as u32;
    let color = if size == 2 { YELLOW } else { rgb(0xE8E0FF) };
    let color = Rgb565::from(color);
    draw_rect(strip, rect(center.x - size, center.y, arm, 1), color);
    draw_rect(strip, rect(center.x, center.y - size, 1, arm), color);
    draw_rect(strip, rect(center.x, center.y, 1, 1), WHITE);
}

fn draw_sun(strip: &mut Strip) {
    let top = SUN_CENTER_Y - SUN_RADIUS;
    let area = rect(0, top, WIDTH, (HORIZON - top) as u32);
    strip.for_each_row(area, |y, left, row| {
        let dy = y - SUN_CENTER_Y;
        // Slits that get thicker towards the horizon.
        let below = y - (SUN_CENTER_Y - 14);
        if below >= 0 && below % 9 < 1 + below / 9 {
            return;
        }
        let half_width = (SUN_RADIUS * SUN_RADIUS - dy * dy).isqrt();
        let height = (HORIZON - top) as u32;
        let color = mix(YELLOW, rgb(0xFF3D7F), (y - top) as u32 * 256 / height).into();
        let row_end = left + row.len() as i32;
        let from = (CENTER_X - half_width).clamp(left, row_end) - left;
        let to = (CENTER_X + half_width).clamp(left, row_end) - left;
        row[from as usize..to as usize].fill(color);
    });
}

/// A perspective grid scrolling towards the viewer.
fn draw_floor(strip: &mut Strip, theme: &Theme, tick: u32) {
    const LINE_SPACING: i32 = 40;
    /// Distance between the horizontal lines, in the units of `depth`.
    const DEPTH_SPACING: i32 = 64;
    const SCROLL_PER_TICK: u32 = 8;

    let height = FLOOR.size.height as i32;
    let phase = (tick * SCROLL_PER_TICK) as i32 % DEPTH_SPACING;
    let depth = |dy: i32| 64 * 24 / (dy + 3) + phase;
    let glow = mix(theme.accent, theme::rgb(0xFFFFFF), 96);

    strip.for_each_row(FLOOR, |y, left, row| {
        let dy = y - HORIZON;
        // Lines fade into the distance.
        let line = mix(theme.floor, theme.accent, (70 + dy * 3) as u32).into();
        if dy == 0 {
            row.fill(glow.into());
            return;
        }
        if depth(dy) / DEPTH_SPACING != depth(dy + 1) / DEPTH_SPACING {
            row.fill(line);
            return;
        }
        row.fill(mix(theme.floor, rgb(0), (dy * 2) as u32).into());
        for i in -24..=24 {
            // Half-pixel centred so the grid is symmetric around the middle of the screen.
            let x = CENTER_X + (2 * i + 1) * LINE_SPACING * (dy + 6) / (2 * height);
            if let Some(pixel) = usize::try_from(x - left).ok().and_then(|x| row.get_mut(x)) {
                *pixel = line;
            }
        }
    });
}
