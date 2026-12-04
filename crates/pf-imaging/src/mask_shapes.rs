//! Mask shapes (MCP spec FR-MCP-31, region-edit FR-RGN-51): rect, ellipse and polygon in image
//! px, rasterised on tiny-skia (#32) over a region's inner rect into the canonical region-sized
//! 8-bit grey mask (255 = editable, ADR 0001). Hard edges (no anti-aliasing), clipped to the
//! rect. Pure function on buffers; `pf-core` validates the shapes and owns the errors.

use tiny_skia::{FillRule, Mask, Path, PathBuilder, Rect, Transform};

use crate::compose::{ComposeError, PixelRect};

/// One shape, in image px (the coordinate space of the whole image, not the region).
#[derive(Debug, Clone, PartialEq)]
pub enum MaskShape {
    /// Top-left corner and size.
    Rect { x: f64, y: f64, w: f64, h: f64 },
    /// Centre and radii.
    Ellipse { cx: f64, cy: f64, rx: f64, ry: f64 },
    /// A closed polygon; the non-zero winding rule decides what is inside.
    Polygon { points: Vec<(f64, f64)> },
}

/// A coordinate relative to the rect's origin, as tiny-skia's `f32` (the subtraction is done in
/// `f64`, so large image coordinates keep their precision).
fn local(v: f64, origin: u32) -> f32 {
    (v - f64::from(origin)) as f32
}

/// The shape as a path in rect-local px; `None` when it has no area (zero size, a degenerate
/// polygon). Rects and ellipses are first intersected with a band a little larger than the rect,
/// so very large shapes never reach tiny-skia's "too big for math" guard.
fn path(shape: &MaskShape, rect: PixelRect) -> Option<Path> {
    let (ox, oy) = (rect.x, rect.y);
    // One px of slack around the rect: pixel centres inside the rect are never affected.
    let (lo_x, lo_y) = (-1.0_f64, -1.0_f64);
    let (hi_x, hi_y) = (f64::from(rect.width) + 1.0, f64::from(rect.height) + 1.0);
    match shape {
        MaskShape::Rect { x, y, w, h } => {
            if !(*w > 0.0 && *h > 0.0) {
                return None;
            }
            let l = (x - f64::from(ox)).max(lo_x);
            let t = (y - f64::from(oy)).max(lo_y);
            let r = (x + w - f64::from(ox)).min(hi_x);
            let b = (y + h - f64::from(oy)).min(hi_y);
            let r = Rect::from_ltrb(l as f32, t as f32, r as f32, b as f32)?;
            Some(PathBuilder::from_rect(r))
        }
        MaskShape::Ellipse { cx, cy, rx, ry } => {
            if !(*rx > 0.0 && *ry > 0.0) {
                return None;
            }
            // An ellipse entirely outside the band can't touch the rect.
            let (l, t) = (cx - rx - f64::from(ox), cy - ry - f64::from(oy));
            let (r, b) = (cx + rx - f64::from(ox), cy + ry - f64::from(oy));
            if r < lo_x || b < lo_y || l > hi_x || t > hi_y {
                return None;
            }
            let oval = Rect::from_ltrb(l as f32, t as f32, r as f32, b as f32)?;
            PathBuilder::from_oval(oval)
        }
        MaskShape::Polygon { points } => {
            if points.len() < 3 {
                return None;
            }
            let mut pb = PathBuilder::new();
            pb.move_to(local(points[0].0, ox), local(points[0].1, oy));
            for p in &points[1..] {
                pb.line_to(local(p.0, ox), local(p.1, oy));
            }
            pb.close();
            pb.finish()
        }
    }
}

