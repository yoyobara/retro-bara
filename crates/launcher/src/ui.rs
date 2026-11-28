//! Launcher screens. The display is 240×320 portrait.
//!
//! Positions come from `embedded-layout` (alignment and stacking relative to other shapes) and
//! multi-line text from `embedded-text` (wrapped, aligned text boxes), so the only fixed geometry
//! is the handful of regions declared below.

use alloc::format;

use board::BoardScreen;
use embedded_graphics::Drawable;
use embedded_graphics::draw_target::{DrawTarget, DrawTargetExt as _};
use embedded_graphics::geometry::{AnchorX, Point, Size};
use embedded_graphics::mono_font::ascii::{FONT_6X13, FONT_10X20};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle, MonoTextStyleBuilder};
use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::{Rgb565, RgbColor as _, WebColors as _};
use embedded_graphics::primitives::{
    Primitive as _, PrimitiveStyle, PrimitiveStyleBuilder, Rectangle, StrokeAlignment,
};
use embedded_graphics::text::{Baseline, LineHeight, Text};
use embedded_layout::layout::linear::{FixedMargin, LinearLayout};
use embedded_layout::prelude::*;
use embedded_text::TextBox;
use embedded_text::alignment::{HorizontalAlignment, VerticalAlignment};
use embedded_text::style::{HeightMode, TextBoxStyle, TextBoxStyleBuilder, VerticalOverdraw};

use crate::flasher::Stage;
use crate::games::{ICON_LEN, ICON_SIZE};
use crate::meta::GameMeta;

const WIDTH: u32 = 240;
const HEIGHT: u32 = 320;
const SCREEN: Rectangle = Rectangle::new(Point::zero(), Size::new(WIDTH, HEIGHT));

const HEADER: Rectangle = Rectangle::new(Point::zero(), Size::new(WIDTH, 24));
const ROW_HEIGHT: u32 = 74;
pub const VISIBLE_ROWS: usize = ((HEIGHT - HEADER.size.height) / ROW_HEIGHT) as usize;
const ROW_PADDING: u32 = (ROW_HEIGHT - ICON_SIZE) / 2;

const MODAL: Rectangle = Rectangle::new(Point::new(12, 40), Size::new(WIDTH - 24, 240));
const PROGRESS_BAR: Rectangle = Rectangle::new(Point::new(20, 170), Size::new(WIDTH - 40, 16));

const BACKGROUND: Rgb565 = Rgb565::BLACK;
const FOREGROUND: Rgb565 = Rgb565::WHITE;
const DIM: Rgb565 = Rgb565::CSS_GRAY;
const ACCENT: Rgb565 = Rgb565::CSS_DODGER_BLUE;
const HIGHLIGHT: Rgb565 = Rgb565::CSS_MIDNIGHT_BLUE;
const PANEL: Rgb565 = Rgb565::new(3, 6, 3);
const ERROR: Rgb565 = Rgb565::CSS_TOMATO;
const PLACEHOLDER: Rgb565 = Rgb565::CSS_DIM_GRAY;

/// Blanks the whole screen, e.g. before drawing the list over another screen's leftovers.
pub fn clear_screen(screen: &mut BoardScreen) {
    screen.clear(BACKGROUND).unwrap();
}

pub fn draw_header(screen: &mut BoardScreen, selected: usize, total: usize) {
    fill(screen, HEADER, HIGHLIGHT);
    let content = inset(HEADER, 6, 0);

    let title = text("RETRO-BARA", &FONT_10X20, FOREGROUND, HIGHLIGHT);
    draw(
        screen,
        title.align_to(&content, horizontal::Left, vertical::Center),
    );

    let counter = format!("{}/{}", selected + 1, total);
    let counter = text(&counter, &FONT_6X13, DIM, HIGHLIGHT);
    draw(
        screen,
        counter.align_to(&content, horizontal::Right, vertical::Center),
    );
}

/// Draws the icon of the game shown in `slot` (0..VISIBLE_ROWS), or a placeholder.
pub fn draw_row_icon(screen: &mut BoardScreen, slot: usize, icon: Option<&[u8; ICON_LEN]>) {
    let area = row_icon_area(slot);
    match icon {
        Some(icon) => {
            let pixels = icon
                .chunks_exact(2)
                .map(|px| Rgb565::from(RawU16::new(u16::from_be_bytes([px[0], px[1]]))));
            screen.fill_contiguous(&area, pixels).unwrap();
        }
        None => {
            fill(screen, area, PLACEHOLDER);
            let mark = text("?", &FONT_10X20, FOREGROUND, PLACEHOLDER);
            draw(
                screen,
                mark.align_to(&area, horizontal::Center, vertical::Center),
            );
        }
    }
}

