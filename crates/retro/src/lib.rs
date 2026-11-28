#![no_std]

mod context;
mod gfx;

use crate::{context::Context, gfx::Gfx};

pub trait Game {
    const FPS: u32 = 30;

    fn init(ctx: &mut Context) -> Self;
    fn update(&mut self, ctx: &mut Context);
    fn draw(&mut self, target: &mut Gfx);
}

#[macro_export]
macro_rules! retro_game {
    ($GameStruct:ty) => {
        esp_app_desc!();

        #[esp_hal::main]
        fn main() -> ! {
            esp_println::logger::init_logger_from_env();
            let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
            esp_alloc::heap_allocator!(size: 72 * 1024);

            let board = board::Board::new(peripherals);

            let mut context = Context::new();
            let mut game = <$GameStruct>::init(&mut context);
            let mut gfx = Gfx::new(board.screen);

            loop {
                game.update(&mut context);
                game.draw(&mut gfx);

                context.increment_frame();
            }
        }
    };
}
