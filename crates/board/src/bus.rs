//! The SPI bus shared by the screen and the SD card.
//!
//! Pixels are sent by DMA in the background, so the next ones can be prepared in the meantime.
//! Whoever uses the bus next waits for that to finish first.

use core::cell::RefCell;

use embedded_hal::spi::{ErrorType, Operation, SpiBus, SpiDevice};
use embedded_hal_bus::spi::RefCellDevice;
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::dma::DmaTxBuf;
use esp_hal::gpio::Output;
use esp_hal::spi::master::{Config, SpiDma, SpiDmaTransfer};
use esp_hal::spi::{Error, Mode};
use esp_hal::time::Rate;
use mipidsi::interface::{Interface, InterfaceKind};

/// The most the SD card supports.
const SD_FREQUENCY: Rate = Rate::from_mhz(20);
/// SD cards must be initialized at 100-400 kHz.
const SD_INIT_FREQUENCY: Rate = Rate::from_khz(400);
/// Lower this if the screen shows garbage: long or loose wires may not keep up.
const SCREEN_FREQUENCY: Rate = Rate::from_mhz(40);

/// CMD0, which resets the card into SPI mode when its CS is low.
const CMD0: [u8; 6] = [0x40, 0, 0, 0, 0, 0x95];
/// The card's R1 response to CMD0.
const R1_IDLE: u8 = 0x01;
/// A card answers a command within 8 bytes.
const MAX_RESPONSE_DELAY: usize = 8;
/// A card may not answer the first CMD0 right after power-up.
const RESET_ATTEMPTS: usize = 10;

/// Size of each of the two pixel buffers: 12 full rows of the screen.
pub const PIXEL_BUFFER_LEN: usize = 320 * 12 * 2;
/// Shorter pixel runs aren't worth setting up DMA for; they fit in the SPI peripheral's FIFO.
const MIN_DMA_LEN: usize = 64;

pub type SharedBus = &'static RefCell<Bus>;

enum Link {
    Idle(SpiDma<'static, Blocking>),
    Sending(SpiDmaTransfer<'static, Blocking, DmaTxBuf>),
}

pub struct Bus {
    /// Only `None` while switching between the two states.
    link: Option<Link>,
    /// The pixel buffers that aren't being sent.
    free: [Option<DmaTxBuf>; 2],
    screen_cs: Output<'static>,
    sd_frequency: Rate,
    frequency: Rate,
}

/// Configuration for everything but pixels, which is so short that DMA would only slow it down.
fn config(frequency: Rate) -> Config {
    Config::default()
        .with_frequency(frequency)
        .with_mode(Mode::_0)
        .with_min_async_transfer_size(usize::MAX)
}

impl Bus {
    /// Starts out slow enough to initialize the SD card.
    pub fn new(
        mut spi: SpiDma<'static, Blocking>,
        buffers: [DmaTxBuf; 2],
        screen_cs: Output<'static>,
    ) -> Self {
        spi.apply_config(&config(SD_INIT_FREQUENCY))
            .expect("invalid SPI config");
        Self {
            link: Some(Link::Idle(spi)),
            free: buffers.map(Some),
            screen_cs,
            sd_frequency: SD_INIT_FREQUENCY,
            frequency: SD_INIT_FREQUENCY,
        }
    }

    /// Waits until all pixels are sent.
    fn idle(&mut self) -> &mut SpiDma<'static, Blocking> {
        let spi = match self.link.take().unwrap() {
            Link::Idle(spi) => spi,
            Link::Sending(transfer) => {
                let (spi, buffer) = transfer.wait();
                self.release(buffer);
                spi
            }
        };
        match self.link.insert(Link::Idle(spi)) {
            Link::Idle(spi) => spi,
            Link::Sending(_) => unreachable!(),
        }
    }

    fn set_frequency(&mut self, frequency: Rate) {
        if self.frequency != frequency {
            self.idle()
                .apply_config(&config(frequency))
                .expect("invalid SPI config");
            self.frequency = frequency;
        }
    }

    fn select_screen(&mut self) {
        self.idle();
        self.set_frequency(SCREEN_FREQUENCY);
        self.screen_cs.set_low();
    }

    /// Must be called before the SD card's CS goes low, or the card would see pixels as commands.
    fn select_sd(&mut self) {
        self.idle();
        self.screen_cs.set_high();
        self.set_frequency(self.sd_frequency);
    }

    /// At most one buffer is being sent, so there's always a free one.
    fn take_buffer(&mut self) -> DmaTxBuf {
        self.free.iter_mut().find_map(Option::take).unwrap()
    }

    fn release(&mut self, buffer: DmaTxBuf) {
        *self.free.iter_mut().find(|slot| slot.is_none()).unwrap() = Some(buffer);
    }

    /// Sends the first `len` bytes of `buffer`, returning before they're all out.
    fn send(&mut self, mut buffer: DmaTxBuf, len: usize) -> Result<(), Error> {
        if len <= MIN_DMA_LEN {
            let result = self.idle().write(&buffer.as_slice()[..len]);
            self.release(buffer);
            return result;
        }

        self.idle();
        let Some(Link::Idle(spi)) = self.link.take() else {
            unreachable!()
        };
        buffer.set_length(len);
        match spi.write_buffer(len, buffer) {
            Ok(transfer) => {
                self.link = Some(Link::Sending(transfer));
                Ok(())
            }
            Err((e, spi, buffer)) => {
                self.link = Some(Link::Idle(spi));
                self.release(buffer);
                Err(e)
            }
        }
    }
}

impl ErrorType for Bus {
    type Error = Error;
}

/// Used by the SD card.
impl SpiBus for Bus {
    fn read(&mut self, words: &mut [u8]) -> Result<(), Error> {
        self.idle().read(words)
    }

