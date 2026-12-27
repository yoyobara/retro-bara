use board::{Button, ButtonEvents};
use esp_hal::rng::Rng;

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
        self.input.held.is_pressed(button)
    }

    /// `true` on the frame `button` went down.
    pub fn pressed(&self, button: Button) -> bool {
        self.input.pressed.is_pressed(button)
    }

    /// `true` on the frame `button` went up.
    pub fn released(&self, button: Button) -> bool {
        self.input.released.is_pressed(button)
    }

    /// `true` if any button went down this frame.
    pub fn any_pressed(&self) -> bool {
        self.input.pressed.any()
    }

    /// A random `u32` from the hardware RNG.
    pub fn random(&self) -> u32 {
        self.rng.random()
    }

    /// A random number in `0..n`. Returns 0 when `n` is 0.
    pub fn random_range(&self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        ((self.random() as u64 * n as u64) >> 32) as u32
    }

    /// Used by [`crate::retro_game!`]; not part of the public API.
    #[doc(hidden)]
    pub fn set_input(&mut self, input: ButtonEvents) {
        self.input = input;
    }
}
