#![no_std]
#![no_main]

use retro::embedded_graphics::{
    mono_font::{
        MonoTextStyle, MonoTextStyleBuilder,
        ascii::{FONT_6X10, FONT_10X20},
    },
    primitives::{PrimitiveStyleBuilder, Rectangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};
use retro::prelude::*;

const SCREEN_W: i32 = 320;
const SCREEN_H: i32 = 240;
const CELL: i32 = 10;
const HUD_H: i32 = 20;
const COLS: i32 = SCREEN_W / CELL;
const ROWS: i32 = (SCREEN_H - HUD_H) / CELL;
const CELLS: usize = (COLS * ROWS) as usize;

const START_LEN: usize = 4;
const START_INTERVAL: u32 = 6;
const MIN_INTERVAL: u32 = 2;
/// Every this many apples the snake steps one frame sooner.
const APPLES_PER_SPEEDUP: u32 = 5;

const BG: Rgb565 = Rgb565::BLACK;
const HUD_BG: Rgb565 = Rgb565::new(3, 6, 3);
const BODY: Rgb565 = Rgb565::new(4, 44, 8);
const HEAD: Rgb565 = Rgb565::new(12, 63, 12);
const FOOD: Rgb565 = Rgb565::new(31, 8, 4);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    fn delta(self) -> (i32, i32) {
        match self {
            Dir::Up => (0, -1),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
            Dir::Right => (1, 0),
        }
    }

    fn opposite(self) -> Dir {
        match self {
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Title,
    Playing,
    Paused,
    Over,
}

type Cell = (u8, u8);

struct Snake {
    state: State,
    /// Ring buffer of body cells, tail at `tail`, head at `tail + len - 1`.
    body: [Cell; CELLS],
    tail: usize,
    len: usize,
    occupied: [bool; CELLS],
    dir: Dir,
    /// Turns pressed but not yet taken, so two quick taps between steps both count.
    turns: [Dir; 2],
    turn_count: usize,
    food: Cell,
    score: u32,
    best: u32,
    timer: u32,
    won: bool,

    // What `draw` has to update.
    full_redraw: bool,
    hud_dirty: bool,
    erase: Option<Cell>,
    old_head: Option<Cell>,
    new_head: Option<Cell>,
    food_dirty: bool,
}

fn index((x, y): Cell) -> usize {
    y as usize * COLS as usize + x as usize
}

fn cell_rect((x, y): Cell) -> Rectangle {
    Rectangle::new(
        Point::new(x as i32 * CELL, HUD_H + y as i32 * CELL),
        Size::new_equal(CELL as u32 - 1),
    )
}

impl Snake {
    fn head(&self) -> Cell {
        self.body[(self.tail + self.len - 1) % CELLS]
    }

    fn reset(&mut self, ctx: &mut Context) {
        self.occupied = [false; CELLS];
        self.tail = 0;
        self.len = START_LEN;
        let y = (ROWS / 2) as u8;
        for i in 0..START_LEN {
            let cell = (4 + i as u8, y);
            self.body[i] = cell;
            self.occupied[index(cell)] = true;
        }
        self.dir = Dir::Right;
        self.turn_count = 0;
        self.score = 0;
        self.timer = 0;
        self.won = false;
        self.place_food(ctx);
    }

    /// Puts the apple on a random free cell. Returns `false` if the board is full.
    fn place_food(&mut self, ctx: &mut Context) -> bool {
        let free = CELLS - self.len;
        if free == 0 {
            return false;
        }
        let mut nth = ctx.rng().random_range(0..free);
        for (i, &taken) in self.occupied.iter().enumerate() {
            if taken {
                continue;
            }
            if nth == 0 {
                self.food = ((i % COLS as usize) as u8, (i / COLS as usize) as u8);
                self.food_dirty = true;
                return true;
            }
            nth -= 1;
        }
        false
    }

    fn queue_turns(&mut self, ctx: &Context) {
        let presses = [
            (Button::Up, Dir::Up),
            (Button::Down, Dir::Down),
            (Button::Left, Dir::Left),
            (Button::Right, Dir::Right),
        ];
        for (button, dir) in presses {
            if !ctx.pressed(button) || self.turn_count == self.turns.len() {
                continue;
            }
            let last = if self.turn_count == 0 {
                self.dir
            } else {
                self.turns[self.turn_count - 1]
            };
            if dir != last && dir != last.opposite() {
                self.turns[self.turn_count] = dir;
                self.turn_count += 1;
            }
        }
    }

    fn interval(&self) -> u32 {
        START_INTERVAL
            .saturating_sub(self.score / APPLES_PER_SPEEDUP)
            .max(MIN_INTERVAL)
    }

    fn step(&mut self, ctx: &mut Context) {
        if self.turn_count > 0 {
            self.dir = self.turns[0];
            self.turns[0] = self.turns[1];
            self.turn_count -= 1;
        }

        let head = self.head();
        let (dx, dy) = self.dir.delta();
        let (nx, ny) = (head.0 as i32 + dx, head.1 as i32 + dy);
        if !(0..COLS).contains(&nx) || !(0..ROWS).contains(&ny) {
            self.game_over(ctx);
            return;
        }
        let next = (nx as u8, ny as u8);
        let grows = next == self.food;

        // Free the tail first: moving into the cell it just left is allowed.
        if !grows {
            let tail = self.body[self.tail];
            self.occupied[index(tail)] = false;
            self.tail = (self.tail + 1) % CELLS;
            self.len -= 1;
            self.erase = Some(tail);
        }
        if self.occupied[index(next)] {
            self.game_over(ctx);
            return;
        }

        self.body[(self.tail + self.len) % CELLS] = next;
        self.len += 1;
        self.occupied[index(next)] = true;
        self.old_head = Some(head);
        self.new_head = Some(next);

        if grows {
            self.score += 1;
            self.hud_dirty = true;
            if !self.place_food(ctx) {
                self.won = true;
                self.game_over(ctx);
            }
        }
    }

    fn game_over(&mut self, ctx: &Context) {
        if self.score > self.best {
            self.best = self.score;
            if let Err(e) = ctx.saves().write(BEST_FILE, &self.best.to_le_bytes()) {
                warn!("saving the best score: {e}");
            }
        }
        self.state = State::Over;
        self.hud_dirty = true;
    }

    fn draw_hud(&self, gfx: &mut Gfx) {
        let style = MonoTextStyleBuilder::new()
            .font(&FONT_10X20)
            .text_color(Rgb565::WHITE)
            .background_color(HUD_BG)
            .build();
        gfx.fill_solid(
            &Rectangle::new(Point::zero(), Size::new(SCREEN_W as u32, HUD_H as u32)),
            HUD_BG,
        )
        .ok();

        let mut left = StrBuf::<24>::new();
        write!(left, "SCORE {}", self.score).ok();
        Text::with_baseline(left.as_str(), Point::new(6, 0), style, Baseline::Top)
            .draw(gfx)
            .ok();

        let mut right = StrBuf::<24>::new();
        match self.state {
            State::Paused => write!(right, "PAUSED"),
            _ => write!(right, "BEST {}", self.best),
        }
        .ok();
        let align = TextStyleBuilder::new()
            .alignment(Alignment::Right)
            .baseline(Baseline::Top)
            .build();
        Text::with_text_style(right.as_str(), Point::new(SCREEN_W - 6, 0), style, align)
            .draw(gfx)
            .ok();
    }

    fn draw_board(&self, gfx: &mut Gfx) {
        gfx.fill_solid(
            &Rectangle::new(
                Point::new(0, HUD_H),
                Size::new(SCREEN_W as u32, (SCREEN_H - HUD_H) as u32),
            ),
            BG,
        )
        .ok();
        for i in 0..self.len {
            let cell = self.body[(self.tail + i) % CELLS];
            let color = if i == self.len - 1 { HEAD } else { BODY };
            gfx.fill_solid(&cell_rect(cell), color).ok();
        }
        gfx.fill_solid(&cell_rect(self.food), FOOD).ok();
    }

    fn draw_title(&self, gfx: &mut Gfx) {
        gfx.clear(BG).ok();
        let big = MonoTextStyle::new(&FONT_10X20, HEAD);
        let small = MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE);
        centered(gfx, "S N A K E", 90, big);
        centered(gfx, "D-pad to steer, Start to pause", 130, small);
        centered(gfx, "Press A to start", 160, small);
    }

    fn draw_game_over(&self, gfx: &mut Gfx) {
        let panel = Rectangle::with_center(Point::new(SCREEN_W / 2, 130), Size::new(200, 90));
        panel
            .into_styled(
                PrimitiveStyleBuilder::new()
                    .fill_color(BG)
                    .stroke_color(HEAD)
                    .stroke_width(2)
                    .build(),
            )
            .draw(gfx)
            .ok();
        let big = MonoTextStyle::new(&FONT_10X20, if self.won { HEAD } else { FOOD });
        let small = MonoTextStyle::new(&FONT_6X10, Rgb565::WHITE);
        centered(
            gfx,
            if self.won { "YOU WIN!" } else { "GAME OVER" },
            108,
            big,
        );
        let mut line = StrBuf::<24>::new();
        write!(line, "Score {}", self.score).ok();
        centered(gfx, line.as_str(), 135, small);
        centered(gfx, "A: play again", 155, small);
    }
}

fn centered(gfx: &mut Gfx, text: &str, y: i32, style: MonoTextStyle<'_, Rgb565>) {
    let align = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Middle)
        .build();
    Text::with_text_style(text, Point::new(SCREEN_W / 2, y), style, align)
        .draw(gfx)
        .ok();
}

