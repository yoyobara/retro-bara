#![no_std]
#![no_main]

use retro::embedded_graphics::{
    mono_font::{
        MonoTextStyle, MonoTextStyleBuilder,
        ascii::{FONT_6X10, FONT_10X20},
    },
    primitives::Rectangle,
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};
use retro::prelude::*;

const W: i32 = 320;
const H: i32 = 240;
/// Positions and velocities are in 1/16 px.
const FP: i32 = 16;

const PADDLE_W: i32 = 6;
const PADDLE_H: i32 = 36;
const PLAYER_X: i32 = 12;
const CPU_X: i32 = W - 12 - PADDLE_W;
const PLAYER_SPEED: i32 = 5;
/// Slower than the ball's top speed, so the CPU can be outrun.
const CPU_SPEED: i32 = 3;

const BALL: i32 = 6;
const SERVE_SPEED: i32 = 4 * FP;
const MAX_SPEED: i32 = 9 * FP;
const SPEEDUP: i32 = FP / 3;
const SERVE_DELAY: u32 = 30;

const WIN_SCORE: u32 = 7;

const NET_W: i32 = 2;
const NET_DASH: i32 = 8;
const SCORE_Y: i32 = 8;

const BG: Rgb565 = Rgb565::BLACK;
const FG: Rgb565 = Rgb565::WHITE;
const NET: Rgb565 = Rgb565::new(10, 20, 10);
const ACCENT: Rgb565 = Rgb565::new(31, 50, 0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Title,
    Serving(u32),
    Playing,
    Over,
}

struct Pong {
    state: State,
    player_y: i32,
    cpu_y: i32,
    /// Where the CPU tries to put its paddle center, re-rolled on every player hit.
    cpu_aim_offset: i32,
    ball_x: i32,
    ball_y: i32,
    vx: i32,
    vy: i32,
    speed: i32,
    player_score: u32,
    cpu_score: u32,

    // Last drawn state, so only what moved gets repainted.
    full_redraw: bool,
    scores_dirty: bool,
    drawn_ball: Option<Rectangle>,
    drawn_player_y: i32,
    drawn_cpu_y: i32,
}

fn score_area() -> Rectangle {
    Rectangle::new(Point::new(W / 2 - 70, SCORE_Y), Size::new(140, 20))
}

