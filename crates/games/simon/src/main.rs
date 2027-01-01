#![no_std]
#![no_main]

use retro::embedded_graphics::{
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_6X10, FONT_10X20},
    },
    primitives::{CornerRadii, PrimitiveStyle, Rectangle, RoundedRectangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};
use retro::prelude::*;

const W: i32 = 320;
const MAX_LEN: usize = 64;

/// Frames of silence before the sequence plays back.
const LEAD_IN: u32 = 20;
const GAP: u32 = 6;
/// A pressed pad stays lit this long.
const PRESS_LIGHT: u32 = 8;
/// No press for this long (3 s) loses the game.
const INPUT_TIMEOUT: u32 = 90;
const SUCCESS_PAUSE: u32 = 25;
const FAIL_FLASHES: u32 = 3;
const FAIL_FLASH_LEN: u32 = 8;

const BG: Rgb565 = Rgb565::BLACK;
const FG: Rgb565 = Rgb565::WHITE;

struct Pad {
    button: Button,
    center: Point,
    size: Size,
    dim: Rgb565,
    lit: Rgb565,
}

const PADS: [Pad; 4] = [
    Pad {
        button: Button::Up,
        center: Point::new(160, 45),
        size: Size::new(90, 60),
        dim: Rgb565::new(0, 20, 0),
        lit: Rgb565::new(8, 63, 8),
    },
    Pad {
        button: Button::Right,
        center: Point::new(255, 120),
        size: Size::new(80, 80),
        dim: Rgb565::new(12, 0, 0),
        lit: Rgb565::new(31, 16, 8),
    },
    Pad {
        button: Button::Down,
        center: Point::new(160, 195),
        size: Size::new(90, 60),
        dim: Rgb565::new(0, 4, 12),
        lit: Rgb565::new(8, 32, 31),
    },
    Pad {
        button: Button::Left,
        center: Point::new(65, 120),
        size: Size::new(80, 80),
        dim: Rgb565::new(12, 24, 0),
        lit: Rgb565::new(31, 60, 4),
    },
];

/// The space between the pads, for the round number and messages.
fn center_area() -> Rectangle {
    Rectangle::with_center(Point::new(160, 120), Size::new(100, 76))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Title,
    /// Playing back the sequence: step `idx`, lit or in the gap after it.
    Showing {
        idx: usize,
        timer: u32,
        lit: bool,
    },
    /// Waiting for the player to repeat step `idx`.
    Input {
        idx: usize,
        idle: u32,
    },
    Success(u32),
    Fail(u32),
    Over,
}

struct Simon {
    state: State,
    seq: [u8; MAX_LEN],
    len: usize,
    best: usize,
    failed: bool,
    /// The pad lit by the player's last press, and for how much longer.
    press: Option<(usize, u32)>,

    lit: [bool; 4],
    drawn: [bool; 4],
    full_redraw: bool,
    center_dirty: bool,
}

impl Simon {
    fn on_frames(&self) -> u32 {
        18u32.saturating_sub(self.len as u32 / 2).max(8)
    }

    fn score(&self) -> usize {
        // Rounds fully repeated.
        if self.won() {
            MAX_LEN
        } else {
            self.len.saturating_sub(1)
        }
    }

    fn won(&self) -> bool {
        self.len == MAX_LEN && !self.failed
    }

    fn start_game(&mut self, ctx: &mut Context) {
        self.len = 0;
        self.failed = false;
        self.next_round(ctx);
        self.full_redraw = true;
    }

    fn next_round(&mut self, ctx: &mut Context) {
        self.seq[self.len] = ctx.rng().random_range(0..4);
        self.len += 1;
        self.center_dirty = true;
        self.state = State::Showing {
            idx: 0,
            timer: LEAD_IN,
            lit: false,
        };
    }

    fn fail(&mut self) {
        self.failed = true;
        self.press = None;
        self.state = State::Fail(FAIL_FLASHES * FAIL_FLASH_LEN * 2);
    }

    fn finish(&mut self) {
        self.best = self.best.max(self.score());
        self.state = State::Over;
        self.center_dirty = true;
    }

    fn update_showing(&mut self, idx: usize, timer: u32, lit: bool) {
        if timer > 0 {
            self.state = State::Showing {
                idx,
                timer: timer - 1,
                lit,
            };
            return;
        }
        self.state = if lit {
            if idx + 1 == self.len {
                State::Input { idx: 0, idle: 0 }
            } else {
                State::Showing {
                    idx: idx + 1,
                    timer: GAP,
                    lit: false,
                }
            }
        } else {
            State::Showing {
                idx,
                timer: self.on_frames(),
                lit: true,
            }
        };
    }

