//! Softbuffer backend — shows the engine's CPU frame via winit + softbuffer.
//!
//! Software-present only (softbuffer is a CPU-framebuffer→window blitter; it has
//! no GPU device, so it cannot host the hardware renderer). The shared
//! [`Frame`](crate::frame::Frame) owns the pixels + wipe; this backend scales the
//! frame's `front` into softbuffer's persistent buffer, which is the size of the
//! window, and presents. `u32`-only.

use std::num::NonZeroU32;
use std::sync::Arc;

use pic_data::PixelFmt;
use softbuffer::{AlphaMode, Context, Pixel, Surface};
use winit::window::{Fullscreen, Window};

use crate::backend::{Backend, RenderKind, SoftwarePresent};

#[inline(always)]
fn nz(v: u32) -> NonZeroU32 {
    NonZeroU32::new(v).unwrap_or(NonZeroU32::new(1).unwrap())
}

/// Softbuffer backend. The `Context` is leaked (`Box::leak`) to satisfy
/// `Surface`'s `&Context` borrow — one backend for the process lifetime. `u32`-
/// only; the `P` parameter (always `u32` here) keeps `ActiveBackend<P>` uniform.
pub struct SoftbufferBackend<P: PixelFmt> {
    surface: Surface<Arc<Window>, Arc<Window>>,
    window: Arc<Window>,
    /// Buffer dimensions the surface is configured for.
    size: (u32, u32),
    _p: std::marker::PhantomData<P>,
}

impl<P: PixelFmt> SoftbufferBackend<P> {
    pub(crate) fn new(window: Arc<Window>) -> Self {
        let ctx: &'static Context<Arc<Window>> = Box::leak(Box::new(
            Context::new(window.clone()).expect("failed to create softbuffer context"),
        ));
        let surface =
            Surface::new(ctx, window.clone()).expect("failed to create softbuffer surface");
        Self {
            surface,
            window,
            size: (0, 0),
            _p: std::marker::PhantomData,
        }
    }

    /// Configure the surface to `w`×`h`. `AlphaMode::Ignored` is preferred so
    /// undrawn alpha bytes don't trip softbuffer's `Opaque` debug check; falls
    /// back to `Opaque` where `Ignored` is unsupported (e.g. Core Graphics).
    fn configure_surface(&mut self, w: u32, h: u32) {
        if self.size == (w, h) {
            return;
        }
        let mode = if self.surface.supports_alpha_mode(AlphaMode::Ignored) {
            AlphaMode::Ignored
        } else {
            AlphaMode::Opaque
        };
        self.surface
            .configure(nz(w), nz(h), mode)
            .expect("failed to configure softbuffer surface");
        self.size = (w, h);
    }
}

impl<P: PixelFmt> Backend for SoftbufferBackend<P> {
    fn window_size(&self) -> (u32, u32) {
        let s = self.window.inner_size();
        (s.width, s.height)
    }

    fn set_fullscreen(&mut self, mode: u8) {
        let fs = match mode {
            1 => Some(Fullscreen::Borderless(None)),
            2 => self
                .window
                .current_monitor()
                .or_else(|| self.window.primary_monitor())
                .and_then(|m| m.video_modes().next())
                .map(Fullscreen::Exclusive),
            _ => None,
        };
        self.window.set_fullscreen(fs);
    }

    fn supports(&self, kind: RenderKind) -> bool {
        kind == RenderKind::Software
    }
}

impl<P: PixelFmt> SoftwarePresent<P> for SoftbufferBackend<P> {
    fn present(&mut self, front: &[P], w: u32, h: u32) {
        debug_assert_eq!(size_of::<P>(), 4, "softbuffer is u32-only");
        // softbuffer shows the buffer as it is, so it has to fill the window
        let window = self.window.inner_size();
        let (out_w, out_h) = (window.width.max(1), window.height.max(1));
        self.configure_surface(out_w, out_h);
        let mut buf = self.surface.next_buffer().expect("softbuffer next_buffer");
        let stride = buf.byte_stride().get() as usize / size_of::<Pixel>();
        let dst = as_u32_mut(buf.pixels());
        // SAFETY: P == u32 (asserted), and `front` is tight `w*h`.
        let src: &[u32] =
            unsafe { std::slice::from_raw_parts(front.as_ptr().cast::<u32>(), front.len()) };
        // The surface may be padded (stride >= width)
        scale_nearest(
            src,
            (w as usize, h as usize),
            dst,
            (out_w as usize, out_h as usize),
            stride,
        );
        buf.present().expect("failed to present softbuffer");
    }
}

/// Scale the tightly packed `src` to fill `dst`, whose rows are `stride` apart.
fn scale_nearest(
    src: &[u32],
    (src_w, src_h): (usize, usize),
    dst: &mut [u32],
    (dst_w, dst_h): (usize, usize),
    stride: usize,
) {
    let mut last = None;
    for y in 0..dst_h {
        let from = y * src_h / dst_h;
        let start = y * stride;
        if last == Some(from) {
            // The same row again, already scaled
            dst.copy_within(start - stride..start - stride + dst_w, start);
            continue;
        }
        last = Some(from);
        let row = &src[from * src_w..(from + 1) * src_w];
        let out = &mut dst[start..start + dst_w];
        if src_w == dst_w {
            out.copy_from_slice(row);
        } else {
            for (x, pixel) in out.iter_mut().enumerate() {
                *pixel = row[x * src_w / dst_w];
            }
        }
    }
}

/// Reinterpret a `&mut [Pixel]` as `&mut [u32]`.
///
/// # Safety
/// `Pixel` is `#[repr(C, align(4))]` (four `u8`s) — size/align identical to
/// `u32`, length and layout preserved.
#[inline(always)]
fn as_u32_mut(pixels: &mut [Pixel]) -> &mut [u32] {
    let len = pixels.len();
    let ptr = pixels.as_mut_ptr().cast::<u32>();
    // SAFETY: layout-identical (see above).
    unsafe { std::slice::from_raw_parts_mut(ptr, len) }
}

#[cfg(test)]
mod tests {
    use super::scale_nearest;

    #[test]
    fn scaling_fills_the_window_and_leaves_the_padding() {
        let mut dst = [0; 20];
        scale_nearest(&[1, 2, 3, 4], (2, 2), &mut dst, (4, 4), 5);
        assert_eq!(
            dst,
            [1, 1, 2, 2, 0, 1, 1, 2, 2, 0, 3, 3, 4, 4, 0, 3, 3, 4, 4, 0]
        );
    }

    #[test]
    fn scaling_down_stays_in_bounds() {
        let mut dst = [0; 2];
        scale_nearest(&[1, 2, 3, 4, 5, 6, 7, 8, 9], (3, 3), &mut dst, (2, 1), 2);
        assert_eq!(dst, [1, 2]);
    }
}
