use embedded_graphics_core::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Size},
    primitives::Rectangle,
};
use esp_hal::{delay::Delay, gpio::Output};
use mipidsi::{
    Builder, Display,
    models::ILI9341Rgb565,
    options::{ColorOrder::Rgb, Orientation, Rotation::Deg270},
};

use crate::bus::ScreenInterface;

type Panel = Display<ScreenInterface, ILI9341Rgb565, Output<'static>>;

/// Drawing returns while the last pixels are still being sent.
pub struct Screen {
    display: Panel,
}

impl Screen {
    pub(crate) fn new(interface: ScreenInterface, rst: Output<'static>) -> Self {
        let display = Builder::new(ILI9341Rgb565, interface)
            .reset_pin(rst)
            .display_size(240, 320)
            // The panel is mounted sideways, making the screen 320×240 landscape.
            .orientation(Orientation::new().rotate(Deg270))
            .color_order(Rgb)
            .init(&mut Delay::new())
            .expect("screen init failed");

        Self { display }
    }
}

impl OriginDimensions for Screen {
    fn size(&self) -> Size {
        self.display.size()
    }
}

impl DrawTarget for Screen {
    type Color = <Panel as DrawTarget>::Color;
    type Error = <Panel as DrawTarget>::Error;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        self.display.draw_iter(pixels)
    }

    fn fill_contiguous<I>(&mut self, area: &Rectangle, colors: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Self::Color>,
    {
        self.display.fill_contiguous(area, colors)
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Self::Color) -> Result<(), Self::Error> {
        self.display.fill_solid(area, color)
    }

    fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
        self.display.clear(color)
    }
}
