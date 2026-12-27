//! Text helpers: small text is drawn as is, headings are [`FAT`] blown up to big pixels.

use core::convert::Infallible;

use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, Point, Size};
use embedded_graphics::mono_font::ascii::{FONT_5X8, FONT_6X13};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::{BinaryColor, Rgb565};
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use embedded_graphics::{Drawable as _, Pixel};
use embedded_text::TextBox;
use embedded_text::alignment::HorizontalAlignment;
use embedded_text::style::TextBoxStyleBuilder;

use super::strip::Strip;
use super::theme::{BLACK, WHITE};

pub const SMALL: MonoFont = FONT_6X13;
/// Meant to be scaled up.
const FAT: MonoFont = MonoFont {
    character_spacing: 1,
    ..FONT_5X8
};

/// One line of text; `anchor` is its top left, top centre or top right, depending on `alignment`.
pub fn small(
    strip: &mut Strip,
    s: &str,
    anchor: Point,
    alignment: Alignment,
    color: impl Into<Rgb565>,
) {
    let style = TextStyleBuilder::new()
        .alignment(alignment)
        .baseline(Baseline::Top)
        .build();
    let text = Text::with_text_style(s, anchor, MonoTextStyle::new(&SMALL, color.into()), style);
    if strip.overlaps(&text.bounding_box()) {
        let Ok(_) = text.draw(strip);
    }
}

/// Text wrapped to the width of `area` and cut off at its bottom.
pub fn paragraph(
    strip: &mut Strip,
    s: &str,
    area: Rectangle,
    alignment: HorizontalAlignment,
    color: impl Into<Rgb565>,
) {
    if !strip.overlaps(&area) {
        return;
    }
    let style = TextBoxStyleBuilder::new().alignment(alignment).build();
    let Ok(_) =
        TextBox::with_textbox_style(s, area, MonoTextStyle::new(&SMALL, color.into()), style)
            .draw(strip);
}

/// Width of `s` when drawn with [`heading`].
pub fn heading_width(s: &str, scale: u32) -> u32 {
    let advance = FAT.character_size.width + FAT.character_spacing;
    // The last character's spacing doesn't count.
    (s.len() as u32 * advance).saturating_sub(FAT.character_spacing) * scale
}

/// A line of text with every pixel blown up to `scale`×`scale`: white on top, `color` below, and
/// a hard shadow.
pub fn heading(strip: &mut Strip, s: &str, scale: u32, top_left: Point, color: impl Into<Rgb565>) {
    // One more pixel than the text itself, for the shadow.
    let size = Size::new(heading_width(s, scale), FAT.character_size.height * scale);
    if !strip.overlaps(&Rectangle::new(top_left, size + Size::new_equal(scale))) {
        return;
    }
    let mut layer = |offset, top, bottom| {
        let mut target = FatPixels {
            strip: &mut *strip,
            origin: top_left + Point::new_equal(offset),
            scale,
            split: FAT.character_size.height as i32 / 2,
            top,
            bottom,
        };
        let style = MonoTextStyle::new(&FAT, BinaryColor::On);
        let Ok(_) = Text::with_baseline(s, Point::zero(), style, Baseline::Top).draw(&mut target);
    };
    layer(scale.div_ceil(2) as i32, BLACK, BLACK);
    layer(0, WHITE, color.into());
}

pub fn heading_centered(
    strip: &mut Strip,
    s: &str,
    scale: u32,
    top_center: Point,
    color: impl Into<Rgb565>,
) {
    let offset = Point::new(heading_width(s, scale) as i32 / 2, 0);
    heading(strip, s, scale, top_center - offset, color);
}

/// Draws every pixel as a square of `scale`×`scale` pixels.
struct FatPixels<'a, 'b> {
    strip: &'a mut Strip<'b>,
    origin: Point,
    scale: u32,
    /// First row in the `bottom` colour.
    split: i32,
    top: Rgb565,
    bottom: Rgb565,
}

impl Dimensions for FatPixels<'_, '_> {
    fn bounding_box(&self) -> Rectangle {
        let area = self.strip.bounding_box();
        Rectangle::new(
            (area.top_left - self.origin) / self.scale as i32,
            area.size / self.scale + Size::new_equal(1),
        )
    }
}

impl DrawTarget for FatPixels<'_, '_> {
    type Color = BinaryColor;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, color) in pixels {
            if color.is_on() {
                let area = Rectangle::new(
                    self.origin + point * self.scale as i32,
                    Size::new_equal(self.scale),
                );
                let color = if point.y < self.split {
                    self.top
                } else {
                    self.bottom
                };
                self.strip.fill_solid(&area, color)?;
            }
        }
        Ok(())
    }
}
