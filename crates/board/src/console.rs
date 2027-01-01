//! Sends the log to the serial monitor, over whichever of the board's two ports is in use.

use embedded_io::{ErrorType, Write};
use esp_hal::Blocking;
use esp_hal::gpio::interconnect::PeripheralOutput;
use esp_hal::peripherals::{UART0, USB_DEVICE};
use esp_hal::uart::UartTx;
use esp_hal::usb::usb_serial_jtag::{UsbSerialJtag, UsbSerialJtagPin, UsbSerialJtagTx};
use static_cell::StaticCell;

struct Console {
    usb: UsbSerialJtagTx<'static, Blocking>,
    uart: UartTx<'static, Blocking>,
}

/// Installs the logger, filtered by `ESP_LOG` at build time. Panics if called more than once.
pub fn init(
    usb: USB_DEVICE<'static>,
    usb_dp: impl UsbSerialJtagPin + 'static,
    usb_dm: impl UsbSerialJtagPin + 'static,
    uart: UART0<'static>,
    uart_tx: impl PeripheralOutput<'static>,
) {
    let (_, usb) = UsbSerialJtag::new(usb, usb_dp, usb_dm, Default::default())
        .expect("invalid USB config")
        .split();
    let uart = UartTx::new(uart, Default::default())
        .expect("invalid UART config")
        .with_tx(uart_tx);

    static CONSOLE: StaticCell<Console> = StaticCell::new();
    esp_log::init(CONSOLE.init(Console { usb, uart }));
}

/// Whether a host was ever connected to the USB port: it sends a start-of-frame every
/// millisecond, and the flag for it is never cleared.
fn usb_connected() -> bool {
    USB_DEVICE::regs().int_raw().read().sof().bit_is_set()
}

impl ErrorType for Console {
    type Error = core::convert::Infallible;
}

/// Output that can't be sent is dropped, e.g. when nothing reads the USB port.
impl Write for Console {
    fn write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
        let written = if usb_connected() {
            self.usb.write(bytes).ok()
        } else {
            self.uart.write(bytes).ok()
        };
        Ok(written.unwrap_or(bytes.len()))
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        if usb_connected() {
            self.usb.flush().ok();
        } else {
            self.uart.flush().ok();
        }
        Ok(())
    }
}
