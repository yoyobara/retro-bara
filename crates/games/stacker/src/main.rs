#![no_std]
#![no_main]

use retro::embedded_graphics::{
    mono_font::{
        MonoFont, MonoTextStyle, MonoTextStyleBuilder,
        ascii::{FONT_6X10, FONT_10X20},
    },
    primitives::Rectangle,
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};
use retro::prelude::*;

const SCREEN_W: i32 = 320;
const SCREEN_H: i32 = 240;

/// Board size. The top `HIDDEN` rows are off-screen, where pieces spawn.
const W: usize = 10;
const H: usize = 22;
const HIDDEN: usize = 2;
const VISIBLE: usize = H - HIDDEN;

const CELL: i32 = 11;
const BOARD_W: i32 = W as i32 * CELL;
const BOARD_H: i32 = VISIBLE as i32 * CELL;
const BX: i32 = (SCREEN_W - BOARD_W) / 2;
const BY: i32 = (SCREEN_H - BOARD_H) / 2;

const LEFT_X: i32 = 8;
const RIGHT_X: i32 = BX + BOARD_W + 9;
const PANEL_W: i32 = 88;
const MINI: i32 = 8;

/// Frames before a held Left/Right starts repeating, then frames between repeats.
const DAS: u32 = 7;
const ARR: u32 = 2;
/// Frames a grounded piece waits before locking, and how often moving it resets that wait.
const LOCK_DELAY: u32 = 15;
const MAX_LOCK_RESETS: u32 = 15;
const CLEAR_FRAMES: u32 = 9;
const LINES_PER_LEVEL: u32 = 10;
/// Frames per row of gravity, by level (1-based); the last entry repeats.
const GRAVITY: [u32; 16] = [30, 25, 21, 18, 15, 12, 10, 8, 6, 5, 4, 3, 3, 2, 2, 1];
const LINE_POINTS: [u32; 5] = [0, 100, 300, 500, 800];

const BG: Rgb565 = Rgb565::BLACK;
const EMPTY: Rgb565 = Rgb565::new(2, 4, 3);
const FRAME: Rgb565 = Rgb565::new(10, 22, 14);
const LABEL: Rgb565 = Rgb565::new(24, 50, 26);
const ACCENT: Rgb565 = Rgb565::new(22, 10, 28);

/// Cell values on the board and in the view. 1..=7 are piece kinds.
const NONE: u8 = 0;
const GHOST: u8 = 8;
const FLASH: u8 = 9;
/// Never a real value, so a cell marked with it always gets redrawn.
const STALE: u8 = 0xFF;
/// `shown_hold` when nothing is held.
const NONE_KIND: u8 = 0xFE;

const KINDS: usize = 7;

/// Piece shapes in their spawn rotation: box size and four cells.
const SHAPES: [(i8, [(i8, i8); 4]); KINDS] = [
    (4, [(0, 1), (1, 1), (2, 1), (3, 1)]), // I
    (2, [(0, 0), (1, 0), (0, 1), (1, 1)]), // O
    (3, [(1, 0), (0, 1), (1, 1), (2, 1)]), // T
    (3, [(1, 0), (2, 0), (0, 1), (1, 1)]), // S
    (3, [(0, 0), (1, 0), (1, 1), (2, 1)]), // Z
    (3, [(0, 0), (0, 1), (1, 1), (2, 1)]), // J
    (3, [(2, 0), (0, 1), (1, 1), (2, 1)]), // L
];

/// Offsets tried, in order, when a rotation doesn't fit where it is.
const KICKS: [(i8, i8); 6] = [(0, 0), (-1, 0), (1, 0), (0, -1), (-2, 0), (2, 0)];

fn color(kind: u8) -> Rgb565 {
    match kind {
        1 => Rgb565::new(6, 50, 28),
        2 => Rgb565::new(30, 52, 6),
        3 => Rgb565::new(21, 18, 28),
        4 => Rgb565::new(8, 50, 10),
        5 => Rgb565::new(29, 14, 6),
        6 => Rgb565::new(6, 22, 29),
        7 => Rgb565::new(30, 34, 4),
        _ => Rgb565::WHITE,
    }
}