    fn update_input(&mut self, ctx: &mut Context, idx: usize, idle: u32) {
        let pressed = PADS.iter().position(|pad| ctx.pressed(pad.button));
        let Some(pad) = pressed else {
            if idle >= INPUT_TIMEOUT {
                self.fail();
            } else {
                self.state = State::Input {
                    idx,
                    idle: idle + 1,
                };
            }
            return;
        };

        self.press = Some((pad, PRESS_LIGHT));
        if pad as u8 != self.seq[idx] {
            self.fail();
        } else if idx + 1 < self.len {
            self.state = State::Input {
                idx: idx + 1,
                idle: 0,
            };
        } else if self.len == MAX_LEN {
            self.finish();
        } else {
            self.state = State::Success(SUCCESS_PAUSE);
        }
    }

    /// Which pads should be lit right now.
    fn wanted_lit(&self) -> [bool; 4] {
        let mut lit = [false; 4];
        match self.state {
            State::Showing { idx, lit: true, .. } => lit[self.seq[idx] as usize] = true,
            // Flash every pad, the first half of each period lit.
            State::Fail(t) if (t / FAIL_FLASH_LEN) % 2 == 1 => lit = [true; 4],
            _ => {}
        }
        if let Some((pad, _)) = self.press {
            lit[pad] = true;
        }
        lit
    }

    fn draw_pad(&self, gfx: &mut Gfx, i: usize, lit: bool) {
        let pad = &PADS[i];
        let color = if lit { pad.lit } else { pad.dim };
        RoundedRectangle::new(
            Rectangle::with_center(pad.center, pad.size),
            CornerRadii::new(Size::new_equal(12)),
        )
        .into_styled(PrimitiveStyle::with_fill(color))
        .draw(gfx)
        .ok();
    }

    fn draw_center(&self, gfx: &mut Gfx) {
        gfx.fill_solid(&center_area(), BG).ok();
        let big = MonoTextStyle::new(&FONT_10X20, FG);
        let small = MonoTextStyle::new(&FONT_6X10, FG);
        let mut s = StrBuf::<24>::new();
        match self.state {
            State::Title => {
                centered(gfx, "SIMON", 108, big);
                centered(gfx, "A: start", 132, small);
            }
            State::Over => {
                let title = if self.won() { "YOU WIN" } else { "GAME OVER" };
                centered(
                    gfx,
                    title,
                    100,
                    MonoTextStyle::new(&FONT_10X20, PADS[1].lit),
                );
                write!(s, "Score {}", self.score()).ok();
                centered(gfx, s.as_str(), 122, small);
                centered(gfx, "A: again", 140, small);
            }
            _ => {
                write!(s, "{}", self.len).ok();
                centered(gfx, s.as_str(), 115, big);
                centered(gfx, "ROUND", 135, small);
            }
        }
    }

    fn draw_best(&self, gfx: &mut Gfx) {
        let mut s = StrBuf::<16>::new();
        write!(s, "BEST {}", self.best).ok();
        let style = MonoTextStyle::new(&FONT_6X10, FG);
        Text::with_baseline(s.as_str(), Point::new(6, 6), style, Baseline::Top)
            .draw(gfx)
            .ok();
    }
}

fn centered(gfx: &mut Gfx, text: &str, y: i32, style: MonoTextStyle<'_, Rgb565>) {
    let align = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Middle)
        .build();
    Text::with_text_style(text, Point::new(W / 2, y), style, align)
        .draw(gfx)
        .ok();
}

impl Game for Simon {
    fn init(_ctx: &mut Context) -> Self {
        Self {
            state: State::Title,
            seq: [0; MAX_LEN],
            len: 0,
            best: 0,
            failed: false,
            press: None,
            lit: [false; 4],
            drawn: [false; 4],
            full_redraw: true,
            center_dirty: false,
        }
    }

    fn update(&mut self, ctx: &mut Context) {
        if let Some((pad, t)) = self.press {
            self.press = (t > 1).then_some((pad, t - 1));
        }

        match self.state {
            State::Title | State::Over => {
                if ctx.pressed(Button::A) || ctx.pressed(Button::Start) {
                    self.start_game(ctx);
                }
            }
            State::Showing { idx, timer, lit } => self.update_showing(idx, timer, lit),
            State::Input { idx, idle } => self.update_input(ctx, idx, idle),
            State::Success(0) => self.next_round(ctx),
            State::Success(t) => self.state = State::Success(t - 1),
            State::Fail(0) => self.finish(),
            State::Fail(t) => self.state = State::Fail(t - 1),
        }

        self.lit = self.wanted_lit();
    }

    fn draw(&mut self, gfx: &mut Gfx) {
        if self.full_redraw {
            self.full_redraw = false;
            self.center_dirty = false;
            gfx.clear(BG).ok();
            for i in 0..PADS.len() {
                self.draw_pad(gfx, i, self.lit[i]);
            }
            self.drawn = self.lit;
            self.draw_center(gfx);
            self.draw_best(gfx);
            return;
        }

        for i in 0..PADS.len() {
            if self.lit[i] != self.drawn[i] {
                self.draw_pad(gfx, i, self.lit[i]);
            }
        }
        self.drawn = self.lit;

        if self.center_dirty {
            self.center_dirty = false;
            self.draw_center(gfx);
            self.draw_best(gfx);
        }
    }
}

retro::retro_game!(Simon);
