//! Text helpers: small text is drawn as is, headings are usually [`FAT`] blown up to big pixels.

use core::convert::Infallible;

use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, Point, Size};
use embedded_graphics::mono_font::ascii::{FONT_5X8, FONT_6X13, FONT_9X18_BOLD};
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
pub const FAT: MonoFont = MonoFont {
    character_spacing: 1,
    ..FONT_5X8
};
/// For headings that don't fit in [`FAT`].
pub const NARROW: MonoFont = FONT_9X18_BOLD;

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
    let Ok(_) = Text::with_text_style(s, anchor, MonoTextStyle::new(&SMALL, color.into()), style)
        .draw(strip);
}

/// Text wrapped to the width of `area` and cut off at its bottom.
pub fn paragraph(
    strip: &mut Strip,
    s: &str,
    area: Rectangle,
    alignment: HorizontalAlignment,
    color: impl Into<Rgb565>,
) {
    let style = TextBoxStyleBuilder::new().alignment(alignment).build();
    let Ok(_) =
        TextBox::with_textbox_style(s, area, MonoTextStyle::new(&SMALL, color.into()), style)
            .draw(strip);
}

/// Width of `s` when drawn with [`heading`].
pub fn heading_width(s: &str, font: &MonoFont, scale: u32) -> u32 {
    let advance = font.character_size.width + font.character_spacing;
    // The last character's spacing doesn't count.
    (s.len() as u32 * advance).saturating_sub(font.character_spacing) * scale
}

/// A line of text with every pixel blown up to `scale`×`scale`: white on top, `color` below, and
/// a hard shadow.
pub fn heading(
    strip: &mut Strip,
    s: &str,
    font: &MonoFont,
    scale: u32,
    top_left: Point,
    color: impl Into<Rgb565>,
) {
    let mut layer = |offset, top, bottom| {
        let mut target = FatPixels {
            strip: &mut *strip,
            origin: top_left + Point::new_equal(offset),
            scale,
            split: font.character_size.height as i32 / 2,
            top,
            bottom,
        };
        let style = MonoTextStyle::new(font, BinaryColor::On);
        let Ok(_) = Text::with_baseline(s, Point::zero(), style, Baseline::Top).draw(&mut target);
    };
    layer(scale.div_ceil(2) as i32, BLACK, BLACK);
    layer(0, WHITE, color.into());
}

pub fn heading_centered(
    strip: &mut Strip,
    s: &str,
    font: &MonoFont,
    scale: u32,
    top_center: Point,
    color: impl Into<Rgb565>,
) {
    let offset = Point::new(heading_width(s, font, scale) as i32 / 2, 0);
    heading(strip, s, font, scale, top_center - offset, color);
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
