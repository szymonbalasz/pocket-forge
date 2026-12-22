//! A file's own RGBA8 rows, read again for one export that keeps transparency (FR-EXP-39): the
//! decoded original an open project holds is RGB8 over the flatten colour. A non-interlaced PNG
//! is streamed; a WebP or an interlaced PNG is decoded whole, for the export only. Buffers are
//! reserved fallibly (FR-EXP-23).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use image::ImageDecoder;

use crate::compose::try_vec;
use crate::encode::EncodeError;
use crate::probe::{ImageFormat, probe_file};
use crate::rgb_source::{decode_whole, png_reader, whole_reader};

enum Src {
    Stream(Box<png::Reader<BufReader<File>>>),
    /// The whole image in the file's own channels.
    Whole(Vec<u8>),
}

/// RGBA8 rows of an image file, top to bottom.
pub struct RgbaRows {
    width: u32,
    height: u32,
    /// The next row.
    y: u32,
    color: png::ColorType,
    src: Src,
}

fn unreadable(e: impl std::fmt::Display) -> EncodeError {
    EncodeError::BaseUnreadable(e.to_string())
}

impl RgbaRows {
    pub fn open(path: &Path) -> Result<Self, EncodeError> {
        let info = probe_file(path).map_err(unreadable)?;
        let (width, height) = (info.width, info.height);
        if info.format == ImageFormat::Png {
            let reader = png_reader(path).map_err(unreadable)?;
            if !reader.info().interlaced {
                let (color, _) = reader.output_color_type();
                return Ok(RgbaRows {
                    width,
                    height,
                    y: 0,
                    color,
                    src: Src::Stream(Box::new(reader)),
                });
            }
        }
        let (color, buf) = decode_whole_fallibly(path)?;
        Ok(RgbaRows {
            width,
            height,
            y: 0,
            color,
            src: Src::Whole(buf),
        })
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Fills `out` with the next `rows` rows (fewer at the end of the image) as RGBA8 and returns
    /// how many it read.
    pub fn next_band(&mut self, rows: u32, out: &mut Vec<u8>) -> Result<u32, EncodeError> {
        let rows = rows.min(self.height - self.y);
        let w = self.width as usize;
        out.clear();
        out.try_reserve_exact(w * rows as usize * 4)
            .map_err(|_| EncodeError::OutOfMemory)?;
        match &mut self.src {
            Src::Stream(reader) => {
                for _ in 0..rows {
                    let row = reader
                        .next_row()
                        .map_err(unreadable)?
                        .ok_or_else(|| unreadable("the image data is truncated"))?;
                    push_rgba(out, row.data(), self.color)?;
                }
            }
            Src::Whole(buf) => {
                let stride = w * self.color.samples();
                let start = self.y as usize * stride;
                let band = buf
                    .get(start..start + rows as usize * stride)
                    .ok_or_else(|| unreadable("the image data is truncated"))?;
                push_rgba(out, band, self.color)?;
            }
        }
        self.y += rows;
        Ok(rows)
    }
}

/// The whole file in 8-bit channels, through the decoder `RgbSource` uses, so both reads give the
/// same pixels.
fn decode_whole_fallibly(path: &Path) -> Result<(png::ColorType, Vec<u8>), EncodeError> {
    use image::ColorType as C;
    let decoder = whole_reader(path)
        .map_err(unreadable)?
        .into_decoder()
        .map_err(unreadable)?;
    let color = match decoder.color_type() {
        C::Rgba8 => png::ColorType::Rgba,
        C::Rgb8 => png::ColorType::Rgb,
        C::La8 => png::ColorType::GrayscaleAlpha,
        C::L8 => png::ColorType::Grayscale,
        // 16-bit interlaced PNG: `image` narrows it, as it did for the RGB8 decode.
        _ => {
            let img = decode_whole(path).map_err(unreadable)?.into_rgba8();
            return Ok((png::ColorType::Rgba, img.into_raw()));
        }
    };
    let len = usize::try_from(decoder.total_bytes()).map_err(|_| EncodeError::OutOfMemory)?;
    let mut buf = try_vec(len)?;
    decoder.read_image(&mut buf).map_err(unreadable)?;
    Ok((color, buf))
}

fn push_rgba(out: &mut Vec<u8>, px: &[u8], color: png::ColorType) -> Result<(), EncodeError> {
    use png::ColorType as C;
    match color {
        C::Rgba => out.extend_from_slice(px),
        C::Rgb => {
            for p in px.as_chunks::<3>().0 {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        C::GrayscaleAlpha => {
            for p in px.as_chunks::<2>().0 {
                out.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
        }
        C::Grayscale => {
            for &g in px {
                out.extend_from_slice(&[g, g, g, 255]);
            }
        }
        C::Indexed => return Err(unreadable("unexpanded palette row")),
    }
    Ok(())
}
