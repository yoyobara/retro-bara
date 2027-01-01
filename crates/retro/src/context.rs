use board::{Button, ButtonEvents};
use esp_hal::rng::Rng;
use rand::RngCore;

/// Per-frame state handed to [`crate::Game`]: input, frame counter and randomness.
#[derive(Default)]
pub struct Context {
    frame: u64,
    input: ButtonEvents,
    rng: Rng,
}

impl Context {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_frame(&self) -> u64 {
        self.frame
    }

    pub fn increment_frame(&mut self) {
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

    /// The hardware RNG, as a [`rand::RngCore`]. With the [`crate::prelude`] in scope it has
    /// the [`rand::Rng`] methods (`random_range`, `random_bool`, `random::<T>()`, ...), and
    /// slices get [`rand::seq::SliceRandom::shuffle`] and [`rand::seq::IndexedRandom::choose`].
    pub fn rng(&mut self) -> &mut impl RngCore {
        &mut self.rng
    }

    /// Used by [`crate::retro_game!`]; not part of the public API.
    #[doc(hidden)]
    pub fn set_input(&mut self, input: ButtonEvents) {
        self.input = input;
    }
}
