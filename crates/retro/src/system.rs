//! The game loop's plumbing: pacing, memory, and going back to the launcher.

use board::{Button, ButtonEvents};
use esp_alloc::{HeapRegion, MemoryCapability};
use esp_bootloader_esp_idf::partitions::{self, DataPartitionSubType, FlashStorage, PartitionType};
use esp_hal::peripherals::PSRAM;
use esp_hal::psram::{Psram, PsramConfig, PsramMode};
use esp_hal::time::{Duration, Instant};
use log::{error, info};

/// Buttons held together to go back to the launcher.
const COMBO: [Button; 2] = [Button::Start, Button::Select];

/// Watches for [`COMBO`] being held for a second.
pub struct ExitCombo {
    held_frames: u32,
    needed_frames: u32,
}

impl ExitCombo {
    pub fn new(fps: u32) -> Self {
        Self {
            held_frames: 0,
            needed_frames: fps,
        }
    }

    /// Call once per frame. Returns `true` once the combo has been held long enough.
    pub fn update(&mut self, input: &ButtonEvents) -> bool {
        if COMBO.iter().all(|&b| input.held.contains(b)) {
            self.held_frames += 1;
        } else {
            self.held_frames = 0;
        }
        self.held_frames >= self.needed_frames
    }
}

/// Erases `otadata` and resets. With no valid `otadata` the bootloader falls back to the
/// `factory` partition, which is the launcher. Same as `scripts/flash.sh --erase-parts otadata`.
pub fn exit_to_launcher(flash: &mut FlashStorage<'_>) -> ! {
    info!("exiting to the launcher");
    if let Err(e) = erase_otadata(flash) {
        // Resetting anyway would only restart the game, but that beats hanging.
        error!("erasing otadata failed: {e:?}");
    }
    esp_hal::system::software_reset()
}

fn erase_otadata(flash: &mut FlashStorage<'_>) -> Result<(), partitions::Error> {
    let mut pt_buf = [0; partitions::PARTITION_TABLE_MAX_LEN];
    let pt = partitions::read_partition_table(flash, &mut pt_buf)?;
    let Some(otadata) = pt.find_partition(PartitionType::Data(DataPartitionSubType::Ota))? else {
        error!("no otadata partition");
        return Ok(());
    };
    let len = otadata.len();
    otadata.as_auto_flash_region(flash).erase(0, len)
}

/// Keeps the game loop at a fixed frame rate.
pub struct FramePacer {
    frame_time: Duration,
    next: Instant,
}

impl FramePacer {
    pub fn new(fps: u32) -> Self {
        let frame_time = Duration::from_micros(1_000_000 / fps.max(1) as u64);
        Self {
            frame_time,
            next: Instant::now() + frame_time,
        }
    }

    /// Waits until the current frame's time is up.
    ///
    /// A frame that runs a little late is made up for by the next ones, so the rate doesn't
    /// drift. A frame that runs more than a whole frame late is not: the schedule restarts from
    /// now, rather than running the frames it missed back to back.
    pub fn wait(&mut self) {
        while Instant::now() < self.next {}
        self.next += self.frame_time;
        let now = Instant::now();
        if self.next < now {
            self.next = now + self.frame_time;
        }
    }
}

/// Adds the module's PSRAM to the heap, after the internal RAM that's already there, so it's
/// only used once internal RAM runs out.
pub fn add_psram_to_heap(psram: PSRAM<'static>) {
    let config = PsramConfig {
        // The ESP32-S3-N16R8 has octal PSRAM; setting it beats esp-hal's detection.
        mode: PsramMode::OctalSpi,
        ..Default::default()
    };
    let (start, size) = Psram::new(psram, config).raw_parts();
    if size == 0 {
        // esp-hal has logged why.
        error!("no PSRAM, the heap is internal RAM only");
        return;
    }
    // SAFETY: esp-hal mapped this range for us, and nothing else uses it.
    unsafe {
        esp_alloc::HEAP.add_region(HeapRegion::new(
            start,
            size,
            MemoryCapability::External.into(),
        ));
    }
    info!("heap: {} KiB of PSRAM added", size / 1024);
}