/// Draws the name next to the icon in `slot`, highlighted if `selected`.
pub fn draw_row_label(screen: &mut BoardScreen, slot: usize, name: &str, selected: bool) {
    let area = row_label_area(slot);
    let background = if selected { HIGHLIGHT } else { BACKGROUND };
    fill(screen, area, background);
    if selected {
        draw(
            screen,
            // Inside, so the outline stays within `area` and the fill above erases it on deselect.
            area.into_styled(
                PrimitiveStyleBuilder::new()
                    .stroke_color(ACCENT)
                    .stroke_width(2)
                    .stroke_alignment(StrokeAlignment::Inside)
                    .build(),
            ),
        );
    }

    let style = TextBoxStyleBuilder::new()
        .vertical_alignment(VerticalAlignment::Middle)
        .height_mode(HeightMode::Exact(VerticalOverdraw::Hidden))
        .build();
    let name = TextBox::with_textbox_style(
        name,
        inset(area, 6, 4),
        font_style(&FONT_6X13, FOREGROUND, background),
        style,
    );
    draw(screen, name);
}

pub fn clear_row(screen: &mut BoardScreen, slot: usize) {
    fill(screen, row_area(slot), BACKGROUND);
}

pub fn draw_modal(screen: &mut BoardScreen, meta: &GameMeta) {
    fill(screen, MODAL, PANEL);
    draw(
        screen,
        MODAL.into_styled(PrimitiveStyle::with_stroke(ACCENT, 2)),
    );
    let content = inset(MODAL, 8, 8);

    let footer = TextBox::with_textbox_style(
        "A/START: launch\nOther: back",
        content,
        font_style(&FONT_6X13, ACCENT, PANEL),
        fit_to_text(HorizontalAlignment::Left),
    )
    .align_to(&content, horizontal::Left, vertical::Bottom);

    let byline = match &meta.author {
        Some(author) => format!("v{}\nby {author}", meta.version),
        None => format!("v{}", meta.version),
    };
    let description = meta.description.as_deref().unwrap_or_default();
    let paragraph = |s, font, color| {
        TextBox::with_textbox_style(
            s,
            content,
            font_style(font, color, PANEL),
            fit_to_text(HorizontalAlignment::Left),
        )
    };
    let body = LinearLayout::vertical(
        Chain::new(paragraph(&meta.name, &FONT_10X20, FOREGROUND))
            .append(paragraph(&byline, &FONT_6X13, DIM))
            .append(paragraph(description, &FONT_6X13, FOREGROUND)),
    )
    .with_spacing(FixedMargin(8))
    .arrange()
    .align_to(&content, horizontal::Left, vertical::Top);

    // A long description is cut off above the footer instead of running into it.
    let body_area = Rectangle::with_corners(
        content.top_left,
        Point::new(
            content.bottom_right().unwrap().x,
            footer.bounds().top_left.y - 8,
        ),
    );
    draw(&mut screen.clipped(&body_area), body);
    draw(screen, footer);
}

/// Full-screen centered message: a title with `details` (may contain newlines) below it.
pub fn draw_message(screen: &mut BoardScreen, title: &str, details: &str, is_error: bool) {
    screen.clear(BACKGROUND).unwrap();
    let title_color = if is_error { ERROR } else { FOREGROUND };

    let details_style = TextBoxStyleBuilder::new()
        .alignment(HorizontalAlignment::Center)
        .height_mode(HeightMode::FitToText)
        .line_height(LineHeight::Pixels(16))
        .build();
    let message = LinearLayout::vertical(
        Chain::new(text(title, &FONT_10X20, title_color, BACKGROUND)).append(
            TextBox::with_textbox_style(
                details,
                inset(SCREEN, 8, 0),
                font_style(&FONT_6X13, DIM, BACKGROUND),
                details_style,
            ),
        ),
    )
    .with_alignment(horizontal::Center)
    .with_spacing(FixedMargin(8))
    .arrange()
    .align_to(&SCREEN, horizontal::Center, vertical::Center);
    draw(screen, message);
}

