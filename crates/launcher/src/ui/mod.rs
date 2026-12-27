//! Launcher screens. The display is 320×240 landscape.
//!
//! Every screen has the same three parts: a header, a stage with the landscape and whatever is
//! standing in it, and a text panel. Each is a function from state to pixels, painted through a
//! [`Painter`] either as a whole or just the area that changed.

mod backdrop;
mod cover;
mod sprites;
mod strip;
mod text;
mod theme;

use alloc::format;
use core::fmt::Debug;

use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Point, Size};
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::text::Alignment;
use embedded_text::alignment::HorizontalAlignment;

pub use cover::{Cover, Covers, generate as generate_cover};
pub use sprites::ICON_SIZE;

use crate::flasher::Stage;
use crate::meta::GameMeta;
use cover::Placement;
use sprites::Face;
use strip::{Painter, Strip};
use theme::{BLACK, BLUE, DIM, GREEN, INK, ORANGE, RED, Theme, WHITE, YELLOW, mix, rgb};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const CENTER_X: i32 = WIDTH as i32 / 2;

const SCREEN: Rectangle = rect(0, 0, WIDTH, HEIGHT);
const HEADER: Rectangle = rect(0, 0, WIDTH, 28);
const STAGE: Rectangle = rect(0, 28, WIDTH, 146);
const PANEL: Rectangle = rect(0, 174, WIDTH, 66);

const DETAILS: Rectangle = rect(16, 24, WIDTH - 32, 192);
const PROGRESS: Rectangle = rect(16, 204, WIDTH - 32, 36);
const PRESS_ANY_BUTTON: Rectangle = rect(0, 223, WIDTH, 14);
/// Where the SD card floats on the message screens.
const NOTICE_SPRITE: Rectangle = rect(124, 33, sprites::SD_CARD_SIZE.width, 98);

/// First row below the selected cover.
const COVER_BOTTOM: i32 = 158;
const REFLECTION_ROWS: u32 = 16;

/// One game in the carousel, in the units of [`Home::scroll`].
pub const SCROLL_PER_GAME: i32 = 256;

/// The carousel screen.
pub struct Home<'a> {
    pub game: &'a GameMeta,
    pub selected: usize,
    pub total: usize,
    pub covers: &'a Covers,
    /// Position of the carousel; `selected * SCROLL_PER_GAME` when at rest.
    pub scroll: i32,
    /// Counts up to drive the idle animations.
    pub tick: u32,
}