/// Save file holding the best score, a little-endian `u32`.
const BEST_FILE: &str = "BEST.DAT";

/// 0 if there's no saved best score yet, or it can't be read.
fn load_best(ctx: &Context) -> u32 {
    let mut bytes = [0; 4];
    match ctx.saves().read_into(BEST_FILE, &mut bytes) {
        Ok(4) => u32::from_le_bytes(bytes),
        Ok(len) => {
            warn!("{BEST_FILE} is {len} bytes, not 4");
            0
        }
        Err(StorageError::NotFound) => 0,
        Err(e) => {
            warn!("loading the best score: {e}");
            0
        }
    }
}

impl Game for Snake {
    fn init(ctx: &mut Context) -> Self {
        Self {
            state: State::Title,
            body: [(0, 0); CELLS],
            tail: 0,
            len: 0,
            occupied: [false; CELLS],
            dir: Dir::Right,
            turns: [Dir::Right; 2],
            turn_count: 0,
            food: (0, 0),
            score: 0,
            best: load_best(ctx),
            timer: 0,
            won: false,
            full_redraw: true,
            hud_dirty: false,
            erase: None,
            old_head: None,
            new_head: None,
            food_dirty: false,
        }
    }

    fn update(&mut self, ctx: &mut Context) {
        match self.state {
            State::Title | State::Over => {
                if ctx.pressed(Button::A) || ctx.pressed(Button::Start) {
                    self.reset(ctx);
                    self.state = State::Playing;
                    self.full_redraw = true;
                }
            }
            State::Paused => {
                if ctx.pressed(Button::Start) {
                    self.state = State::Playing;
                    self.hud_dirty = true;
                }
            }
            State::Playing => {
                if ctx.pressed(Button::Start) {
                    self.state = State::Paused;
                    self.hud_dirty = true;
                    return;
                }
                self.queue_turns(ctx);
                self.timer += 1;
                if self.timer >= self.interval() {
                    self.timer = 0;
                    self.step(ctx);
                }
            }
        }
    }

    fn draw(&mut self, gfx: &mut Gfx) {
        if self.full_redraw {
            self.full_redraw = false;
            self.hud_dirty = false;
            self.food_dirty = false;
            self.erase = None;
            self.old_head = None;
            self.new_head = None;
            if self.state == State::Title {
                self.draw_title(gfx);
            } else {
                self.draw_hud(gfx);
                self.draw_board(gfx);
            }
            return;
        }

        if let Some(cell) = self.erase.take() {
            gfx.fill_solid(&cell_rect(cell), BG).ok();
        }
        if let Some(cell) = self.old_head.take() {
            gfx.fill_solid(&cell_rect(cell), BODY).ok();
        }
        if let Some(cell) = self.new_head.take() {
            gfx.fill_solid(&cell_rect(cell), HEAD).ok();
        }
        if self.food_dirty {
            self.food_dirty = false;
            gfx.fill_solid(&cell_rect(self.food), FOOD).ok();
        }
        if self.hud_dirty {
            self.hud_dirty = false;
            self.draw_hud(gfx);
            if self.state == State::Over {
                self.draw_game_over(gfx);
            }
        }
    }
}

retro::retro_game!(Snake);
