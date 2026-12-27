#![no_std]

mod bus;
mod buttons;
mod screen;

use core::cell::RefCell;

use embedded_sdmmc::SdCard;
use esp_hal::delay::Delay;
use esp_hal::dma_tx_buffer;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, OutputPin, Pull};
use esp_hal::peripherals::Peripherals;
use esp_hal::spi::master::Spi;
use esp_storage::FlashStorage;
use log::{info, warn};
use static_cell::StaticCell;

pub use bus::SdDevice;
pub use buttons::{Button, ButtonEvents, ButtonState, Buttons};
pub use screen::Screen;

use bus::{Bus, PIXEL_BUFFER_LEN, ScreenInterface, SharedBus};

pub type BoardScreen = Screen;
pub type BoardSdCard = SdCard<SdDevice, Delay>;

pub struct Board {
    pub buttons: Buttons,
    pub screen: BoardScreen,
    pub sd_card: BoardSdCard,
    pub flash: FlashStorage<'static>,
}

impl Board {
    /// Panics if called more than once.
    pub fn new(peripherals: Peripherals) -> Self {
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

        let sd_card = init_sd_card(bus, sd_cs);
        let screen = init_screen(bus, peripherals.GPIO8, peripherals.GPIO9);
        let flash = FlashStorage::new(peripherals.FLASH);

        info!("board initialized");

        Self {
            buttons,
            screen,
            sd_card,
            flash,
        }
    }
}

fn init_sd_card(bus: SharedBus, cs: Output<'static>) -> BoardSdCard {
    let sd_card = SdCard::new(SdDevice::new(bus, cs), Delay::new());
    match sd_card.num_bytes() {
        Ok(bytes) => info!("SD card: {} MiB", bytes / (1024 * 1024)),
        Err(e) => warn!("SD card init failed: {e:?}"),
    }
    bus.borrow_mut().speed_up_sd();
    sd_card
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
