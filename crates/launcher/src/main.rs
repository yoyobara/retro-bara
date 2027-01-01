#![no_std]
#![no_main]

extern crate alloc;

mod flasher;
mod games;
mod meta;
mod ui;

use alloc::vec::Vec;

use board::{BoardScreen, Button, ButtonState, Buttons};
use esp_backtrace as _;
use esp_bootloader_esp_idf::esp_app_desc;
use esp_hal::clock::CpuClock;
use esp_hal::time::{Duration, Instant};
use log::{error, info};

use crate::games::{Fs, FsError, Game, ICON_LEN, NoClock};
use crate::ui::{Covers, Home, Notice, SCROLL_PER_GAME, Ui};

esp_app_desc!();

/// Also debounces the buttons.
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// Time between two frames of the idle animations.
const TICK_INTERVAL: Duration = Duration::from_millis(66);
/// Time in which the carousel covers most of the distance to the selected game.
const SCROLL_TIME_MS: i32 = 90;
/// Distance at which the carousel snaps to the selected game.
const SCROLL_SNAP: i32 = 6;

const LAUNCH_BUTTONS: &[Button] = &[Button::A, Button::Start];
const DETAILS_BUTTONS: &[Button] = &[Button::B, Button::Select];

struct Launcher {
    buttons: Buttons,
    last_poll: Instant,
    /// Buttons pressed while the launcher was busy, not handled yet.
    missed: ButtonState,
    ui: Ui<BoardScreen>,
    flash: esp_storage::FlashStorage<'static>,
    fs: Fs,
    carousel: Carousel,
    icon_buf: [u8; ICON_LEN],
}

/// State of the home screen.
struct Carousel {
    games: Vec<Game>,
    covers: Covers,
    selected: usize,
    /// Moves towards the selected game, see [`Home::scroll`].
    scroll: i32,
    tick: u32,
}

#[esp_hal::main]
fn main() -> ! {
    esp_println::logger::init_logger_from_env();
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(size: 72 * 1024);

    let board::Board {
        buttons,
        screen,
        sd_card,
        flash,
        psram: _,
    } = board::Board::new(peripherals);

    let mut launcher = Launcher {
        buttons,
        last_poll: Instant::now(),
        missed: ButtonState::NONE,
        ui: Ui::new(screen),
        flash,
        fs: Fs::new(sd_card, NoClock),
        carousel: Carousel {
            games: Vec::new(),
            covers: Covers::new(),
            selected: 0,
            scroll: 0,
            tick: 0,
        },
        icon_buf: [0; ICON_LEN],
    };
    launcher.run()
}

impl Launcher {
    fn run(&mut self) -> ! {
        self.load_games();
        // Before the first frame, so the carousel doesn't start out blank.
        self.load_next_cover();
        self.ui.show_home(&self.carousel.home());

        let mut last_frame = Instant::now();
        let mut last_tick = Instant::now();
        loop {
            let pressed = self.poll_pressed();
            if pressed.contains_any(LAUNCH_BUTTONS) {
                self.launch();
            } else if pressed.contains_any(DETAILS_BUTTONS) {
                self.show_details();
            } else if self.carousel.select(pressed) {
                self.ui.update_home_selection(&self.carousel.home());
            }

            let elapsed = last_frame.elapsed();
            last_frame = Instant::now();
            if self.carousel.advance_scroll(elapsed) || self.load_next_cover() {
                self.ui.update_home_stage(&self.carousel.home());
            } else if last_tick.elapsed() >= TICK_INTERVAL {
                last_tick = Instant::now();
                self.carousel.tick = self.carousel.tick.wrapping_add(1);
                self.ui.update_home_tick(&self.carousel.home());
            }
        }
    }

    /// Scans the SD card until at least one game is found.
    fn load_games(&mut self) {
        loop {
            self.ui.show_splash();
            let scanned = self
                .fs
                .device(|sd_card| board::mount_sd_card(sd_card))
                .map_err(FsError::DeviceError)
                .and_then(|_| games::scan(&self.fs));
            let notice = match scanned {
                Ok(games) if !games.is_empty() => {
                    info!("{} games found", games.len());
                    self.carousel.games = games;
                    return;
                }
                // `NotFound` is a missing `GAMES` directory.
                Ok(_) | Err(FsError::NotFound) => Notice::NoGames,
                Err(e) => {
                    error!("scanning SD card: {e}");
                    match e {
                        FsError::DeviceError(_) => Notice::NoCard,
                        _ => Notice::UnreadableCard,
                    }
                }
            };
            self.show_notice(notice);
        }
    }

