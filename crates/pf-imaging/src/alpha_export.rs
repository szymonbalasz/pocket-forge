//! Exports that keep transparency (FR-EXP-36, 38, 39). The compositor stays as it is: the stack
//! is flattened to RGB8 over the flatten colour, and the base file's own alpha is joined on
//! afterwards, strip by strip. Transparency comes from the base image alone, because the provider
//! only ever sees it over mid grey: a patch can't say what is transparent.

use image::RgbaImage;

use crate::alpha::{FLATTEN_BG, flatten_px};
use crate::compose::{LayerStack, PixelRect, STRIP_H, StripFlattener, compose_rect, try_vec};
use crate::encode::{EncodeError, RgbaRowSource, RgbaStrip};
use crate::rgba_rows::RgbaRows;

/// Side of the blocks [`edits_outside_outline`] looks at, aligned to the image. A block counts
/// only when it is transparent everywhere, so a thin ring around the outline never warns.
const BLOCK: usize = 8;
/// A pixel is clearly not the flatten colour when a channel is further than this from it: wide
/// enough for the noise and the colour match of a patch that left the background grey.
const OUTSIDE_LEVELS: u8 = 24;

/// The colour `c` of a pixel with alpha `a` (1–254) that shows as `flat` over the flatten colour
/// `bg`: the inverse of `flatten_px`, clamped.
fn without_grey(flat: u8, a: u8, bg: u8) -> u8 {
    let (flat, a, bg) = (i32::from(flat), i32::from(a), i32::from(bg));
    ((flat * 255 - bg * (255 - a) + a / 2) / a).clamp(0, 255) as u8
}

/// One exported pixel (FR-EXP-36, 38). `base`: the file's own; `base_flat`: the same over the
/// flatten colour; `flat`: the flattened stack's.
fn joined(base: [u8; 4], base_flat: [u8; 3], flat: [u8; 3]) -> [u8; 4] {
    let a = base[3];
    // No edit here, or nothing to see: the file's own pixel, with no rounding.
    if a == 0 || flat == base_flat {
        return base;
    }
    if a == 255 {
        return [flat[0], flat[1], flat[2], 255];
    }
    [
        without_grey(flat[0], a, FLATTEN_BG[0]),
        without_grey(flat[1], a, FLATTEN_BG[1]),
        without_grey(flat[2], a, FLATTEN_BG[2]),
        a,
    ]
}

fn changed() -> EncodeError {
    EncodeError::BaseUnreadable("the image changed on disk since it was loaded".into())
}

/// The flatten of a stack with its base image's alpha, as straight RGBA8 strips.
pub struct AlphaFlattener<'s> {
    stack: &'s LayerStack,
    flat: StripFlattener<'s>,
    rows: RgbaRows,
    strip_h: u32,
    /// The base file's rows, overwritten in place with the exported ones.
    buf: Vec<u8>,
}

impl<'s> AlphaFlattener<'s> {
    /// `rows`: the file the stack's base was decoded from, from its first row.
    pub fn new(stack: &'s LayerStack, strip_h: u32, rows: RgbaRows) -> Result<Self, EncodeError> {
        if rows.dimensions() != stack.dimensions() {
            return Err(changed());
        }
        Ok(AlphaFlattener {
            stack,
            flat: StripFlattener::new(stack, strip_h)?,
            rows,
            strip_h,
            buf: Vec::new(),
        })
    }
}

impl RgbaRowSource for AlphaFlattener<'_> {
    fn dimensions(&self) -> (u32, u32) {
        self.stack.dimensions()
    }

    fn next_rows(&mut self) -> Result<Option<RgbaStrip<'_>>, EncodeError> {
        let Some(strip) = self.flat.next_strip()? else {
            return Ok(None);
        };
        self.rows.next_band(self.strip_h, &mut self.buf)?;
        let start = strip.y as usize * strip.width as usize * 3;
        let base = &self.stack.base().as_raw()[start..start + strip.rgb.len()];
        for ((px, base_flat), flat) in self
            .buf
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(base.as_chunks::<3>().0)
            .zip(strip.rgb.as_chunks::<3>().0)
        {
            // The file must still be the image the stack was built on (FR-EXP-39).
            if flatten_px(*px) != *base_flat {
                return Err(changed());
            }
            *px = joined(*px, *base_flat, *flat);
        }
        Ok(Some(RgbaStrip {
            y: strip.y,
            width: strip.width,
            height: strip.height,
            rgba: &self.buf,
        }))
    }
}

/// [`AlphaFlattener`] into one buffer (the WebP and rescale path, FR-EXP-09). `on_strip` runs
/// after each strip with the rows done so far; an error stops it (cancel).
pub fn flatten_full_rgba(
    stack: &LayerStack,
    strip_h: u32,
    rows: RgbaRows,
    mut on_strip: impl FnMut(u32) -> Result<(), EncodeError>,
) -> Result<RgbaImage, EncodeError> {
    let (width, height) = stack.dimensions();
    let row = width as usize * 4;
    let mut out = try_vec(row * height as usize)?;
    let mut source = AlphaFlattener::new(stack, strip_h, rows)?;
    while let Some(s) = source.next_rows()? {
        let start = s.y as usize * row;
        out[start..start + s.rgba.len()].copy_from_slice(s.rgba);
        on_strip(s.y + s.height)?;
    }
    RgbaImage::from_raw(width, height, out).ok_or(EncodeError::OutOfMemory)
}

/// FR-EXP-38: whether the stack's patches draw something clearly visible where the base image is
/// transparent, which an export that keeps transparency leaves out. `rows`: the base file, from
/// its first row.
pub fn edits_outside_outline(stack: &LayerStack, mut rows: RgbaRows) -> Result<bool, EncodeError> {
    if rows.dimensions() != stack.dimensions() {
        return Err(changed());
    }
    let Some(edited) = stack.drawn_bounds() else {
        return Ok(false);
    };
    let (w, h) = stack.dimensions();
    let block = BLOCK as u32;
    // Whole blocks: start on a block edge. STRIP_H is a multiple of BLOCK.
    let x0 = edited.x / block * block;
    let width = edited.x + edited.width - x0;
    let end = edited.y + edited.height;
    let mut base = Vec::new();
    let mut y = 0;
    while y < end.min(h) {
        let n = rows.next_band(STRIP_H, &mut base)?;
        if y + n > edited.y {
            let flat = compose_rect(stack, PixelRect::new(x0, y, width, n))?;
            for by in (0..n).step_by(BLOCK) {
                for bx in (0..width).step_by(BLOCK) {
                    let (bw, bh) = (block.min(width - bx), block.min(n - by));
                    let mut visible = 0;
                    let transparent = (by..by + bh).all(|py| {
                        (bx..bx + bw).all(|px| {
                            let i = (py as usize * w as usize + (x0 + px) as usize) * 4;
                            let far = flat
                                .get_pixel(px, py)
                                .0
                                .iter()
                                .zip(FLATTEN_BG)
                                .any(|(c, bg)| c.abs_diff(bg) > OUTSIDE_LEVELS);
                            visible += u32::from(far);
                            base[i + 3] == 0
                        })
                    });
                    if transparent && visible * 2 >= block * block {
                        return Ok(true);
                    }
                }
            }
        }
        y += n;
    }
    Ok(false)
}

#[cfg(test)]
#[path = "alpha_export_tests.rs"]
mod tests;
