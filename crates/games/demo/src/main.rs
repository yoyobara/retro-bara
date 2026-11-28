#![no_std]
#![no_main]

use retro::embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use retro::prelude::*;

const SIZE: u32 = 32;
const SPEED: i32 = 4;

/// A square bouncing around the screen.
struct Demo {
    pos: Point,
    vel: Point,
    prev: Option<Rectangle>,
    bounds: Size,
}

impl Demo {
    fn rect(&self) -> Rectangle {
        Rectangle::new(self.pos, Size::new_equal(SIZE))
    }
}

impl Game for Demo {
    fn init(_ctx: &mut Context) -> Self {
        Self {
            pos: Point::new(10, 10),
            vel: Point::new(SPEED, SPEED),
            prev: None,
            bounds: Size::new(240, 320),
        }
    }

    fn update(&mut self, _ctx: &mut Context) {
        self.pos += self.vel;

        let max_x = (self.bounds.width - SIZE) as i32;
        let max_y = (self.bounds.height - SIZE) as i32;
        if self.pos.x <= 0 || self.pos.x >= max_x {
            self.vel.x = -self.vel.x;
            self.pos.x = self.pos.x.clamp(0, max_x);
        }
        if self.pos.y <= 0 || self.pos.y >= max_y {
            self.vel.y = -self.vel.y;
            self.pos.y = self.pos.y.clamp(0, max_y);
        }
    }

    fn draw(&mut self, gfx: &mut Gfx) {
        // No framebuffer yet: clear the screen once, then only erase the old square.
        match self.prev {
            None => {
                self.bounds = gfx.size();
                gfx.clear(Rgb565::BLACK).ok();
            }
            Some(prev) => {
                gfx.fill_solid(&prev, Rgb565::BLACK).ok();
            }
        }

        let rect = self.rect();
        rect.into_styled(PrimitiveStyle::with_fill(Rgb565::CSS_ORANGE))
            .draw(gfx)
            .ok();
        self.prev = Some(rect);
    }
}

retro::retro_game!(Demo);