pub fn draw_progress_frame(screen: &mut BoardScreen, name: &str) {
    screen.clear(BACKGROUND).unwrap();
    let heading = LinearLayout::vertical(
        Chain::new(text("Launching", &FONT_10X20, FOREGROUND, BACKGROUND))
            .append(text(name, &FONT_6X13, DIM, BACKGROUND)),
    )
    .with_alignment(horizontal::Center)
    .with_spacing(FixedMargin(4))
    .arrange()
    .align_to(&PROGRESS_BAR, horizontal::Center, vertical::BottomToTop)
    .translate(Point::new(0, -24));
    draw(screen, heading);
    draw(
        screen,
        PROGRESS_BAR.into_styled(PrimitiveStyle::with_stroke(FOREGROUND, 1)),
    );
}

pub fn draw_progress(screen: &mut BoardScreen, stage: Stage, percent: u32) {
    let stage = match stage {
        Stage::Verifying => "Verifying SD card",
        Stage::Comparing => "Checking installed game",
        Stage::Flashing => "Flashing",
        Stage::Checking => "Verifying flash",
    };
    let status_area = Rectangle::new(Point::zero(), Size::new(WIDTH, 16)).align_to(
        &PROGRESS_BAR,
        horizontal::Center,
        vertical::TopToBottom,
    );
    let status_area = status_area.translate(Point::new(0, 10));
    fill(screen, status_area, BACKGROUND);
    let status = format!("{stage}... {percent}%");
    let status = text(&status, &FONT_6X13, DIM, BACKGROUND);
    draw(
        screen,
        status.align_to(&status_area, horizontal::Center, vertical::Center),
    );

    let track = PROGRESS_BAR.offset(-2);
    let filled = track.size.width * percent.min(100) / 100;
    fill(screen, track.resized_width(filled, AnchorX::Left), ACCENT);
    fill(
        screen,
        track.resized_width(track.size.width - filled, AnchorX::Right),
        BACKGROUND,
    );
}

fn row_area(slot: usize) -> Rectangle {
    let top = HEADER.size.height + slot as u32 * ROW_HEIGHT;
    Rectangle::new(Point::new(0, top as i32), Size::new(WIDTH, ROW_HEIGHT))
}

fn row_icon_area(slot: usize) -> Rectangle {
    Rectangle::new(Point::zero(), Size::new_equal(ICON_SIZE)).align_to(
        &inset(row_area(slot), ROW_PADDING, ROW_PADDING),
        horizontal::Left,
        vertical::Center,
    )
}

/// The rest of the row to the right of the icon.
fn row_label_area(slot: usize) -> Rectangle {
    let icon = row_icon_area(slot);
    let row = inset(row_area(slot), ROW_PADDING, ROW_PADDING);
    Rectangle::with_corners(
        icon.top_left + Point::new(ICON_SIZE as i32 + 4, 0),
        row.bottom_right().unwrap(),
    )
}

/// Shrinks `area` by `x` on the left and right and `y` on the top and bottom.
fn inset(area: Rectangle, x: u32, y: u32) -> Rectangle {
    Rectangle::new(
        area.top_left + Point::new(x as i32, y as i32),
        area.size.saturating_sub(Size::new(2 * x, 2 * y)),
    )
}

/// Wrapped text whose box grows to fit it, for stacking in layouts.
fn fit_to_text(alignment: HorizontalAlignment) -> TextBoxStyle {
    TextBoxStyleBuilder::new()
        .alignment(alignment)
        .height_mode(HeightMode::FitToText)
        .build()
}

/// Text is always drawn with a solid background: the display then gets one block write per
/// glyph instead of one write per pixel.
fn font_style<'a>(
    font: &'a MonoFont<'a>,
    color: Rgb565,
    background: Rgb565,
) -> MonoTextStyle<'a, Rgb565> {
    MonoTextStyleBuilder::new()
        .font(font)
        .text_color(color)
        .background_color(background)
        .build()
}

/// A single line of text, to be positioned with `align_to`.
fn text<'a>(
    s: &'a str,
    font: &'a MonoFont<'a>,
    color: Rgb565,
    background: Rgb565,
) -> Text<'a, MonoTextStyle<'a, Rgb565>> {
    Text::with_baseline(
        s,
        Point::zero(),
        font_style(font, color, background),
        Baseline::Top,
    )
}

fn fill(screen: &mut BoardScreen, area: Rectangle, color: Rgb565) {
    screen.fill_solid(&area, color).unwrap();
}

fn draw<D>(target: &mut D, drawable: impl Drawable<Color = Rgb565>)
where
    D: DrawTarget<Color = Rgb565>,
    D::Error: core::fmt::Debug,
{
    drawable.draw(target).unwrap();
}
