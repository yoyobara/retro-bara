//! Going back to the launcher.

use board::{Button, ButtonEvents};
use esp_bootloader_esp_idf::partitions::{self, DataPartitionSubType, FlashStorage, PartitionType};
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
        if COMBO.iter().all(|&b| input.held.is_pressed(b)) {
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
    otadata.as_flash_region(flash).erase(0, len)
}