fn shade(c: Rgb565, delta: i16) -> Rgb565 {
    let adj = |v: u8, max: i16, d: i16| (v as i16 + d).clamp(0, max) as u8;
    Rgb565::new(
        adj(c.r(), 31, delta / 2),
        adj(c.g(), 63, delta),
        adj(c.b(), 31, delta / 2),
    )
}

/// The four cells of `kind` (0-based) after `rot` clockwise quarter turns.
fn cells(kind: u8, rot: u8) -> [(i8, i8); 4] {
    let (n, mut out) = SHAPES[kind as usize];
    for _ in 0..rot % 4 {
        for c in out.iter_mut() {
            *c = (n - 1 - c.1, c.0);
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Piece {
    /// 0-based index into `SHAPES`.
    kind: u8,
    rot: u8,
    x: i8,
    y: i8,
}

impl Piece {
    fn spawn(kind: u8) -> Self {
        let n = SHAPES[kind as usize].0;
        Self {
            kind,
            rot: 0,
            x: (W as i8 - n) / 2,
            y: 0,
        }
    }

    fn blocks(&self) -> impl Iterator<Item = (i8, i8)> {
        let (x, y) = (self.x, self.y);
        cells(self.kind, self.rot)
            .into_iter()
            .map(move |(cx, cy)| (x + cx, y + cy))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Title,
    Playing,
    Clearing,
    Paused,
    Over,
}

struct Stacker {
    state: State,
    board: [[u8; W]; H],
    piece: Piece,
    hold: Option<u8>,
    hold_used: bool,
    next: [u8; 3],
    bag: [u8; KINDS],
    bag_pos: usize,

    score: u32,
    best: u32,
    lines: u32,

    gravity_timer: u32,
    lock_timer: u32,
    lock_resets: u32,
    shift_timer: u32,
    clear_rows: [bool; H],
    clear_timer: u32,

    // What `draw` has to update.
    full_redraw: bool,
    overlay_dirty: bool,
    /// What each visible cell currently shows on screen.
    shown: [[u8; W]; VISIBLE],
    /// What the side panels currently show, so only changes get redrawn.
    shown_stats: [u32; 4],
    shown_hold: u8,
    shown_next: [u8; 3],
    /// Where the pause or game-over panel was drawn, to wipe when it goes away.
    overlay: Option<Rectangle>,
}

impl Stacker {
    fn level(&self) -> u32 {
        1 + self.lines / LINES_PER_LEVEL
    }

    fn gravity(&self) -> u32 {
        let i = (self.level() as usize - 1).min(GRAVITY.len() - 1);
        GRAVITY[i]
    }

    fn reset(&mut self, ctx: &Context) {
        self.board = [[NONE; W]; H];
        self.hold = None;
        self.hold_used = false;
        self.bag_pos = KINDS;
        for i in 0..self.next.len() {
            self.next[i] = self.pull(ctx);
        }
        self.score = 0;
        self.lines = 0;
        self.clear_rows = [false; H];
        let kind = self.take_next(ctx);
        self.spawn(kind);
    }

    /// The next kind from a shuffled bag of all seven, so droughts stay short.
    fn pull(&mut self, ctx: &Context) -> u8 {
        if self.bag_pos == KINDS {
            for (i, k) in self.bag.iter_mut().enumerate() {
                *k = i as u8;
            }
            for i in (1..KINDS).rev() {
                let j = ctx.random_range(i as u32 + 1) as usize;
                self.bag.swap(i, j);
            }
            self.bag_pos = 0;
        }
        self.bag_pos += 1;
        self.bag[self.bag_pos - 1]
    }

    fn take_next(&mut self, ctx: &Context) -> u8 {
        let kind = self.next[0];
        self.next.copy_within(1.., 0);
        let last = self.next.len() - 1;
        self.next[last] = self.pull(ctx);
        kind
    }

    fn spawn(&mut self, kind: u8) {
        self.piece = Piece::spawn(kind);
        self.gravity_timer = 0;
        self.lock_timer = 0;
        self.lock_resets = 0;
        if !self.fits(&self.piece) {
            self.game_over();
        }
    }

    fn fits(&self, p: &Piece) -> bool {
        p.blocks().all(|(x, y)| {
            (0..W as i8).contains(&x)
                && (0..H as i8).contains(&y)
                && self.board[y as usize][x as usize] == NONE
        })
    }

    fn grounded(&self) -> bool {
        let mut below = self.piece;
        below.y += 1;
        !self.fits(&below)
    }

    /// Moves the piece if it fits there. Moving a grounded piece buys it more time.
    fn try_move(&mut self, dx: i8, dy: i8) -> bool {
        let mut moved = self.piece;
        moved.x += dx;
        moved.y += dy;
        if !self.fits(&moved) {
            return false;
        }
        self.piece = moved;
        self.after_shift();
        true
    }

    fn try_rotate(&mut self, turns: u8) {
        for (dx, dy) in KICKS {
            let mut turned = self.piece;
            turned.rot = (turned.rot + turns) % 4;
            turned.x += dx;
            turned.y += dy;
            if self.fits(&turned) {
                self.piece = turned;
                self.after_shift();
                return;
            }
        }
    }

    fn after_shift(&mut self) {
        if self.lock_timer > 0 && self.lock_resets < MAX_LOCK_RESETS {
            self.lock_timer = 0;
            self.lock_resets += 1;
        }
    }

    fn hard_drop(&mut self, ctx: &Context) {
        let mut rows = 0;
        while self.try_move(0, 1) {
            rows += 1;
        }
        self.score += 2 * rows;
        self.lock(ctx);
    }

    fn ghost_y(&self) -> i8 {
        let mut p = self.piece;
        while {
            p.y += 1;
            self.fits(&p)
        } {}
        p.y - 1
    }

    fn hold(&mut self, ctx: &Context) {
        if self.hold_used {
            return;
        }
        let current = self.piece.kind;
        let kind = match self.hold.replace(current) {
            Some(kind) => kind,
            None => self.take_next(ctx),
        };
        self.hold_used = true;
        self.spawn(kind);
    }

    fn lock(&mut self, ctx: &Context) {
        let mut above = true;
        for (x, y) in self.piece.blocks() {
            self.board[y as usize][x as usize] = self.piece.kind + 1;
            above &= (y as usize) < HIDDEN;
        }
        self.hold_used = false;
        if above {
            self.game_over();
            return;
        }

        let mut cleared = 0;
        for y in 0..H {
            self.clear_rows[y] = self.board[y].iter().all(|&c| c != NONE);
            cleared += self.clear_rows[y] as usize;
        }
        if cleared > 0 {
            self.score += LINE_POINTS[cleared] * self.level();
            self.lines += cleared as u32;
            self.state = State::Clearing;
            self.clear_timer = 0;
        } else {
            let kind = self.take_next(ctx);
            self.spawn(kind);
        }
    }

    fn collapse(&mut self) {
        let mut dst = H;
        for src in (0..H).rev() {
            if !self.clear_rows[src] {
                dst -= 1;
                self.board[dst] = self.board[src];
            }
        }
        for row in &mut self.board[..dst] {
            *row = [NONE; W];
        }
        self.clear_rows = [false; H];
    }

    fn game_over(&mut self) {
        self.best = self.best.max(self.score);
        self.state = State::Over;
        self.overlay_dirty = true;
    }

    fn play(&mut self, ctx: &Context) {
        if ctx.pressed(Button::Start) {
            self.state = State::Paused;
            self.overlay_dirty = true;
            return;
        }
        if ctx.pressed(Button::Select) {
            self.hold(ctx);
            if self.state != State::Playing {
                return;
            }
        }
        if ctx.pressed(Button::A) {
            self.try_rotate(1);
        }
        if ctx.pressed(Button::B) {
            self.try_rotate(3);
        }

        let dir = match (ctx.held(Button::Left), ctx.held(Button::Right)) {
            (true, false) => -1,
            (false, true) => 1,
            _ => 0,
        };
        if ctx.pressed(Button::Left) || ctx.pressed(Button::Right) {
            self.shift_timer = 0;
            self.try_move(dir, 0);
        } else if dir != 0 {
            self.shift_timer += 1;
            if self.shift_timer >= DAS && (self.shift_timer - DAS).is_multiple_of(ARR) {
                self.try_move(dir, 0);
            }
        }

        if ctx.pressed(Button::Up) {
            self.hard_drop(ctx);
            return;
        }

        self.gravity_timer += 1;
        let soft = ctx.held(Button::Down);
        if soft || self.gravity_timer >= self.gravity() {
            self.gravity_timer = 0;
            if self.try_move(0, 1) && soft {
                self.score += 1;
            }
        }

        if self.grounded() {
            self.lock_timer += 1;
            if self.lock_timer >= LOCK_DELAY {
                self.lock(ctx);
            }
        } else {
            self.lock_timer = 0;
        }
    }

    /// What a visible cell should show now.
    fn view(&self, vx: usize, vy: usize) -> u8 {
        let y = vy + HIDDEN;
        if self.clear_rows[y] && (self.clear_timer / 3).is_multiple_of(2) {
            return FLASH;
        }
        let cell = self.board[y][vx];
        if self.state != State::Playing && self.state != State::Paused {
            return cell;
        }
        let at = (vx as i8, y as i8);
        if self.piece.blocks().any(|b| b == at) {
            return self.piece.kind + 1;
        }
        if cell == NONE {
            let mut ghost = self.piece;
            ghost.y = self.ghost_y();
            if ghost.blocks().any(|b| b == at) {
                return GHOST + self.piece.kind;
            }
        }
        cell
    }

    fn draw_cell(&self, gfx: &mut Gfx, vx: usize, vy: usize, value: u8) {
        let x = BX + vx as i32 * CELL;
        let y = BY + vy as i32 * CELL;
        let s = CELL - 1;
        let rect = |x, y, w, h| Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32));
        match value {
            NONE => {
                gfx.fill_solid(&rect(x, y, s, s), EMPTY).ok();
            }
            FLASH => {
                gfx.fill_solid(&rect(x, y, s, s), Rgb565::WHITE).ok();
            }
            v if v >= GHOST => {
                let c = shade(color(v - GHOST + 1), -24);
                gfx.fill_solid(&rect(x + 1, y + 1, s - 2, s - 2), EMPTY)
                    .ok();
                gfx.fill_solid(&rect(x, y, s, 1), c).ok();
                gfx.fill_solid(&rect(x, y + s - 1, s, 1), c).ok();
                gfx.fill_solid(&rect(x, y + 1, 1, s - 2), c).ok();
                gfx.fill_solid(&rect(x + s - 1, y + 1, 1, s - 2), c).ok();
            }
            v => {
                let c = color(v);
                gfx.fill_solid(&rect(x, y, s, s), c).ok();
                gfx.fill_solid(&rect(x, y, s, 1), shade(c, 20)).ok();
                gfx.fill_solid(&rect(x, y + 1, 1, s - 1), shade(c, 20)).ok();
                gfx.fill_solid(&rect(x + 1, y + s - 1, s - 1, 1), shade(c, -20))
                    .ok();
                gfx.fill_solid(&rect(x + s - 1, y + 1, 1, s - 2), shade(c, -20))
                    .ok();
            }
        }
    }

    fn draw_board(&mut self, gfx: &mut Gfx) {
        // The pause or game-over panel also covered the gaps between cells, which cells
        // don't repaint: clear it away first.
        if let Some(panel) = self.overlay.take() {
            gfx.fill_solid(&panel, BG).ok();
            self.shown = [[STALE; W]; VISIBLE];
        }
        for vy in 0..VISIBLE {
            for vx in 0..W {
                let v = self.view(vx, vy);
                if self.shown[vy][vx] != v {
                    self.shown[vy][vx] = v;
                    self.draw_cell(gfx, vx, vy, v);
                }
            }
        }
    }

    fn draw_frame(gfx: &mut Gfx) {
        let (l, t) = (BX - 3, BY - 3);
        let (r, b) = (BX + BOARD_W, BY + BOARD_H);
        let strips = [
            (l, t, r + 2 - l, 2),
            (l, b, r + 2 - l, 2),
            (l, t, 2, b + 2 - t),
            (r, t, 2, b + 2 - t),
        ];
        for (x, y, w, h) in strips {
            gfx.fill_solid(
                &Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32)),
                FRAME,
            )
            .ok();
        }
    }

    /// Fills `area` with `kind` (0-based) in small cells, centred, or with nothing.
    /// Sent as one block of pixels, so the old piece never flickers away first.
    fn draw_preview(gfx: &mut Gfx, area: Rectangle, kind: Option<u8>) {
        let mut grid = [[false; 4]; 4];
        let mut size = (0, 0);
        let c = kind.map_or(BG, |k| color(k + 1));
        if let Some(kind) = kind {
            let blocks = cells(kind, 0);
            let min_x = blocks.iter().map(|b| b.0).min().unwrap_or(0);
            let min_y = blocks.iter().map(|b| b.1).min().unwrap_or(0);
            for (x, y) in blocks {
                let (x, y) = ((x - min_x) as usize, (y - min_y) as usize);
                grid[y][x] = true;
                size = (size.0.max(x as i32 + 1), size.1.max(y as i32 + 1));
            }
        }
        let origin = area.center() - Point::new(size.0 * MINI / 2, size.1 * MINI / 2);
        let light = shade(c, 20);
        let colors = area.points().map(|p| {
            let rel = p - origin;
            if rel.x < 0 || rel.y < 0 || rel.x >= size.0 * MINI || rel.y >= size.1 * MINI {
                return BG;
            }
            let (ix, iy) = (rel.x % MINI, rel.y % MINI);
            if ix == MINI - 1
                || iy == MINI - 1
                || !grid[(rel.y / MINI) as usize][(rel.x / MINI) as usize]
            {
                BG
            } else if iy == 0 {
                light
            } else {
                c
            }
        });
        gfx.fill_contiguous(&area, colors).ok();
    }

    /// A one-pixel outlined box.
    fn draw_box(gfx: &mut Gfx, x: i32, y: i32, h: i32) {
        let outer = Rectangle::new(Point::new(x, y), Size::new(PANEL_W as u32, h as u32));
        gfx.fill_solid(&outer, FRAME).ok();
        gfx.fill_solid(&outer.offset(-1), BG).ok();
    }

    fn hold_area() -> Rectangle {
        Rectangle::new(
            Point::new(LEFT_X + 1, 21),
            Size::new(PANEL_W as u32 - 2, 38),
        )
    }

    fn next_area(i: usize) -> Rectangle {
        Rectangle::new(
            Point::new(RIGHT_X + 1, 21 + 34 * i as i32),
            Size::new(PANEL_W as u32 - 2, 34),
        )
    }

    /// Positions of the score, best, level and lines values.
    const STATS: [(i32, i32, &'static str); 4] = [
        (LEFT_X, 76, "SCORE"),
        (LEFT_X, 116, "BEST"),
        (RIGHT_X, 140, "LEVEL"),
        (RIGHT_X, 180, "LINES"),
    ];

    /// The parts of the side panels that never change.
    fn draw_panel_frames(gfx: &mut Gfx) {
        let label = opaque(&FONT_6X10, LABEL);
        Text::with_baseline("HOLD", Point::new(LEFT_X, 8), label, Baseline::Top)
            .draw(gfx)
            .ok();
        Self::draw_box(gfx, LEFT_X, 20, 40);
        Text::with_baseline("NEXT", Point::new(RIGHT_X, 8), label, Baseline::Top)
            .draw(gfx)
            .ok();
        Self::draw_box(gfx, RIGHT_X, 20, 108);
        for (x, y, name) in Self::STATS {
            Text::with_baseline(name, Point::new(x, y), label, Baseline::Top)
                .draw(gfx)
                .ok();
        }
    }

    /// Redraws whatever in the side panels changed since it was last drawn.
    fn draw_panels(&mut self, gfx: &mut Gfx) {
        let hold = self.hold.unwrap_or(NONE_KIND);
        if self.shown_hold != hold {
            self.shown_hold = hold;
            Self::draw_preview(gfx, Self::hold_area(), self.hold);
        }
        for i in 0..self.next.len() {
            if self.shown_next[i] != self.next[i] {
                self.shown_next[i] = self.next[i];
                Self::draw_preview(gfx, Self::next_area(i), Some(self.next[i]));
            }
        }

        let stats = [
            self.score,
            self.best.max(self.score),
            self.level(),
            self.lines,
        ];
        let style = opaque(&FONT_10X20, Rgb565::WHITE);
        for (i, (x, y, _)) in Self::STATS.into_iter().enumerate() {
            if self.shown_stats[i] == stats[i] {
                continue;
            }
            self.shown_stats[i] = stats[i];
            // Padded, so the new number covers all of the old one.
            let mut s = StrBuf::<12>::new();
            write!(s, "{:<8}", stats[i]).ok();
            Text::with_baseline(s.as_str(), Point::new(x, y + 12), style, Baseline::Top)
                .draw(gfx)
                .ok();
        }
    }

    fn draw_help(gfx: &mut Gfx) {
        let style = opaque(&FONT_6X10, LABEL);
        let lines = [
            "A/B   rotate",
            "UP    drop",
            "DOWN  soft",
            "SEL   hold",
            "START pause",
        ];
        for (i, line) in lines.iter().enumerate() {
            Text::with_baseline(
                line,
                Point::new(LEFT_X, 168 + 12 * i as i32),
                style,
                Baseline::Top,
            )
            .draw(gfx)
            .ok();
        }
    }

    fn draw_overlay(&mut self, gfx: &mut Gfx) {
        let center = Point::new(BX + BOARD_W / 2, BY + BOARD_H / 2);
        let panel = Rectangle::with_center(center, Size::new(BOARD_W as u32 - 6, 70));
        gfx.fill_solid(&panel, ACCENT).ok();
        gfx.fill_solid(&panel.offset(-2), BG).ok();
        let (title, hint) = match self.state {
            State::Paused => ("PAUSED", "START: resume"),
            _ => ("GAME OVER", "A: play again"),
        };
        centered(
            gfx,
            title,
            center.x,
            center.y - 12,
            opaque(&FONT_10X20, Rgb565::WHITE),
        );
        centered(
            gfx,
            hint,
            center.x,
            center.y + 16,
            opaque(&FONT_6X10, LABEL),
        );
        self.overlay = Some(panel);
    }

    fn draw_title(&self, gfx: &mut Gfx) {
        gfx.clear(BG).ok();
        let word = "STACKER";
        let step = 32;
        let left = SCREEN_W / 2 - step * (word.len() as i32 - 1) / 2;
        for (i, ch) in word.chars().enumerate() {
            let x = left + step * i as i32;
            let c = color(1 + (i % KINDS) as u8);
            let inner = shade(c, -30);
            let tile = Rectangle::with_center(Point::new(x, 80), Size::new_equal(28));
            gfx.fill_solid(&tile, c).ok();
            gfx.fill_solid(&tile.offset(-3), inner).ok();
            let mut s = StrBuf::<4>::new();
            s.write_char(ch).ok();
            let style = MonoTextStyleBuilder::new()
                .font(&FONT_10X20)
                .text_color(Rgb565::WHITE)
                .background_color(inner)
                .build();
            centered(gfx, s.as_str(), x, 80, style);
        }
        let white = opaque(&FONT_6X10, Rgb565::WHITE);
        let label = opaque(&FONT_6X10, LABEL);
        centered(gfx, "Fill rows to clear them.", SCREEN_W / 2, 124, white);
        centered(
            gfx,
            "D-pad   move      UP     drop",
            SCREEN_W / 2,
            148,
            label,
        );
        centered(
            gfx,
            "A/B     rotate    DOWN   soft",
            SCREEN_W / 2,
            162,
            label,
        );
        centered(
            gfx,
            "SELECT  hold      START  pause",
            SCREEN_W / 2,
            176,
            label,
        );
        centered(
            gfx,
            "Press A to start",
            SCREEN_W / 2,
            206,
            opaque(&FONT_10X20, Rgb565::WHITE),
        );
    }
}

/// Text with a solid background. The screen takes each glyph as one block of pixels
/// instead of one pixel at a time, which is far quicker and doesn't flicker.
fn opaque(font: &'static MonoFont<'static>, color: Rgb565) -> MonoTextStyle<'static, Rgb565> {
    MonoTextStyleBuilder::new()
        .font(font)
        .text_color(color)
        .background_color(BG)
        .build()
}

