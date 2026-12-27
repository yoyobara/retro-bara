//! Flicker-free drawing without a framebuffer.
//!
//! A full frame would take 150 KiB of RAM. Instead a scene is drawn several times, each time
//! into a small strip of the screen, and only finished strips are sent to the display. Scenes can
//! therefore overlap things freely, and nothing half-drawn is ever visible.

use core::convert::Infallible;
use core::fmt::Debug;

use embedded_graphics::Pixel;
use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, Point, Size};
use embedded_graphics::pixelcolor::{Rgb565, RgbColor as _};
use embedded_graphics::primitives::Rectangle;
use static_cell::ConstStaticCell;

use super::{SCREEN, WIDTH};

/// Rows in a full-width strip. Narrower areas get proportionally taller strips.
///
/// A strip is as large as one of the screen's pixel buffers, so it's sent in the background while
/// the next one is drawn.
const STRIP_ROWS: usize = 12;
const STRIP_LEN: usize = WIDTH as usize * STRIP_ROWS;

pub struct Painter<D> {
    screen: D,
    pixels: &'static mut [Rgb565; STRIP_LEN],
}

impl<D> Painter<D>
where
    D: DrawTarget<Color = Rgb565>,
    D::Error: Debug,
{
    /// Panics if called more than once.
    pub fn new(screen: D) -> Self {
        static PIXELS: ConstStaticCell<[Rgb565; STRIP_LEN]> =
            ConstStaticCell::new([Rgb565::BLACK; STRIP_LEN]);
        Self {
            screen,
            pixels: PIXELS.take(),
        }
    }

    /// Repaints `area` of the screen with `scene`, which is called once per strip and must cover
    /// every pixel of the area (strips start out with leftovers of the previous one).
    pub fn paint(&mut self, area: Rectangle, scene: impl Fn(&mut Strip)) {
        let area = area.intersection(&SCREEN);
        if area.is_zero_sized() {
            return;
        }
        let Size { width, height } = area.size;
        let rows = STRIP_LEN as u32 / width;

        for top in (0..height).step_by(rows as usize) {
            let bounds = Rectangle::new(
                area.top_left + Point::new(0, top as i32),
                Size::new(width, rows.min(height - top)),
            );
            let pixels = &mut self.pixels[..(width * bounds.size.height) as usize];
            scene(&mut Strip::new(bounds, pixels));
            self.screen
                .fill_contiguous(&bounds, pixels.iter().copied())
                .unwrap();
        }
    }
}

/// Part of the screen, in screen coordinates. Anything drawn outside of it is clipped.
pub struct Strip<'a> {
    bounds: Rectangle,
    pixels: &'a mut [Rgb565],
}

impl<'a> Strip<'a> {
    /// `pixels` holds the rows of `bounds` from top to bottom.
    pub fn new(bounds: Rectangle, pixels: &'a mut [Rgb565]) -> Self {
        Self { bounds, pixels }
    }

    /// Whether drawing in `area` has any effect. Scenes are drawn once per strip, so anything that
    /// takes long to draw, like text, should be skipped if it doesn't.
    pub fn overlaps(&self, area: &Rectangle) -> bool {
        !self.bounds.intersection(area).is_zero_sized()
    }

    /// The visible rows of `area`: calls `f` with each row's y, its leftmost visible x and its
    /// pixels.
    pub fn for_each_row(&mut self, area: Rectangle, mut f: impl FnMut(i32, i32, &mut [Rgb565])) {
        let visible = area.intersection(&self.bounds);
        if visible.is_zero_sized() {
            return;
        }
        let origin = visible.top_left - self.bounds.top_left;
        let stride = self.bounds.size.width as usize;
        let width = visible.size.width as usize;
        for (y, row) in visible
            .rows()
            .zip(self.pixels.chunks_exact_mut(stride).skip(origin.y as usize))
        {
            let start = origin.x as usize;
            f(y, visible.top_left.x, &mut row[start..start + width]);
        }
    }
}

impl Dimensions for Strip<'_> {
    fn bounding_box(&self) -> Rectangle {
        self.bounds
    }
}

impl DrawTarget for Strip<'_> {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            if self.bounds.contains(point) {
                let Point { x, y } = point - self.bounds.top_left;
                self.pixels[y as usize * self.bounds.size.width as usize + x as usize] = color;
            }
        }
        Ok(())
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        self.for_each_row(*area, |_, _, row| row.fill(color));
        Ok(())
    }
}