    fn write(&mut self, words: &[u8]) -> Result<(), Error> {
        self.idle().write(words)
    }

    fn transfer(&mut self, read: &mut [u8], write: &[u8]) -> Result<(), Error> {
        self.idle().transfer(read, write)
    }

    fn transfer_in_place(&mut self, words: &mut [u8]) -> Result<(), Error> {
        self.idle().transfer_in_place(words)
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.idle();
        Ok(())
    }
}

/// The SD card's side of the bus.
pub struct SdDevice {
    bus: SharedBus,
    device: RefCellDevice<'static, Bus, Output<'static>, Delay>,
}

impl SdDevice {
    pub fn new(bus: SharedBus, cs: Output<'static>) -> Self {
        let device = RefCellDevice::new(bus, cs, Delay::new()).unwrap();
        Self { bus, device }
    }

    /// Talks to the card slowly enough to initialize it, until [`Self::speed_up`].
    pub fn slow_down(&mut self) {
        self.bus.borrow_mut().sd_frequency = SD_INIT_FREQUENCY;
    }

    /// To be called when the card is initialized.
    pub fn speed_up(&mut self) {
        self.bus.borrow_mut().sd_frequency = SD_FREQUENCY;
    }

    /// Puts the card in SPI mode, so it ignores the bus while deselected. Returns whether a card
    /// answered. Quick when there's no card, unlike embedded-sdmmc's own initialization.
    pub fn reset(&mut self) -> bool {
        let delay = Delay::new();
        for _ in 0..RESET_ATTEMPTS {
            {
                // At least 74 clocks with CS high, to wake the card up.
                let mut bus = self.bus.borrow_mut();
                bus.select_sd();
                if bus.write(&[0xFF; 10]).is_err() {
                    return false;
                }
            }
            let mut response = [0xFF; MAX_RESPONSE_DELAY];
            let answered = self
                .transaction(&mut [
                    Operation::Write(&CMD0),
                    Operation::TransferInPlace(&mut response),
                ])
                .is_ok()
                && response.iter().find(|&&byte| byte & 0x80 == 0) == Some(&R1_IDLE);
            if answered {
                return true;
            }
            delay.delay_millis(1);
        }
        false
    }
}

impl ErrorType for SdDevice {
    type Error = <RefCellDevice<'static, Bus, Output<'static>, Delay> as ErrorType>::Error;
}

impl SpiDevice for SdDevice {
    fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Self::Error> {
        self.bus.borrow_mut().select_sd();
        self.device.transaction(operations)
    }
}

/// The screen's side of the bus.
pub struct ScreenInterface {
    bus: SharedBus,
    /// Low for commands, high for data.
    dc: Output<'static>,
}

impl ScreenInterface {
    pub fn new(bus: SharedBus, dc: Output<'static>) -> Self {
        Self { bus, dc }
    }
}

impl Interface for ScreenInterface {
    type Word = u8;
    type Error = Error;

    const KIND: InterfaceKind = InterfaceKind::Serial4Line;

    fn send_command(&mut self, command: u8, args: &[u8]) -> Result<(), Error> {
        let mut bus = self.bus.borrow_mut();
        bus.select_screen();
        self.dc.set_low();
        bus.write(&[command])?;
        self.dc.set_high();
        if !args.is_empty() {
            bus.write(args)?;
        }
        Ok(())
    }

    fn send_pixels<const N: usize>(
        &mut self,
        pixels: impl IntoIterator<Item = [u8; N]>,
    ) -> Result<(), Error> {
        let mut bus = self.bus.borrow_mut();
        let mut pixels = pixels.into_iter();
        loop {
            // This fills one buffer while the other one is being sent.
            let mut buffer = bus.take_buffer();
            let (chunks, _) = buffer.as_mut_slice().as_chunks_mut::<N>();
            let capacity = chunks.len();
            let mut count = 0;
            for (chunk, pixel) in chunks.iter_mut().zip(&mut pixels) {
                *chunk = pixel;
                count += 1;
            }
            bus.send(buffer, count * N)?;
            if count < capacity {
                return Ok(());
            }
        }
    }

    fn send_repeated_pixel<const N: usize>(
        &mut self,
        pixel: [u8; N],
        count: u32,
    ) -> Result<(), Error> {
        self.send_pixels(core::iter::repeat_n(pixel, count as usize))
    }
}