fn centered(gfx: &mut Gfx, text: &str, x: i32, y: i32, style: MonoTextStyle<'_, Rgb565>) {
    let align = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Middle)
        .build();
    Text::with_text_style(text, Point::new(x, y), style, align)
        .draw(gfx)
        .ok();
}

impl Game for Stacker {
    fn init(_ctx: &mut Context) -> Self {
        Self {
            state: State::Title,
            board: [[NONE; W]; H],
            piece: Piece::spawn(0),
            hold: None,
            hold_used: false,
            next: [0; 3],
            bag: [0; KINDS],
            bag_pos: KINDS,
            score: 0,
            best: 0,
            lines: 0,
            gravity_timer: 0,
            lock_timer: 0,
            lock_resets: 0,
            shift_timer: 0,
            clear_rows: [false; H],
            clear_timer: 0,
            full_redraw: true,
            overlay_dirty: false,
            shown: [[STALE; W]; VISIBLE],
            shown_stats: [u32::MAX; 4],
            shown_hold: STALE,
            shown_next: [STALE; 3],
            overlay: None,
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
                }
            }
            State::Playing => self.play(ctx),
            State::Clearing => {
                self.clear_timer += 1;
                if self.clear_timer >= CLEAR_FRAMES {
                    self.collapse();
                    self.state = State::Playing;
                    let kind = self.take_next(ctx);
                    self.spawn(kind);
                }
            }
        }
    }

    fn draw(&mut self, gfx: &mut Gfx) {
        if self.full_redraw {
            self.full_redraw = false;
            self.overlay_dirty = false;
            self.overlay = None;
            self.shown = [[STALE; W]; VISIBLE];
            self.shown_stats = [u32::MAX; 4];
            self.shown_hold = STALE;
            self.shown_next = [STALE; 3];
            if self.state == State::Title {
                self.draw_title(gfx);
            } else {
                gfx.clear(BG).ok();
                Self::draw_frame(gfx);
                Self::draw_panel_frames(gfx);
                Self::draw_help(gfx);
            }
        }
        // The title is drawn once and then left alone: drawing the board and panels
        // over it every frame would cover the text.
        if self.state == State::Title {
            return;
        }
        self.draw_panels(gfx);
        if self.state == State::Paused || self.state == State::Over {
            if self.overlay_dirty {
                self.overlay_dirty = false;
                self.draw_board(gfx);
                self.draw_overlay(gfx);
            }
            return;
        }
        self.draw_board(gfx);
    }
}

retro::retro_game!(Stacker);
