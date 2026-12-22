//! FR-EXP-36, 38, 39 at pixel level. The goldens through `export_start` are in pf-core.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::{DynamicImage, Rgba, RgbaImage};

use super::*;
use crate::compose::{Layer, Placement};
use crate::decode_rgb8_with_alpha;

/// A red disc with a soft rim (alpha 255 → 0 over 4 px). The colour under alpha 0 is a loud
/// green, so any use of it shows.
fn token(size: u32) -> RgbaImage {
    let c = f64::from(size) / 2.0;
    RgbaImage::from_fn(size, size, |x, y| {
        let d = (f64::from(x) + 0.5 - c).hypot(f64::from(y) + 0.5 - c);
        match (((c - 8.0 - d) / 4.0).clamp(0.0, 1.0) * 255.0).round() as u8 {
            0 => Rgba([0, 255, 0, 0]),
            a => Rgba([200, 40, (x * 2 % 80) as u8, a]),
        }
    })
}

fn save(dir: &Path, name: &str, img: &RgbaImage) -> PathBuf {
    let path = dir.join(name);
    img.save(&path).unwrap();
    path
}

fn patch(img: RgbaImage, x: i64, y: i64) -> Layer {
    let (w, h) = img.dimensions();
    Layer {
        image: Arc::new(img),
        placement: Placement::at(x, y, w, h),
        opacity: 1.0,
        visible: true,
    }
}

fn stack(path: &Path, layers: &[Layer]) -> LayerStack {
    let (rgb, _) = decode_rgb8_with_alpha(path).unwrap();
    LayerStack::new(Arc::new(rgb), layers).unwrap()
}

fn export(path: &Path, layers: &[Layer], strip_h: u32) -> Result<RgbaImage, EncodeError> {
    flatten_full_rgba(&stack(path, layers), strip_h, RgbaRows::open(path)?, |_| {
        Ok(())
    })
}

fn outside(path: &Path, layers: &[Layer]) -> bool {
    edits_outside_outline(&stack(path, layers), RgbaRows::open(path).unwrap()).unwrap()
}

#[test]
fn fr_exp_36_without_patches_the_pixels_are_the_files_own() {
    let dir = tempfile::tempdir().unwrap();
    let img = token(100);
    let png = save(dir.path(), "a.png", &img);
    let webp = dir.path().join("a.webp");
    DynamicImage::ImageRgba8(img.clone())
        .save_with_format(&webp, image::ImageFormat::WebP)
        .unwrap();
    for path in [&png, &webp] {
        for strip_h in [1, 7, 512] {
            // The colour under alpha 0 too: nothing is rounded or cleared.
            assert!(
                export(path, &[], strip_h).unwrap() == img,
                "{} in strips of {strip_h}",
                path.display()
            );
        }
    }
    let grey = dir.path().join("la.png");
    image::GrayAlphaImage::from_pixel(5, 3, image::LumaA([77, 40]))
        .save(&grey)
        .unwrap();
    let out = export(&grey, &[], 512).unwrap();
    assert!(out.pixels().all(|p| p.0 == [77, 77, 77, 40]));
}

#[test]
fn fr_exp_39_the_decode_notes_transparency_and_how_it_reads_again() {
    let dir = tempfile::tempdir().unwrap();
    let info = |name: &str, img: DynamicImage| {
        let path = dir.path().join(name);
        img.save(&path).unwrap();
        decode_rgb8_with_alpha(&path).unwrap().1
    };
    let mut nearly = RgbaImage::from_pixel(9, 9, Rgba([1, 2, 3, 255]));
    let opaque = nearly.clone();
    nearly.put_pixel(8, 8, Rgba([1, 2, 3, 254]));
    let is = |transparent, streamed| crate::AlphaInfo {
        transparent,
        streamed,
    };
    assert_eq!(info("a.png", nearly.clone().into()), is(true, true));
    assert_eq!(info("b.png", opaque.clone().into()), is(false, true));
    assert_eq!(info("c.webp", nearly.into()), is(true, false));
    assert_eq!(info("d.webp", opaque.clone().into()), is(false, false));
    let rgb = DynamicImage::ImageRgba8(opaque).into_rgb8();
    assert_eq!(info("e.png", rgb.into()), is(false, true));
}

/// A 1×1 interlaced 16-bit PNG: its data is the same as without interlacing, so only the header
/// flag and its checksum change.
fn interlaced_16_bit(px: [u16; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut e = png::Encoder::new(&mut bytes, 1, 1);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Sixteen);
        let data: Vec<u8> = px.iter().flat_map(|v| v.to_be_bytes()).collect();
        e.write_header().unwrap().write_image_data(&data).unwrap();
    }
    // 8 signature + 4 length, then "IHDR" and its 13 bytes, the last being the interlace method.
    bytes[28] = 1;
    let mut crc = u32::MAX;
    for b in &bytes[12..29] {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    bytes[29..33].copy_from_slice(&(!crc).to_be_bytes());
    bytes
}