/// Something that went wrong, shown full-screen.
#[derive(Clone, Copy)]
pub enum Notice {
    NoCard,
    UnreadableCard,
    NoGames,
    LaunchFailed(&'static str),
}

pub struct Ui<D> {
    painter: Painter<D>,
}

impl<D> Ui<D>
where
    D: DrawTarget<Color = Rgb565>,
    D::Error: Debug,
{
    /// Panics if called more than once.
    pub fn new(screen: D) -> Self {
        Self {
            painter: Painter::new(screen),
        }
    }

    pub fn show_splash(&mut self) {
        self.painter.paint(SCREEN, draw_splash);
    }

    pub fn show_home(&mut self, home: &Home) {
        self.painter.paint(SCREEN, |strip| draw_home(strip, home));
    }

    /// Repaints what changes when another game is selected.
    pub fn update_home_selection(&mut self, home: &Home) {
        self.painter.paint(HEADER, |strip| draw_home(strip, home));
        self.painter.paint(PANEL, |strip| draw_home(strip, home));
    }

    /// Repaints what changes when the carousel moves or a cover is loaded.
    pub fn update_home_stage(&mut self, home: &Home) {
        self.painter.paint(STAGE, |strip| draw_home(strip, home));
    }

    /// Repaints what changes with every tick.
    pub fn update_home_tick(&mut self, home: &Home) {
        for area in [backdrop::FLOOR, backdrop::twinkling_star(home.tick)] {
            self.painter.paint(area, |strip| draw_home(strip, home));
        }
    }

    pub fn show_details(&mut self, home: &Home) {
        self.painter.paint(SCREEN, |strip| {
            draw_home(strip, home);
            draw_details(strip, home);
        });
    }

    pub fn show_notice(&mut self, notice: Notice, tick: u32) {
        self.painter
            .paint(SCREEN, |strip| draw_notice(strip, notice, tick));
    }

    /// Repaints what changes with every tick.
    pub fn update_notice_tick(&mut self, notice: Notice, tick: u32) {
        for area in [
            backdrop::FLOOR,
            NOTICE_SPRITE,
            backdrop::twinkling_star(tick),
            PRESS_ANY_BUTTON,
        ] {
            self.painter
                .paint(area, |strip| draw_notice(strip, notice, tick));
        }
    }

    pub fn show_launch(&mut self, home: &Home) {
        self.painter.paint(SCREEN, |strip| draw_launch(strip, home));
    }

    pub fn update_launch_progress(&mut self, stage: Stage, percent: u32) {
        self.painter
            .paint(PROGRESS, |strip| draw_progress(strip, stage, percent));
    }
}

fn draw_splash(strip: &mut Strip) {
    let theme = Theme::of(0);
    backdrop::draw(strip, &theme, 0, 0, true);
    let mut logo = |s, y, color| {
        let top_center = Point::new(CENTER_X, y);
        text::heading_centered(strip, s, 6, top_center, color);
    };
    logo("RETRO", 14, YELLOW);
    logo("BARA", 68, rgb(0xFF3DB8));
    draw_panel(strip, &theme);
    let center = Point::new(CENTER_X, PANEL.top_left.y + 27);
    text::small(strip, "Reading SD card...", center, Alignment::Center, DIM);
}

fn draw_home(strip: &mut Strip, home: &Home) {
    let counter = format!("{}/{}", home.selected + 1, home.total);
    draw_header(strip, &counter);
    draw_carousel(strip, home);

    let theme = Theme::of(home.selected);
    draw_panel(strip, &theme);
    draw_title(strip, &home.game.name, theme.accent);
    let byline = byline(home.game);
    let byline_at = Point::new(CENTER_X, 205);
    text::small(strip, &byline, byline_at, Alignment::Center, DIM);
    draw_position(strip, home, &theme);
    sprites::button_hint(strip, Point::new(8, 220), "A", RED, "PLAY");
    sprites::button_hint(strip, Point::new(266, 220), "B", BLUE, "INFO");
}

fn draw_carousel(strip: &mut Strip, home: &Home) {
    let current = home.scroll.max(0) as usize / SCROLL_PER_GAME as usize;
    let fraction = home.scroll.max(0) % SCROLL_PER_GAME;
    let theme = Theme::of(current).blend(Theme::of(current + 1), fraction as u32);
    backdrop::draw(strip, &theme, STAGE.top_left.y, home.tick, false);

    // Outermost first, so the ones closer to the middle end up on top.
    let nearest = if fraction < SCROLL_PER_GAME / 2 {
        [
            Some(current + 2),
            current.checked_sub(1),
            Some(current + 1),
            Some(current),
        ]
    } else {
        [
            current.checked_sub(1),
            Some(current + 2),
            Some(current),
            Some(current + 1),
        ]
    };
    for game in nearest.into_iter().flatten().filter(|&i| i < home.total) {
        let offset = game as i32 * SCROLL_PER_GAME - home.scroll;
        let distance = offset.unsigned_abs().min(SCROLL_PER_GAME as u32);
        let placement = Placement {
            center_x: CENTER_X + offset * 152 / SCROLL_PER_GAME,
            bottom: COVER_BOTTOM - distance as i32 * 10 / SCROLL_PER_GAME,
            scale: 256 - distance / 4,
            brightness: 256 - distance / 2,
            reflection_rows: REFLECTION_ROWS,
        };
        cover::draw(strip, home.covers.get(game), &Theme::of(game), &placement);
    }
}

/// Shows where in the list the selected game is: a dot per game, or a scroll bar if there are
/// too many.
fn draw_position(strip: &mut Strip, home: &Home, theme: &Theme) {
    const Y: i32 = 229;
    const DOT_SPACING: i32 = 14;
    const MAX_DOTS: usize = 11;
    /// Between the button hints.
    const AREA: Rectangle = rect(70, Y - 6, WIDTH - 140, 13);
    const TRACK: Rectangle = rect(86, Y - 2, WIDTH - 172, 4);

    let unlit = mix(INK, theme.accent, 80);
    if home.total <= MAX_DOTS {
        let first = CENTER_X - (home.total as i32 - 1) * DOT_SPACING / 2;
        for i in 0..home.total {
            let x = first + i as i32 * DOT_SPACING;
            if i == home.selected {
                draw_rect(strip, rect(x - 5, Y - 4, 10, 8), WHITE);
                draw_rect(strip, rect(x - 4, Y - 3, 8, 6), theme.accent);
            } else {
                draw_rect(strip, rect(x - 2, Y - 2, 4, 4), unlit);
            }
        }
    } else {
        draw_rect(strip, TRACK, unlit);
        let thumb = (TRACK.size.width / home.total as u32).max(12);
        let travel = (TRACK.size.width - thumb) as usize;
        let x = TRACK.top_left.x + (travel * home.selected / (home.total - 1)) as i32;
        draw_rect(strip, rect(x, Y - 4, thumb, 8), theme.accent);
    }

    if home.selected > 0 {
        sprites::arrow(strip, Point::new(AREA.top_left.x, Y), -1, theme.accent);
    }
    if home.selected + 1 < home.total {
        let right = AREA.top_left.x + AREA.size.width as i32 - 1;
        sprites::arrow(strip, Point::new(right, Y), 1, theme.accent);
    }
}

fn draw_details(strip: &mut Strip, home: &Home) {
    const PADDING: i32 = 12;
    let theme = Theme::of(home.selected);
    let game = home.game;

    // Darken every other pixel of the carousel behind the window.
    strip.for_each_row(SCREEN, |y, left, row| {
        for (x, pixel) in (left..).zip(row) {
            if (x + y) % 2 == 0 {
                *pixel = BLACK;
            }
        }
    });

    let Point { x, y } = DETAILS.top_left;
    let Size { width, height } = DETAILS.size;
    draw_rect(strip, DETAILS, BLACK);
    draw_rect(
        strip,
        rect(x + 2, y + 2, width - 4, height - 4),
        theme.accent,
    );
    draw_rect(strip, rect(x + 4, y + 4, width - 8, height - 8), INK);
    draw_rect(strip, rect(x + 4, y + 4, width - 8, 24), theme.accent);
    let name_at = Point::new(CENTER_X, y + 9);
    text::small(strip, &game.name, name_at, Alignment::Center, INK);

    let left = x + PADDING;
    let thumbnail = Placement {
        center_x: left + 42,
        bottom: y + 98,
        scale: 128,
        brightness: 256,
        reflection_rows: 0,
    };
    let cover = home.covers.get(home.selected);
    cover::draw(strip, cover, &theme, &thumbnail);

    let facts = rect(left + 100, y + 36, width - 100 - 2 * PADDING as u32, 64);
    let mut fact = |offset: i32, label, value: &str| {
        let top_left = facts.top_left + Point::new(0, offset);
        text::small(strip, label, top_left, Alignment::Left, theme.accent);
        let value_area = Rectangle::new(
            top_left + Point::new(0, 13),
            Size::new(facts.size.width, 13),
        );
        text::paragraph(strip, value, value_area, HorizontalAlignment::Left, WHITE);
    };
    fact(0, "VERSION", &game.version);
    if let Some(author) = &game.author {
        fact(34, "AUTHOR", author);
    }

    let description = game.description.as_deref().unwrap_or("No description.");
    let description_area = rect(left, y + 112, width - 2 * PADDING as u32, 52);
    text::paragraph(
        strip,
        description,
        description_area,
        HorizontalAlignment::Left,
        rgb(0xE8E0FF),
    );

    sprites::button_hint(strip, Point::new(left, y + 167), "A", RED, "PLAY");
    sprites::button_hint(strip, Point::new(CENTER_X + 86, y + 167), "B", BLUE, "BACK");
}

fn draw_notice(strip: &mut Strip, notice: Notice, tick: u32) {
    let (theme, title, details) = match notice {
        Notice::NoCard => (
            Theme::of(0),
            "NO SD CARD",
            "Slide in a card with some games and let's play!",
        ),
        Notice::UnreadableCard => (
            Theme::of(2),
            "BAD CARD",
            "The card has to be FAT16 or FAT32.",
        ),
        Notice::NoGames => (
            Theme::of(1),
            "NO GAMES",
            "Put some games in the GAMES folder of the SD card.",
        ),
        Notice::LaunchFailed(reason) => (Theme::of(2), "LAUNCH FAILED", reason),
    };

    draw_header(strip, "");
    backdrop::draw(strip, &theme, STAGE.top_left.y, tick, true);

    let bob = [0, 1, 3, 5, 7, 9, 10, 10, 9, 7, 5, 3, 1, 0][tick as usize % 14];
    let sprite_at = NOTICE_SPRITE.top_left + Point::new(0, bob);
    match notice {
        Notice::NoCard => {
            sprites::card_slot(strip, Point::new(CENTER_X, 160));
            sprites::sd_card(strip, sprite_at, BLUE, Face::Sad);
        }
        Notice::UnreadableCard => sprites::sd_card(strip, sprite_at, RED, Face::Dead),
        Notice::NoGames => sprites::sd_card(strip, sprite_at, GREEN, Face::Neutral),
        Notice::LaunchFailed(_) => sprites::sd_card(strip, sprite_at, ORANGE, Face::Dead),
    }

    draw_panel(strip, &theme);
    draw_title(strip, title, theme.accent);
    let details_at = Point::new(CENTER_X, 205);
    text::small(strip, details, details_at, Alignment::Center, DIM);
    if tick % 14 < 10 {
        let center = PRESS_ANY_BUTTON.top_left + Point::new(CENTER_X, 0);
        text::small(strip, "PRESS ANY BUTTON", center, Alignment::Center, YELLOW);
    }
}

fn draw_launch(strip: &mut Strip, home: &Home) {
    let theme = Theme::of(home.selected);
    draw_header(strip, "");
    backdrop::draw(strip, &theme, STAGE.top_left.y, home.tick, false);
    let placement = Placement {
        center_x: CENTER_X,
        bottom: COVER_BOTTOM,
        scale: 256,
        brightness: 256,
        reflection_rows: REFLECTION_ROWS,
    };
    let cover = home.covers.get(home.selected);
    cover::draw(strip, cover, &theme, &placement);
    draw_panel(strip, &theme);
    draw_title(strip, &home.game.name, theme.accent);
}

fn draw_progress(strip: &mut Strip, stage: Stage, percent: u32) {
    const SEGMENTS: u32 = 28;
    const SEGMENT_WIDTH: u32 = 10;

    let (label, color) = match stage {
        Stage::Verifying => ("Checking the cartridge", BLUE),
        Stage::Comparing => ("Checking the console", BLUE),
        Stage::Flashing => ("Loading the game", ORANGE),
        Stage::Checking => ("Almost there", GREEN),
    };
    let Point { x, y } = PROGRESS.top_left;
    draw_rect(strip, PROGRESS, INK);
    draw_rect(strip, rect(x, y, PROGRESS.size.width, 20), WHITE);
    draw_rect(
        strip,
        rect(x + 2, y + 2, PROGRESS.size.width - 4, 16),
        BLACK,
    );

    let lit = percent.min(100) * SEGMENTS / 100;
    for i in 0..SEGMENTS {
        let color = if i < lit {
            mix(color, YELLOW, i * 160 / SEGMENTS)
        } else {
            rgb(0x2C2148)
        };
        let segment_x = x + 4 + (i * SEGMENT_WIDTH) as i32;
        let segment = rect(segment_x, y + 4, SEGMENT_WIDTH - 1, 12);
        draw_rect(strip, segment, color);
    }

    let status = format!("{label}... {percent}%");
    let center = Point::new(CENTER_X, y + 22);
    text::small(strip, &status, center, Alignment::Center, DIM);
}

/// The console's name over 70s-style stripes, with a note on the right.
fn draw_header(strip: &mut Strip, note: &str) {
    draw_rect(strip, HEADER, INK);
    text::heading(strip, "RETRO-BARA", 2, Point::new(6, 2), ORANGE);
    let note_at = Point::new(WIDTH as i32 - 6, 3);
    text::small(strip, note, note_at, Alignment::Right, WHITE);
    for (y, color) in (20..).step_by(2).zip([RED, ORANGE, YELLOW, GREEN]) {
        draw_rect(strip, rect(0, y, WIDTH, 2), color);
    }
}

fn draw_panel(strip: &mut Strip, theme: &Theme) {
    let y = PANEL.top_left.y;
    draw_rect(strip, PANEL, INK);
    draw_rect(strip, rect(0, y, WIDTH, 2), theme.accent);
    draw_rect(strip, rect(0, y + 3, WIDTH, 1), mix(theme.accent, INK, 128));
}

/// The heading of the panel, as large as fits.
fn draw_title(strip: &mut Strip, title: &str, color: impl Into<Rgb565>) {
    // Even the longest allowed name fits at the smaller scale.
    let fits = text::heading_width(title, 3) <= WIDTH - 12;
    let (scale, y) = if fits { (3, 180) } else { (2, 184) };
    let top_center = Point::new(CENTER_X, y);
    text::heading_centered(strip, title, scale, top_center, color);
}

fn byline(game: &GameMeta) -> alloc::string::String {
    match &game.author {
        Some(author) => format!("by {author}"),
        None => format!("v{}", game.version),
    }
}

const fn rect(x: i32, y: i32, width: u32, height: u32) -> Rectangle {
    Rectangle::new(Point::new(x, y), Size::new(width, height))
}

fn draw_rect(strip: &mut Strip, area: Rectangle, color: impl Into<Rgb565>) {
    let Ok(()) = strip.fill_solid(&area, color.into());
}
