//! Web backend: keeps the engine's finished CPU frame where the page can read it.
//!
//! Software-present only. There's no window: the embedder says how big the
//! display is, and copies [`WebBackend::pixels`] to a canvas after each frame.

use pic_data::PixelFmt;

use crate::backend::{Backend, RenderKind, SoftwarePresent};

pub struct WebBackend<P: PixelFmt> {
    display: (u32, u32),
    frame: Vec<P>,
    size: (u32, u32),
}

impl<P: PixelFmt> WebBackend<P> {
    pub(crate) fn new(display: (u32, u32)) -> Self {
        Self {
            display,
            frame: Vec::new(),
            size: (0, 0),
        }
    }

    /// The last presented frame, tightly packed. A `u32` pixel is `0xAARRGGBB`,
    /// which is B, G, R, A in memory: a canvas needs red and blue swapped.
    pub fn pixels(&self) -> &[P] {
        &self.frame
    }

    /// The last presented frame's width and height.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn set_display_size(&mut self, display: (u32, u32)) {
        self.display = display;
    }
}

impl<P: PixelFmt> Backend for WebBackend<P> {
    fn window_size(&self) -> (u32, u32) {
        self.display
    }

    fn set_fullscreen(&mut self, _mode: u8) {}

    fn supports(&self, kind: RenderKind) -> bool {
        kind == RenderKind::Software
    }
}

impl<P: PixelFmt> SoftwarePresent<P> for WebBackend<P> {
    fn present(&mut self, front: &[P], w: u32, h: u32) {
        self.frame.clear();
        self.frame.extend_from_slice(front);
        self.size = (w, h);
    }
}