    /// Loads one of the covers around the selected game. Returns `false` if there's nothing to do.
    fn load_next_cover(&mut self) -> bool {
        let Self {
            buttons,
            last_poll,
            missed,
            fs,
            carousel,
            icon_buf,
            ..
        } = self;
        let Some(index) = carousel.next_missing_cover() else {
            return false;
        };
        let game = &carousel.games[index];
        let cover = carousel.covers.insert(index, carousel.selected);

        // Called every few milliseconds: skips the polls that come too soon, to keep debouncing.
        let mut poll = || {
            if last_poll.elapsed() >= POLL_INTERVAL {
                *last_poll = Instant::now();
                *missed = *missed | buttons.update().pressed;
            }
        };
        if !games::read_banner(fs, game, cover, &mut poll) {
            let has_icon = games::read_icon(fs, game, icon_buf, &mut poll);
            ui::generate_cover(cover, index, has_icon.then_some(icon_buf.as_slice()));
        }
        true
    }

    /// Skips the rest of the slide, so the other screens can rely on the selected game's cover.
    fn finish_scrolling(&mut self) {
        self.carousel.scroll = self.carousel.target();
        if self.carousel.next_missing_cover() == Some(self.carousel.selected) {
            self.load_next_cover();
        }
    }

    /// Shows the details of the selected game until a button is pressed.
    fn show_details(&mut self) {
        self.finish_scrolling();
        self.ui.show_details(&self.carousel.home());
        let pressed = loop {
            let pressed = self.poll_pressed();
            if pressed.any() {
                break pressed;
            }
        };
        if pressed.contains_any(LAUNCH_BUTTONS) {
            self.launch();
        } else {
            self.ui.show_home(&self.carousel.home());
        }
    }

    /// Installs and boots the selected game. Only returns if that fails.
    fn launch(&mut self) {
        self.finish_scrolling();
        let game = &self.carousel.games[self.carousel.selected];
        info!("launching {}", game.id);
        self.ui.show_launch(&self.carousel.home());

        let ui = &mut self.ui;
        let mut last = None;
        let result = flasher::install(&self.fs, game, &mut self.flash, |stage, percent| {
            if last != Some((stage, percent)) {
                last = Some((stage, percent));
                ui.update_launch_progress(stage, percent);
            }
        });

        match result {
            Ok(()) => esp_hal::system::software_reset(),
            Err(e) => {
                error!("launching {}: {e:?}", game.id);
                self.show_notice(Notice::LaunchFailed(e.message()));
                self.ui.show_home(&self.carousel.home());
            }
        }
    }

    /// Shows `notice` until a button is pressed.
    fn show_notice(&mut self, notice: Notice) {
        let mut tick = 0;
        self.ui.show_notice(notice, tick);
        let mut last_tick = Instant::now();
        while !self.poll_pressed().any() {
            if last_tick.elapsed() >= TICK_INTERVAL {
                last_tick = Instant::now();
                tick += 1;
                self.ui.update_notice_tick(notice, tick);
            }
        }
    }

    /// Returns the buttons pressed since the last call, waiting if that was too recent. Drawing a
    /// frame usually takes longer than that, so it isn't slowed down.
    fn poll_pressed(&mut self) -> ButtonState {
        while self.last_poll.elapsed() < POLL_INTERVAL {}
        self.last_poll = Instant::now();
        core::mem::take(&mut self.missed) | self.buttons.update().pressed
    }
}

impl Carousel {
    fn home(&self) -> Home<'_> {
        Home {
            game: &self.games[self.selected].meta,
            selected: self.selected,
            total: self.games.len(),
            covers: &self.covers,
            scroll: self.scroll,
            tick: self.tick,
        }
    }

    /// Moves the selection with left and right. Returns whether it changed.
    fn select(&mut self, pressed: ButtonState) -> bool {
        let previous = self.selected;
        if pressed.contains(Button::Left) {
            self.selected = self.selected.saturating_sub(1);
        } else if pressed.contains(Button::Right) {
            self.selected = (self.selected + 1).min(self.games.len() - 1);
        }
        self.selected != previous
    }

    /// Where the carousel is at rest.
    fn target(&self) -> i32 {
        self.selected as i32 * SCROLL_PER_GAME
    }

    /// Slides towards the selected game, slowing down on the way. Returns whether it moved.
    fn advance_scroll(&mut self, elapsed: Duration) -> bool {
        let target = self.target();
        let distance = target - self.scroll;
        if distance == 0 {
            return false;
        }
        // The first frame after a pause must not jump the whole way.
        let elapsed = elapsed.as_millis().min(SCROLL_TIME_MS as u64 / 2) as i32;
        let step = distance * elapsed / SCROLL_TIME_MS;
        self.scroll = if step == 0 || distance.abs() <= SCROLL_SNAP {
            target
        } else {
            self.scroll + step
        };
        true
    }

    fn next_missing_cover(&self) -> Option<usize> {
        self.covers.next_missing(self.selected, self.games.len())
    }
}
