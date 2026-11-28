#![no_std]

mod context;
mod gfx;

// Linked here so games get a panic handler without depending on it themselves.
use esp_backtrace as _;

pub use crate::{context::Context, gfx::Gfx};
pub use board::Button;
pub use embedded_graphics;

pub mod prelude {
    pub use crate::{Button, Context, Game, Gfx};
    pub use embedded_graphics::pixelcolor::Rgb565;
    pub use embedded_graphics::prelude::*;
}

/// Used by [`retro_game!`]; not part of the public API.
#[doc(hidden)]
pub mod __private {
    pub use board;
    pub use esp_alloc;
    pub use esp_bootloader_esp_idf;
    pub use esp_hal;
    pub use esp_println;
}

pub trait Game {
    const FPS: u32 = 30;

    fn init(ctx: &mut Context) -> Self;
    fn update(&mut self, ctx: &mut Context);
    fn draw(&mut self, target: &mut Gfx);
}

#[macro_export]
macro_rules! retro_game {
    ($GameStruct:ty) => {
        $crate::__private::esp_bootloader_esp_idf::esp_app_desc!();

        type __RetroGame = $GameStruct;

        mod __retro_entry {
            // `#[esp_hal::main]` emits a path starting with `esp_hal`, so it must resolve here.
            use $crate::__private::esp_hal;

            #[esp_hal::main]
            fn main() -> ! {
                use $crate::__private::esp_hal::clock::CpuClock;
                use $crate::{Context, Game, Gfx};

                $crate::__private::esp_println::logger::init_logger_from_env();
                let peripherals =
                    esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
                $crate::__private::esp_alloc::heap_allocator!(size: 72 * 1024);

                let board = $crate::__private::board::Board::new(peripherals);

                let mut context = Context::new();
                let mut game = <super::__RetroGame as Game>::init(&mut context);
                let mut gfx = Gfx::new(board.screen);

                loop {
                    game.update(&mut context);
                    game.draw(&mut gfx);

                    context.increment_frame();
                }
            }
        }
    };
}
