#![no_std]

use crate::{context::Context, gfx::Gfx};

mod context;
mod gfx;

pub trait Game {
    const FPS: u32;

    fn init(ctx: &mut Context);
    fn update(ctx: &mut Context);
    fn draw(target: &mut Gfx);
}
