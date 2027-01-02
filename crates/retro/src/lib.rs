#![no_std]

extern crate alloc;

mod context;
mod gfx;
pub mod storage;
mod system;
pub mod text;

// Linked here so games get a panic handler without depending on it themselves.
use esp_backtrace as _;

pub use crate::{context::Context, gfx::Gfx, storage::StorageError};
pub use board::Button;
pub use embedded_graphics;
/// Logging to the serial monitor. The level is set by `ESP_LOG` when the game is built.
pub use log;
/// Random number utilities; [`Context::rng`] is the source to use with them.
pub use rand;

pub mod prelude {
    pub use crate::{Button, Context, Game, Gfx, StorageError, text::StrBuf};
    pub use core::fmt::Write as _;
    pub use embedded_graphics::pixelcolor::Rgb565;
    pub use embedded_graphics::prelude::*;
    pub use log::{debug, error, info, trace, warn};
    pub use rand::RngExt as _;
    pub use rand::seq::{IndexedRandom as _, SliceRandom as _};
}

/// Used by [`retro_game!`]; not part of the public API.
#[doc(hidden)]
pub mod __private {
    pub use board;
    pub use esp_alloc;
    pub use esp_bootloader_esp_idf;
    pub use esp_hal;

    pub use crate::system::{ExitCombo, FramePacer, add_psram_to_heap, exit_to_launcher};

    use crate::Context;
    use board::ButtonEvents;

    /// `package` is the game's package name: its directory on the SD card, upper-cased.
    pub fn new_context(sd_card: board::BoardSdCard, package: &str) -> Context {
        Context::new(sd_card, package)
    }

    /// Call before `Game::update`: hands the game this frame's input.
    pub fn begin_frame(context: &mut Context, input: ButtonEvents) {
        context.set_input(input);
    }

    /// Call after `Game::draw`: advances [`Context::current_frame`].
    pub fn end_frame(context: &mut Context) {
        context.increment_frame();
    }
}

/// A game, run by [`retro_game!`]: `init` once, then `update` and `draw` every frame.
pub trait Game {
    /// Frames per second. A frame that takes longer than `1 / FPS` slows the game down.
    const FPS: u32 = 30;

    /// Bytes of internal RAM for the heap. Once they run out, allocations come from the 8 MB of
    /// PSRAM, which is slower. Internal RAM left out of the heap is still used by statics and
    /// the stack, so raise this only if the game allocates a lot of small, hot data.
    const HEAP_SIZE: usize = 72 * 1024;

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
                use $crate::{Game, Gfx};

                let peripherals =
                    esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
                $crate::__private::esp_alloc::heap_allocator!(
                    size: <super::__RetroGame as Game>::HEAP_SIZE
                );

                let $crate::__private::board::Board {
                    mut buttons,
                    screen,
                    sd_card,
                    mut flash,
                    psram,
                } = $crate::__private::board::Board::new(peripherals);
                $crate::__private::add_psram_to_heap(psram);

                let mut context =
                    $crate::__private::new_context(sd_card, ::core::env!("CARGO_PKG_NAME"));
                let mut game = <super::__RetroGame as Game>::init(&mut context);
                let mut gfx = Gfx::new(screen);

                let mut pacer =
                    $crate::__private::FramePacer::new(<super::__RetroGame as Game>::FPS);
                let mut exit_combo =
                    $crate::__private::ExitCombo::new(<super::__RetroGame as Game>::FPS);

                loop {
                    let input = buttons.update();
                    if exit_combo.update(&input) {
                        $crate::__private::exit_to_launcher(&mut flash);
                    }
                    $crate::__private::begin_frame(&mut context, input);
                    game.update(&mut context);
                    game.draw(&mut gfx);

                    $crate::__private::end_frame(&mut context);
                    pacer.wait();
                }
            }
        }
    };
}