fn net_rect() -> Rectangle {
    Rectangle::new(
        Point::new(W / 2 - NET_W / 2, 0),
        Size::new(NET_W as u32, H as u32),
    )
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

/// Moves a paddle drawn at `old` to `new`, painting only the strips that changed.
fn move_paddle(gfx: &mut Gfx, x: i32, old: i32, new: i32) {
    if old == new {
        return;
    }
    let size = |h: i32| Size::new(PADDLE_W as u32, h as u32);
    let (lo, hi) = (old.min(new), old.max(new));
    let d = (hi - lo).min(PADDLE_H);
    if new > old {
        gfx.fill_solid(&Rectangle::new(Point::new(x, lo), size(d)), BG)
            .ok();
        gfx.fill_solid(
            &Rectangle::new(Point::new(x, new + PADDLE_H - d), size(d)),
            FG,
        )
        .ok();
    } else {
        gfx.fill_solid(
            &Rectangle::new(Point::new(x, old + PADDLE_H - d), size(d)),
            BG,
        )
        .ok();
        gfx.fill_solid(&Rectangle::new(Point::new(x, new), size(d)), FG)
            .ok();
    }
}

impl Pong {
    fn ball_rect(&self) -> Rectangle {
        Rectangle::new(
            Point::new(self.ball_x / FP, self.ball_y / FP),
            Size::new_equal(BALL as u32),
        )
    }

    fn new_match(&mut self) {
        self.player_score = 0;
        self.cpu_score = 0;
        self.player_y = (H - PADDLE_H) / 2;
        self.cpu_y = (H - PADDLE_H) / 2;
        self.serve(true);
    }

    /// Puts the ball in the middle, heading for the player if `to_player`.
    fn serve(&mut self, to_player: bool) {
        self.ball_x = (W / 2 - BALL / 2) * FP;
        self.ball_y = (H / 2 - BALL / 2) * FP;
        self.speed = SERVE_SPEED;
        self.vx = if to_player { -self.speed } else { self.speed };
        self.vy = 0;
        self.state = State::Serving(SERVE_DELAY);
    }

    fn serve_angle(&mut self, ctx: &Context) {
        // Up to ±0.5 of the speed vertically.
        let r = ctx.random_range(self.speed as u32 + 1) as i32 - self.speed / 2;
        self.vy = r;
    }

    /// Bounces the ball off a paddle at `paddle_y`; the further from center, the steeper.
    fn hit(&mut self, paddle_y: i32, to_right: bool) {
        self.speed = (self.speed + SPEEDUP).min(MAX_SPEED);
        let ball_center = self.ball_y / FP + BALL / 2;
        let offset = ball_center - (paddle_y + PADDLE_H / 2);
        // -1..1 of the half height, mapped to at most 0.75 of the speed vertically.
        let half = PADDLE_H / 2 + BALL / 2;
        self.vy = offset.clamp(-half, half) * self.speed * 3 / (4 * half);
        let vx = self.speed - self.vy.abs() / 2;
        self.vx = if to_right { vx } else { -vx };
    }

    fn update_cpu(&mut self) {
        let target = if self.vx > 0 {
            self.ball_y / FP + BALL / 2 + self.cpu_aim_offset
        } else {
            H / 2
        };
        let center = self.cpu_y + PADDLE_H / 2;
        let diff = target - center;
        // A small dead zone keeps it from jittering.
        if diff.abs() > 2 {
            self.cpu_y += diff.clamp(-CPU_SPEED, CPU_SPEED);
        }
        self.cpu_y = self.cpu_y.clamp(0, H - PADDLE_H);
    }

    fn update_ball(&mut self, ctx: &Context) {
        let prev_x = self.ball_x / FP;
        self.ball_x += self.vx;
        self.ball_y += self.vy;

        // Top and bottom walls.
        let max_y = (H - BALL) * FP;
        if self.ball_y < 0 {
            self.ball_y = -self.ball_y;
            self.vy = -self.vy;
        } else if self.ball_y > max_y {
            self.ball_y = 2 * max_y - self.ball_y;
            self.vy = -self.vy;
        }

        let x = self.ball_x / FP;
        let y = self.ball_y / FP;
        let overlaps = |py: i32| y + BALL > py && y < py + PADDLE_H;

        // Paddles: check the face was crossed this frame, so a fast ball can't tunnel through.
        let player_face = PLAYER_X + PADDLE_W;
        if self.vx < 0 && prev_x >= player_face && x < player_face && overlaps(self.player_y) {
            self.ball_x = player_face * FP;
            self.hit(self.player_y, true);
            // The CPU will misjudge its aim by a random amount, more on fast balls.
            let spread = PADDLE_H / 2 + self.speed / FP * 2;
            self.cpu_aim_offset = ctx.random_range(2 * spread as u32 + 1) as i32 - spread;
        }
        if self.vx > 0 && prev_x + BALL <= CPU_X && x + BALL > CPU_X && overlaps(self.cpu_y) {
            self.ball_x = (CPU_X - BALL) * FP;
            self.hit(self.cpu_y, false);
        }

        if x + BALL < 0 {
            self.cpu_score += 1;
            self.point_scored(false);
        } else if x > W {
            self.player_score += 1;
            self.point_scored(true);
        }
    }

    fn point_scored(&mut self, by_player: bool) {
        self.scores_dirty = true;
        if self.player_score >= WIN_SCORE || self.cpu_score >= WIN_SCORE {
            self.state = State::Over;
            self.full_redraw = true;
        } else {
            // The one who lost the point receives the serve.
            self.serve(!by_player);
        }
    }

    fn draw_net(&self, gfx: &mut Gfx, area: Rectangle) {
        let net = net_rect().intersection(&area);
        if net.is_zero_sized() {
            return;
        }
        let mut y = 0;
        while y < H {
            let dash = Rectangle::new(
                Point::new(W / 2 - NET_W / 2, y),
                Size::new(NET_W as u32, NET_DASH as u32),
            )
            .intersection(&net);
            if !dash.is_zero_sized() {
                gfx.fill_solid(&dash, NET).ok();
            }
            y += NET_DASH * 2;
        }
    }

    fn draw_scores(&self, gfx: &mut Gfx) {
        let style = MonoTextStyleBuilder::new()
            .font(&FONT_10X20)
            .text_color(FG)
            .background_color(BG)
            .build();
        let top = TextStyleBuilder::new().baseline(Baseline::Top);
        let mut s = StrBuf::<4>::new();
        write!(s, "{}", self.player_score).ok();
        Text::with_text_style(
            s.as_str(),
            Point::new(W / 2 - 30, SCORE_Y),
            style,
            top.alignment(Alignment::Right).build(),
        )
        .draw(gfx)
        .ok();
        s.clear();
        write!(s, "{}", self.cpu_score).ok();
        Text::with_text_style(
            s.as_str(),
            Point::new(W / 2 + 30, SCORE_Y),
            style,
            top.alignment(Alignment::Left).build(),
        )
        .draw(gfx)
        .ok();
    }

    fn draw_field(&mut self, gfx: &mut Gfx) {
        gfx.clear(BG).ok();
        self.draw_net(gfx, net_rect());
        self.draw_scores(gfx);
        let paddle = Size::new(PADDLE_W as u32, PADDLE_H as u32);
        gfx.fill_solid(
            &Rectangle::new(Point::new(PLAYER_X, self.player_y), paddle),
            FG,
        )
        .ok();
        gfx.fill_solid(&Rectangle::new(Point::new(CPU_X, self.cpu_y), paddle), FG)
            .ok();
        self.drawn_player_y = self.player_y;
        self.drawn_cpu_y = self.cpu_y;
        self.drawn_ball = None;
    }

    fn draw_title(&self, gfx: &mut Gfx) {
        gfx.clear(BG).ok();
        let big = MonoTextStyle::new(&FONT_10X20, ACCENT);
        let small = MonoTextStyle::new(&FONT_6X10, FG);
        centered(gfx, "P O N G", 90, big);
        centered(gfx, "Up/Down to move. First to 7 wins.", 130, small);
        centered(gfx, "Press A to start", 160, small);
    }

    fn draw_over(&self, gfx: &mut Gfx) {
        gfx.clear(BG).ok();
        let won = self.player_score > self.cpu_score;
        let big = MonoTextStyle::new(&FONT_10X20, if won { ACCENT } else { FG });
        let small = MonoTextStyle::new(&FONT_6X10, FG);
        centered(gfx, if won { "YOU WIN!" } else { "CPU WINS" }, 90, big);
        let mut s = StrBuf::<16>::new();
        write!(s, "{} - {}", self.player_score, self.cpu_score).ok();
        centered(gfx, s.as_str(), 125, big);
        centered(gfx, "A: play again", 165, small);
    }
}

impl Game for Pong {
    fn init(_ctx: &mut Context) -> Self {
        Self {
            state: State::Title,
            player_y: (H - PADDLE_H) / 2,
            cpu_y: (H - PADDLE_H) / 2,
            cpu_aim_offset: 0,
            ball_x: 0,
            ball_y: 0,
            vx: 0,
            vy: 0,
            speed: SERVE_SPEED,
            player_score: 0,
            cpu_score: 0,
            full_redraw: true,
            scores_dirty: false,
            drawn_ball: None,
            drawn_player_y: 0,
            drawn_cpu_y: 0,
        }
    }

    fn update(&mut self, ctx: &mut Context) {
        match self.state {
            State::Title | State::Over => {
                if ctx.pressed(Button::A) || ctx.pressed(Button::Start) {
                    self.new_match();
                    self.full_redraw = true;
                }
                return;
            }
            State::Serving(0) => {
                self.serve_angle(ctx);
                self.state = State::Playing;
            }
            State::Serving(n) => self.state = State::Serving(n - 1),
            State::Playing => {}
        }

        if ctx.held(Button::Up) {
            self.player_y -= PLAYER_SPEED;
        }
        if ctx.held(Button::Down) {
            self.player_y += PLAYER_SPEED;
        }
        self.player_y = self.player_y.clamp(0, H - PADDLE_H);
        self.update_cpu();

        if self.state == State::Playing {
            self.update_ball(ctx);
        }
    }

    fn draw(&mut self, gfx: &mut Gfx) {
        if self.full_redraw {
            self.full_redraw = false;
            self.scores_dirty = false;
            match self.state {
                State::Title => self.draw_title(gfx),
                State::Over => self.draw_over(gfx),
                _ => self.draw_field(gfx),
            }
            return;
        }
        if matches!(self.state, State::Title | State::Over) {
            return;
        }

        move_paddle(gfx, PLAYER_X, self.drawn_player_y, self.player_y);
        move_paddle(gfx, CPU_X, self.drawn_cpu_y, self.cpu_y);
        self.drawn_player_y = self.player_y;
        self.drawn_cpu_y = self.cpu_y;

        let ball = self.ball_rect();
        if let Some(old) = self.drawn_ball
            && old != ball
        {
            gfx.fill_solid(&old, BG).ok();
            // Repair what the ball was covering.
            self.draw_net(gfx, old);
            let paddle = Size::new(PADDLE_W as u32, PADDLE_H as u32);
            for (x, y) in [(PLAYER_X, self.player_y), (CPU_X, self.cpu_y)] {
                let overlap = Rectangle::new(Point::new(x, y), paddle).intersection(&old);
                if !overlap.is_zero_sized() {
                    gfx.fill_solid(&overlap, FG).ok();
                }
            }
            if !old.intersection(&score_area()).is_zero_sized() {
                self.scores_dirty = true;
            }
        }
        if self.scores_dirty {
            self.scores_dirty = false;
            self.draw_scores(gfx);
        }
        gfx.fill_solid(&ball, FG).ok();
        self.drawn_ball = Some(ball);
    }
}

retro::retro_game!(Pong);
