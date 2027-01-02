use board::{BoardSdCard, Button, ButtonEvents};
use esp_hal::rng::Rng;
use rand::Rng as RandRng;

use crate::storage::{Assets, Saves, Storage};

/// Per-frame state handed to [`crate::Game`]: input, frame counter, randomness and the SD card.
pub struct Context {
    frame: u64,
    input: ButtonEvents,
    rng: Rng,
    storage: Storage,
}

impl Context {
    pub(crate) fn new(sd_card: BoardSdCard, package: &str) -> Self {
        Self {
            frame: 0,
            input: ButtonEvents::default(),
            rng: Rng::default(),
            storage: Storage::new(sd_card, package),
        }
    }

    pub fn current_frame(&self) -> u64 {
        self.frame
    }

    pub(crate) fn increment_frame(&mut self) {
        self.frame += 1
    }

    /// `true` while `button` is down.
    pub fn held(&self, button: Button) -> bool {
        self.input.held.contains(button)
    }

    /// `true` on the frame `button` went down.
    pub fn pressed(&self, button: Button) -> bool {
        self.input.pressed.contains(button)
    }

    /// `true` on the frame `button` went up.
    pub fn released(&self, button: Button) -> bool {
        self.input.released.contains(button)
    }

    /// `true` if any button went down this frame.
    pub fn any_pressed(&self) -> bool {
        self.input.pressed.any()
    }

    /// The hardware RNG, as a [`rand::Rng`]. With the [`crate::prelude`] in scope it has
    /// the [`rand::RngExt`] methods (`random_range`, `random_bool`, `random::<T>()`, ...), and
    /// slices get [`rand::seq::SliceRandom::shuffle`] and [`rand::seq::IndexedRandom::choose`].
    pub fn rng(&mut self) -> &mut impl RandRng {
        &mut self.rng
    }

    /// The game's read-only files on the SD card, packaged from its `assets/` directory.
    pub fn assets(&self) -> Assets<'_> {
        Assets(&self.storage)
    }

    /// The game's save files on the SD card, kept between boots.
    pub fn saves(&self) -> Saves<'_> {
        Saves(&self.storage)
    }

    pub(crate) fn set_input(&mut self, input: ButtonEvents) {
        self.input = input;
    }
}
