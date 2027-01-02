#![no_std]

mod bus;
mod buttons;
mod console;
mod screen;

use core::cell::RefCell;

use embedded_sdmmc::{Directory, File, SdCard, SdCardError, TimeSource, Timestamp, VolumeManager};
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::dma_tx_buffer;
use esp_hal::flash::{self, Flash};
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, OutputPin, Pull};
use esp_hal::peripherals::{PSRAM, Peripherals};
use esp_hal::spi::master::Spi;
use log::{info, warn};
use static_cell::StaticCell;

pub use bus::SdDevice;
pub use buttons::{Button, ButtonEvents, ButtonState, Buttons};
pub use screen::Screen;

use bus::{Bus, PIXEL_BUFFER_LEN, ScreenInterface, SharedBus};

pub type BoardScreen = Screen;
pub type BoardSdCard = SdCard<SdDevice, Delay>;

/// How many directories, files and volumes [`BoardFs`] can have open at once. embedded-sdmmc has
/// no heap, so these size its tables.
const MAX_DIRS: usize = 4;
const MAX_FILES: usize = 4;
const MAX_VOLUMES: usize = 1;

/// The SD card's FAT file system. Mount it with [`mount_sd_card`] before use.
pub type BoardFs = VolumeManager<BoardSdCard, NoClock, MAX_DIRS, MAX_FILES, MAX_VOLUMES>;
/// A directory open in [`BoardFs`].
pub type BoardDir<'a> = Directory<'a, BoardSdCard, NoClock, MAX_DIRS, MAX_FILES, MAX_VOLUMES>;
/// A file open in [`BoardFs`].
pub type BoardFile<'a> = File<'a, BoardSdCard, NoClock, MAX_DIRS, MAX_FILES, MAX_VOLUMES>;
pub type BoardFsError = embedded_sdmmc::Error<SdCardError>;

/// No RTC on the board: every timestamp is the FAT epoch. Only public because it's part of
/// [`BoardFs`]'s type.
pub struct NoClock;

impl TimeSource for NoClock {
    fn get_timestamp(&self) -> Timestamp {
        Timestamp {
            year_since_1970: 10, // 1980, the earliest FAT date
            zero_indexed_month: 0,
            zero_indexed_day: 0,
            hours: 0,
            minutes: 0,
            seconds: 0,
        }
    }
}

pub struct Board {
    pub buttons: Buttons,
    pub screen: BoardScreen,
    /// The SD card's file system, not mounted yet: see [`mount_sd_card`].
    pub fs: BoardFs,
    pub flash: Flash<'static, Blocking>,
    /// The module's 8 MB of octal PSRAM, not set up yet. `retro` adds it to games' heap.
    pub psram: PSRAM<'static>,
}

impl Board {
    /// Also installs the logger: nothing logged before this is printed.
    ///
    /// Panics if called more than once.
    pub fn new(peripherals: Peripherals) -> Self {
        console::init(
            peripherals.USB_DEVICE,
            peripherals.GPIO20, // USB D+
            peripherals.GPIO19, // USB D-
            peripherals.UART0,
            peripherals.GPIO43, // UART TX
        );

        let buttons = Buttons::new(
            peripherals.GPIO16, // left
            peripherals.GPIO15, // up
            peripherals.GPIO18, // down
            peripherals.GPIO17, // right
            peripherals.GPIO6,  // a
            peripherals.GPIO7,  // b
            peripherals.GPIO4,  // start
            peripherals.GPIO5,  // select
        );

        // SD cards release MISO between bytes; pull it up so idle reads as 0xFF instead of floating.
        // `Input` hands SPI a frozen signal, so `with_miso` keeps this pull.
        let sd_miso = Input::new(
            peripherals.GPIO13,
            InputConfig::default().with_pull(Pull::Up),
        );

        // Deselect both devices before any traffic, so the SD card never sees screen commands.
        let screen_cs = Output::new(peripherals.GPIO10, Level::High, OutputConfig::default());
        let sd_cs = Output::new(peripherals.GPIO14, Level::High, OutputConfig::default());

        let spi = Spi::new(peripherals.SPI2, Default::default())
            .expect("invalid SPI config")
            .with_sck(peripherals.GPIO12)
            .with_mosi(peripherals.GPIO11)
            .with_miso(sd_miso)
            .with_dma(peripherals.DMA_CH0);
        let buffers = [
            dma_tx_buffer!(PIXEL_BUFFER_LEN).unwrap(),
            dma_tx_buffer!(PIXEL_BUFFER_LEN).unwrap(),
        ];

        static SPI_BUS: StaticCell<RefCell<Bus>> = StaticCell::new();
        let bus = SPI_BUS.init(RefCell::new(Bus::new(spi, buffers, screen_cs)));

        let fs = BoardFs::new(init_sd_card(bus, sd_cs), NoClock);
        let screen = init_screen(bus, peripherals.GPIO8, peripherals.GPIO9);
        let flash =
            Flash::new(peripherals.FLASH, flash::Config::default()).expect("unknown flash chip");
        let psram = peripherals.PSRAM;

        info!("board initialized");

        Self {
            buttons,
            screen,
            fs,
            flash,
            psram,
        }
    }
}

/// Must run before the screen's first command: until the card is in SPI mode, it reads commands
/// whatever its CS. The rest of the initialization is left to [`mount_sd_card`], because it takes
/// seconds to time out when there's no card, and the screen would stay blank meanwhile.
fn init_sd_card(bus: SharedBus, cs: Output<'static>) -> BoardSdCard {
    let sd_card = SdCard::new(SdDevice::new(bus, cs), Delay::new());
    if !sd_card.spi(SdDevice::reset) {
        warn!("no SD card");
    }
    sd_card
}

/// Initializes the SD card from scratch, so it can also be one inserted or swapped since. Returns
/// its size in bytes. Fails quickly when there's no card.
///
/// Call with no files or directories open, since the card may not be the one they're on.
pub fn mount_sd_card(fs: &BoardFs) -> Result<u64, SdCardError> {
    fs.device(|sd_card| reinit_sd_card(sd_card))
}

fn reinit_sd_card(sd_card: &BoardSdCard) -> Result<u64, SdCardError> {
    sd_card.mark_card_uninit();
    sd_card.spi(SdDevice::slow_down);
    if !sd_card.spi(SdDevice::reset) {
        return Err(SdCardError::CardNotFound);
    }
    let bytes = sd_card.num_bytes()?;
    sd_card.spi(SdDevice::speed_up);
    info!("SD card: {} MiB", bytes / (1024 * 1024));
    Ok(bytes)
}

fn init_screen(
    bus: SharedBus,
    dc: impl OutputPin + 'static,
    rst: impl OutputPin + 'static,
) -> BoardScreen {
    let dc = Output::new(dc, Level::Low, OutputConfig::default());
    let rst = Output::new(rst, Level::Low, OutputConfig::default());
    Screen::new(ScreenInterface::new(bus, dc), rst)
}
