//! Mask-shape golden images (MCP spec FR-MCP-31, region-edit FR-RGN-51, OQ-IMG-07).
//!
//! The rasteriser's output is binary (0 / 255), so decoded pixels must match exactly on every
//! platform. Regenerate with `PF_UPDATE_GOLDENS=1 cargo test -p pf-imaging --test mask_goldens`
//! and review the PNG diff. Inputs are synthetic shapes; no art.

use std::path::PathBuf;

use image::GrayImage;
use pf_imaging::{MaskShape, PixelRect, decode_grey8_png, encode_grey8_png, rasterise_mask};

fn golden_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/goldens/mask")
        .join(format!("{name}.png"))
}

/// Compares decoded pixels with the golden, or rewrites it when `PF_UPDATE_GOLDENS=1`.
fn assert_golden(name: &str, w: u32, h: u32, got: &[u8]) {
    assert_eq!(got.len(), w as usize * h as usize, "{name}: buffer size");
    assert!(
        got.iter().all(|&v| v == 0 || v == 255),
        "{name}: hard edges only"
    );
    let path = golden_path(name);
    if std::env::var("PF_UPDATE_GOLDENS").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let png = encode_grey8_png(w, h, got).expect("encode");
        std::fs::write(&path, png).expect("write golden");
        return;
    }
    let bytes = std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "golden {}: {e} (PF_UPDATE_GOLDENS=1 writes it)",
            path.display()
        )
    });
    let (gw, gh, want) = decode_grey8_png(&bytes).expect("golden is 8-bit grey");
    assert_eq!((gw, gh), (w, h), "{name}: size");
    let bad = got.iter().zip(&want).filter(|(a, b)| a != b).count();
    if bad > 0 {
        let out = std::env::temp_dir().join(format!("pf-mask-golden-{name}.png"));
        let _ = GrayImage::from_raw(w, h, got.to_vec()).map(|i| i.save(&out));
        panic!(
            "{name}: {bad} pixels differ (got written to {})",
            out.display()
        );
    }
}

/// The inner rect the shapes are drawn over: offset from the image origin, so the test also
/// pins the image-px → region-px translation.
fn inner() -> PixelRect {
    PixelRect::new(300, 140, 96, 64)
}

#[test]
fn fr_mcp_31_golden_rect_ellipse_polygon() {
    let r = inner();
    let shapes = [
        MaskShape::Rect {
            x: 304.0,
            y: 146.0,
            w: 20.0,
            h: 30.0,
        },
        MaskShape::Ellipse {
            cx: 350.0,
            cy: 160.0,
            rx: 18.5,
            ry: 11.25,
        },
        // A triangle that pokes out of the rect at the bottom right (clipped).
        MaskShape::Polygon {
            points: vec![(360.0, 180.0), (410.0, 190.0), (370.0, 220.0)],
        },
    ];
    let m = rasterise_mask(r, &shapes, false).expect("rasterise");
    assert_golden("shapes", r.width, r.height, &m);
}

#[test]
fn fr_mcp_31_golden_inverted() {
    let r = inner();
    let shapes = [MaskShape::Ellipse {
        cx: 348.0,
        cy: 172.0,
        rx: 30.0,
        ry: 20.0,
    }];
    let m = rasterise_mask(r, &shapes, true).expect("rasterise");
    assert_golden("inverted", r.width, r.height, &m);
}

#[test]
fn fr_mcp_31_golden_self_intersecting_polygon() {
    // A five-point star drawn in one stroke: non-zero winding fills its centre too.
    let r = inner();
    let (cx, cy, rad) = (348.0_f64, 172.0_f64, 30.0_f64);
    let points = (0..5)
        .map(|i| {
            let a = -std::f64::consts::FRAC_PI_2 + f64::from(i * 2) * std::f64::consts::TAU / 5.0;
            (cx + rad * a.cos(), cy + rad * a.sin())
        })
        .collect();
    let m = rasterise_mask(r, &[MaskShape::Polygon { points }], false).expect("rasterise");
    // The centre pixel is inside (winding 2), not a hole as even-odd would make it.
    let (lx, ly) = (48usize, 32usize);
    assert_eq!(m[ly * r.width as usize + lx], 255, "star centre is filled");
    assert_golden("star", r.width, r.height, &m);
}