/// Both reads narrow 16-bit channels alike; otherwise the file would look changed.
#[test]
fn fr_exp_39_an_interlaced_16_bit_png_reads_the_same_twice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("i.png");
    std::fs::write(&path, interlaced_16_bit([0x12FE, 0x80FF, 0xC8F0, 0x90FE])).unwrap();
    let (_, info) = decode_rgb8_with_alpha(&path).unwrap();
    assert!(info.transparent && !info.streamed);
    let own = image::open(&path).unwrap().into_rgba8();
    assert_eq!(export(&path, &[], 512).unwrap(), own);
}

#[test]
fn fr_exp_39_a_file_changed_since_the_decode_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = save(dir.path(), "a.png", &token(64));
    let s = stack(&path, &[]);
    let read =
        || flatten_full_rgba(&s, 512, RgbaRows::open(&path).unwrap(), |_| Ok(())).unwrap_err();
    let refused = |e: EncodeError| matches!(e, EncodeError::BaseUnreadable(_));
    // Another size, the same size with other pixels, and no file at all.
    token(65).save(&path).unwrap();
    assert!(refused(read()));
    let mut other = token(64);
    other.put_pixel(32, 32, Rgba([0, 0, 0, 255]));
    other.save(&path).unwrap();
    assert!(refused(read()));
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        RgbaRows::open(&path),
        Err(EncodeError::BaseUnreadable(_))
    ));
}

/// FR-EXP-38: the exported pixel over the flatten colour is the flatten's, when a colour for that
/// exists; the alpha is always the base's.
#[test]
fn fr_exp_38_a_partly_transparent_pixel_gives_back_the_flatten_over_grey() {
    for a in 1..=254u8 {
        for c in (0..=255u8).step_by(5) {
            let flat = flatten_px([c, 255 - c, c / 2, a]);
            let px = joined([9, 9, 9, a], [1, 1, 1], flat);
            assert_eq!(px[3], a);
            assert_eq!(flatten_px(px), flat, "alpha {a}, colour {c}");
        }
    }
    // No colour at alpha 51 shows as white over grey: the nearest is white itself.
    assert_eq!(
        joined([9, 9, 9, 51], [1, 1, 1], [255; 3]),
        [255, 255, 255, 51]
    );
    assert_eq!(joined([9, 9, 9, 51], [1, 1, 1], [0; 3]), [0, 0, 0, 51]);
}

#[test]
fn fr_exp_38_an_edit_never_changes_the_alpha() {
    let dir = tempfile::tempdir().unwrap();
    let img = token(96);
    let path = save(dir.path(), "a.png", &img);
    // Opaque blue over the right half, rim and background included.
    let edit = patch(
        RgbaImage::from_pixel(48, 96, Rgba([20, 60, 220, 255])),
        48,
        0,
    );
    let out = export(&path, &[edit], 512).unwrap();
    for ((x, y, got), was) in out.enumerate_pixels().zip(img.pixels()) {
        assert_eq!(got.0[3], was.0[3], "alpha at {x},{y}");
        match was.0[3] {
            _ if x < 48 => assert_eq!(got, was, "outside the edit at {x},{y}"),
            0 => assert_eq!(got, was, "transparent at {x},{y}"),
            255 => assert_eq!(got.0, [20, 60, 220, 255], "inside at {x},{y}"),
            _ => {}
        }
    }
}

#[test]
fn fr_exp_38_only_clear_content_outside_the_outline_warns() {
    let dir = tempfile::tempdir().unwrap();
    // Opaque in the middle 64 × 64 px, transparent around it.
    let img = RgbaImage::from_fn(128, 128, |x, y| {
        let inside = (32..96).contains(&x) && (32..96).contains(&y);
        Rgba([200, 40, 40, if inside { 255 } else { 0 }])
    });
    let path = save(dir.path(), "a.png", &img);
    let solid = |w, h, px| RgbaImage::from_pixel(w, h, Rgba(px));
    let blue = [20, 60, 220, 255];
    assert!(!outside(&path, &[]));
    assert!(
        !outside(&path, &[patch(solid(64, 64, blue), 32, 32)]),
        "inside"
    );
    assert!(
        !outside(&path, &[patch(solid(68, 68, blue), 30, 30)]),
        "a 2 px ring around the outline"
    );
    assert!(
        !outside(&path, &[patch(solid(120, 120, [150, 110, 128, 255]), 4, 4)]),
        "grey with some noise"
    );
    assert!(
        !outside(&path, &[patch(solid(120, 120, [255, 0, 0, 20]), 4, 4)]),
        "a feather too faint to see"
    );
    assert!(
        outside(&path, &[patch(solid(40, 20, blue), 80, 50)]),
        "crosses"
    );
    // Off a block edge, partly outside the image, and after 512 rows of nothing.
    assert!(outside(&path, &[patch(solid(30, 30, blue), 113, 117)]));
    let tall = RgbaImage::from_pixel(20, 900, Rgba([1, 2, 3, 0]));
    let tall = save(dir.path(), "tall.png", &tall);
    assert!(outside(&tall, &[patch(solid(12, 12, blue), 3, 850)]));
    // A later edit that paints the part grey again: nothing is lost.
    let cover = patch(solid(60, 40, [128, 128, 128, 255]), 96, 40);
    assert!(!outside(
        &path,
        &[patch(solid(40, 20, blue), 80, 50), cover]
    ));
}
