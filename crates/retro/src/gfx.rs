use board::BoardScreen;
use embedded_graphics::{draw_target::DrawTarget, geometry::OriginDimensions};

pub struct Gfx(BoardScreen);

impl Gfx {
    pub fn new(screen: BoardScreen) -> Self {
        Self(screen)
    }
}

impl OriginDimensions for Gfx {
    fn size(&self) -> embedded_graphics::prelude::Size {
        self.0.size()
    }
}

impl DrawTarget for Gfx {
    type Color = <BoardScreen as DrawTarget>::Color;
    type Error = <BoardScreen as DrawTarget>::Error;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = embedded_graphics::prelude::Pixel<Self::Color>>,
    {
        self.0.draw_iter(pixels)
    }

    fn fill_contiguous<I>(
        &mut self,
        area: &embedded_graphics::primitives::Rectangle,
        colors: I,
    ) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Self::Color>,
    {
        self.0.fill_contiguous(area, colors)
    }

    fn fill_solid(
        &mut self,
        area: &embedded_graphics::primitives::Rectangle,
        color: Self::Color,
    ) -> Result<(), Self::Error> {
        self.0.fill_solid(area, color)
    }

    fn clear(&mut self, color: Self::Color) -> Result<(), Self::Error> {
        self.0.clear(color)
    }
}
