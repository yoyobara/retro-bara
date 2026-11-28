#[derive(Default)]
pub struct Context {
    frame: u64,
}

impl Context {
    pub fn new() -> Self {
        Self { frame: 0 }
    }

    pub fn current_frame(&self) -> u64 {
        self.frame
    }

    pub fn increment_frame(&mut self) {
        self.frame += 1
    }
}