/// Rasterises `shapes` over `rect` (image px): `rect.width × rect.height` bytes, row-major, each
/// 0 or 255. A pixel is 255 when its centre is inside any shape (shapes are filled one by one and
/// united, so overlapping shapes never cancel). `invert` flips every pixel afterwards. Parts of
/// shapes outside the rect are clipped away. An empty rect gives an empty buffer.
pub fn rasterise_mask(
    rect: PixelRect,
    shapes: &[MaskShape],
    invert: bool,
) -> Result<Vec<u8>, ComposeError> {
    let (w, h) = (rect.width, rect.height);
    if w == 0 || h == 0 {
        return Ok(Vec::new());
    }
    // `Mask::new` fails only for a zero size, handled above.
    let mut mask = Mask::new(w, h).ok_or(ComposeError::OutOfMemory)?;
    for shape in shapes {
        if let Some(p) = path(shape, rect) {
            mask.fill_path(&p, FillRule::Winding, false, Transform::identity());
        }
    }
    let mut out = mask.take();
    // Hard edges: the non-AA scan writes full coverage, but normalise to exactly 0 / 255.
    for v in &mut out {
        let on = *v >= 128;
        *v = if on != invert { 255 } else { 0 };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: u32, y: u32, w: u32, h: u32) -> PixelRect {
        PixelRect::new(x, y, w, h)
    }

    fn on(mask: &[u8]) -> usize {
        mask.iter().filter(|&&v| v == 255).count()
    }

    fn at(mask: &[u8], w: u32, x: u32, y: u32) -> u8 {
        mask[(y * w + x) as usize]
    }

    #[test]
    fn fr_mcp_31_rect_covers_exactly_its_pixels() {
        let r = rect(100, 200, 40, 30);
        let m = rasterise_mask(
            r,
            &[MaskShape::Rect {
                x: 110.0,
                y: 210.0,
                w: 5.0,
                h: 5.0,
            }],
            false,
        )
        .unwrap();
        assert_eq!(m.len(), 40 * 30);
        assert_eq!(on(&m), 25);
        for y in 0..30 {
            for x in 0..40 {
                let inside = (10..15).contains(&x) && (10..15).contains(&y);
                assert_eq!(at(&m, 40, x, y), if inside { 255 } else { 0 }, "({x},{y})");
            }
        }
        assert!(m.iter().all(|&v| v == 0 || v == 255), "hard edges only");
    }

    #[test]
    fn fr_mcp_31_shapes_are_clipped_to_the_rect() {
        let r = rect(10, 10, 20, 20);
        let m = rasterise_mask(
            r,
            &[MaskShape::Rect {
                x: 0.0,
                y: 0.0,
                w: 15.0,
                h: 100.0,
            }],
            false,
        )
        .unwrap();
        // x 10..15 of the image = local columns 0..5, every row.
        assert_eq!(on(&m), 5 * 20);
        let outside = rasterise_mask(
            r,
            &[MaskShape::Ellipse {
                cx: 100.0,
                cy: 100.0,
                rx: 10.0,
                ry: 10.0,
            }],
            false,
        )
        .unwrap();
        assert_eq!(on(&outside), 0);
    }

    #[test]
    fn fr_mcp_31_huge_shapes_cover_everything_without_panicking() {
        let r = rect(5, 5, 16, 16);
        let big = [
            MaskShape::Rect {
                x: -1e6,
                y: -1e6,
                w: 2e6,
                h: 2e6,
            },
            MaskShape::Ellipse {
                cx: 0.0,
                cy: 0.0,
                rx: 1e6,
                ry: 1e6,
            },
        ];
        for s in big {
            let m = rasterise_mask(r, std::slice::from_ref(&s), false).unwrap();
            assert_eq!(on(&m), 256, "{s:?}");
        }
        let poly = MaskShape::Polygon {
            points: vec![(-1e6, -1e6), (1e6, -1e6), (0.0, 1e6)],
        };
        let m = rasterise_mask(r, &[poly], false).unwrap();
        assert_eq!(on(&m), 256);
    }

    #[test]
    fn fr_mcp_31_overlapping_shapes_unite_and_never_cancel() {
        let r = rect(0, 0, 10, 10);
        // Two rects, one wound the other way (a polygon), overlapping in the middle.
        let shapes = [
            MaskShape::Rect {
                x: 0.0,
                y: 0.0,
                w: 6.0,
                h: 10.0,
            },
            MaskShape::Polygon {
                points: vec![(4.0, 0.0), (4.0, 10.0), (10.0, 10.0), (10.0, 0.0)],
            },
        ];
        let m = rasterise_mask(r, &shapes, false).unwrap();
        assert_eq!(on(&m), 100);
        // Two disjoint rects accumulate.
        let two = [
            MaskShape::Rect {
                x: 0.0,
                y: 0.0,
                w: 2.0,
                h: 2.0,
            },
            MaskShape::Rect {
                x: 5.0,
                y: 5.0,
                w: 2.0,
                h: 2.0,
            },
        ];
        assert_eq!(on(&rasterise_mask(r, &two, false).unwrap()), 8);
    }

    #[test]
    fn fr_mcp_31_invert_is_the_exact_complement() {
        let r = rect(3, 4, 32, 24);
        let shapes = [
            MaskShape::Ellipse {
                cx: 19.0,
                cy: 16.0,
                rx: 9.5,
                ry: 6.0,
            },
            MaskShape::Polygon {
                points: vec![(3.0, 4.0), (12.0, 4.0), (3.0, 20.0)],
            },
        ];
        let a = rasterise_mask(r, &shapes, false).unwrap();
        let b = rasterise_mask(r, &shapes, true).unwrap();
        assert!(on(&a) > 0 && on(&b) > 0);
        assert!(a.iter().zip(&b).all(|(x, y)| x ^ y == 255));
    }

    #[test]
    fn fr_mcp_31_shapes_with_no_area_draw_nothing() {
        let r = rect(0, 0, 8, 8);
        let none = [
            MaskShape::Rect {
                x: 1.0,
                y: 1.0,
                w: 0.0,
                h: 5.0,
            },
            MaskShape::Ellipse {
                cx: 4.0,
                cy: 4.0,
                rx: 3.0,
                ry: 0.0,
            },
            MaskShape::Polygon {
                points: vec![(0.0, 0.0), (8.0, 8.0)],
            },
            MaskShape::Polygon {
                points: vec![(0.0, 0.0), (4.0, 4.0), (8.0, 8.0)],
            },
        ];
        assert_eq!(on(&rasterise_mask(r, &none, false).unwrap()), 0);
        assert_eq!(on(&rasterise_mask(r, &[], true).unwrap()), 64);
    }

    #[test]
    fn fr_mcp_31_ellipse_fills_its_area_and_stays_in_its_box() {
        let r = rect(0, 0, 21, 15);
        let m = rasterise_mask(
            r,
            &[MaskShape::Ellipse {
                cx: 10.5,
                cy: 7.5,
                rx: 7.7,
                ry: 4.8,
            }],
            false,
        )
        .unwrap();
        for y in 0..15 {
            for x in 0..21 {
                let v = at(&m, 21, x, y);
                let (dx, dy) = (
                    (f64::from(x) + 0.5 - 10.5) / 7.7,
                    (f64::from(y) + 0.5 - 7.5) / 4.8,
                );
                let d = dx * dx + dy * dy;
                // Well inside → on, well outside → off (the curve is flattened near the edge).
                if d < 0.8 {
                    assert_eq!(v, 255, "({x},{y})");
                }
                if d > 1.2 {
                    assert_eq!(v, 0, "({x},{y})");
                }
            }
        }
        // About π·rx·ry pixels.
        let area = std::f64::consts::PI * 7.7 * 4.8;
        let got = on(&m) as f64;
        assert!((got - area).abs() < area * 0.08, "{got} px vs {area:.1}");
    }
}
