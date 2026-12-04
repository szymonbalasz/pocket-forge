//! `draft.mask{shapes, invert?}` (FR-RGN-51, FR-MCP-31): the agent's mask as shapes in image px,
//! rasterised by pf-imaging over the fitted inner rect (255 = editable, hard edges, clipped).
//!
//! The draft keeps `mask` as raw JSON and parses it here, so a malformed shape is
//! `invalid_input(draft.mask)` and not the dispatcher's generic `invalid_input(input)`.
//!
//! Wire shape (externally tagged, like `mcp_image_get`'s `source`):
//! `{"shapes": [{"rect": {x, y, w, h}}, {"ellipse": {cx, cy, rx, ry}},
//!   {"polygon": {"points": [[x, y], …]}}], "invert": false}`.

use pf_imaging::{MaskShape, PixelRect};
use serde::Deserialize;
use serde_json::Value;

use super::fit::RectPx;
use crate::error::{CoreError, CoreResult, ErrorCode};

pub const FIELD: &str = "draft.mask";
/// At most this many shapes in one mask.
pub const MAX_SHAPES: usize = 64;
/// At most this many points in one polygon.
pub const MAX_POINTS: usize = 1000;
/// Coordinates and sizes are within ± this many px (any image is far smaller).
pub const MAX_COORD: f64 = 1_000_000.0;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum ShapeIn {
    Rect { x: f64, y: f64, w: f64, h: f64 },
    Ellipse { cx: f64, cy: f64, rx: f64, ry: f64 },
    Polygon { points: Vec<[f64; 2]> },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct MaskIn {
    shapes: Vec<ShapeIn>,
    #[serde(default)]
    invert: bool,
}

/// A parsed, checked `draft.mask`.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftMask {
    pub shapes: Vec<MaskShape>,
    pub invert: bool,
}

fn malformed(message: impl Into<String>) -> CoreError {
    CoreError::invalid(FIELD, message)
}

fn coord(v: f64) -> bool {
    v.is_finite() && v.abs() <= MAX_COORD
}

/// A size or radius: finite, not negative (0 is allowed: a shape with no area).
fn size(v: f64) -> bool {
    coord(v) && v >= 0.0
}

/// Parses and checks `draft.mask`. Anything malformed → `invalid_input(draft.mask)`.
pub fn parse(v: &Value) -> CoreResult<DraftMask> {
    let m: MaskIn = serde_json::from_value(v.clone())
        .map_err(|e| malformed(format!("not a valid mask: {e}")))?;
    if m.shapes.is_empty() || m.shapes.len() > MAX_SHAPES {
        return Err(malformed(format!("a mask has 1 to {MAX_SHAPES} shapes")));
    }
    let mut shapes = Vec::with_capacity(m.shapes.len());
    for (i, s) in m.shapes.into_iter().enumerate() {
        let shape = match s {
            ShapeIn::Rect { x, y, w, h } => {
                if !(coord(x) && coord(y) && size(w) && size(h)) {
                    return Err(malformed(format!(
                        "shape {i}: a rect needs finite x, y and a size w, h ≥ 0 (≤ {MAX_COORD} px)"
                    )));
                }
                MaskShape::Rect { x, y, w, h }
            }
            ShapeIn::Ellipse { cx, cy, rx, ry } => {
                if !(coord(cx) && coord(cy) && size(rx) && size(ry)) {
                    return Err(malformed(format!(
                        "shape {i}: an ellipse needs a finite centre and radii rx, ry ≥ 0 (≤ {MAX_COORD} px)"
                    )));
                }
                MaskShape::Ellipse { cx, cy, rx, ry }
            }
            ShapeIn::Polygon { points } => {
                if points.len() < 3 || points.len() > MAX_POINTS {
                    return Err(malformed(format!(
                        "shape {i}: a polygon has 3 to {MAX_POINTS} points"
                    )));
                }
                if !points.iter().all(|[x, y]| coord(*x) && coord(*y)) {
                    return Err(malformed(format!(
                        "shape {i}: polygon points must be finite (≤ {MAX_COORD} px)"
                    )));
                }
                MaskShape::Polygon {
                    points: points.into_iter().map(|[x, y]| (x, y)).collect(),
                }
            }
        };
        shapes.push(shape);
    }
    Ok(DraftMask {
        shapes,
        invert: m.invert,
    })
}

/// FR-RGN-51: the mask over `inner` (the fitted inner rect), `inner.w × inner.h` grey bytes.
/// No pixel set → `mask_empty`, before FR-RGN-03's pipeline (whose `mask_invalid(empty)` is
/// for a mask that is empty only after the resample).
pub fn rasterise(mask: &DraftMask, inner: RectPx) -> CoreResult<Vec<u8>> {
    let rect = PixelRect::new(inner.x, inner.y, inner.w, inner.h);
    let bytes = pf_imaging::rasterise_mask(rect, &mask.shapes, mask.invert)
        .map_err(|e| CoreError::internal(format!("rasterising the mask: {e}")))?;
    if !bytes.iter().any(|&v| v > 0) {
        return Err(CoreError::new(
            ErrorCode::MaskEmpty,
            "the mask shapes cover nothing inside the region",
        )
        .with_field(FIELD));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn bad(v: Value) {
        let e = parse(&v).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput, "{v}");
        assert_eq!(e.field.as_deref(), Some(FIELD), "{v}");
    }

    #[test]
    fn fr_rgn_51_parses_every_shape_kind() {
        let m = parse(&json!({"shapes": [
            {"rect": {"x": 1, "y": 2, "w": 3, "h": 4}},
            {"ellipse": {"cx": 5, "cy": 6, "rx": 7, "ry": 0}},
            {"polygon": {"points": [[0, 0], [10, 0], [0, 10.5]]}},
        ], "invert": true}))
        .unwrap();
        assert!(m.invert);
        assert_eq!(m.shapes.len(), 3);
        assert_eq!(
            m.shapes[2],
            MaskShape::Polygon {
                points: vec![(0.0, 0.0), (10.0, 0.0), (0.0, 10.5)]
            }
        );
        assert!(
            !parse(&json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 1, "h": 1}}]}))
                .unwrap()
                .invert
        );
    }

    #[test]
    fn fr_rgn_51_malformed_shapes_are_invalid_input_draft_mask() {
        bad(json!({"shapes": []}));
        bad(json!({"shapes": [{"square": {"x": 0}}]}));
        bad(json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": -1, "h": 1}}]}));
        bad(json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 1}}]}));
        bad(json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 1, "h": 1, "r": 2}}]}));
        bad(json!({"shapes": [{"ellipse": {"cx": 0, "cy": 0, "rx": 1, "ry": -2}}]}));
        bad(json!({"shapes": [{"ellipse": {"cx": 2e6, "cy": 0, "rx": 1, "ry": 1}}]}));
        bad(json!({"shapes": [{"polygon": {"points": [[0, 0], [1, 1]]}}]}));
        bad(json!({"shapes": [{"polygon": {"points": [[0, 0], [1, 1], [1]]}}]}));
        bad(json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 1, "h": 1}}], "invert": "yes"}));
        bad(json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 1, "h": 1}}], "painted": true}));
        bad(json!({"painted": true}));
        let many: Vec<Value> = (0..=MAX_SHAPES)
            .map(|_| json!({"rect": {"x": 0, "y": 0, "w": 1, "h": 1}}))
            .collect();
        bad(json!({ "shapes": many }));
        let points: Vec<Value> = (0..=MAX_POINTS).map(|i| json!([i, i % 7])).collect();
        bad(json!({"shapes": [{"polygon": {"points": points}}]}));
    }

    #[test]
    fn fr_rgn_51_no_area_inside_the_region_is_mask_empty() {
        let inner = RectPx {
            x: 100,
            y: 100,
            w: 50,
            h: 40,
        };
        let outside = parse(&json!({"shapes": [
            {"rect": {"x": 0, "y": 0, "w": 50, "h": 50}},
            {"rect": {"x": 120, "y": 110, "w": 0, "h": 10}},
        ]}))
        .unwrap();
        let e = rasterise(&outside, inner).unwrap_err();
        assert_eq!(e.code, ErrorCode::MaskEmpty);
        assert_eq!(e.code.as_str(), "mask_empty");
        // Inverting a shape that covers the whole region leaves nothing either.
        let all = parse(
            &json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 500, "h": 500}}], "invert": true}),
        )
        .unwrap();
        assert_eq!(
            rasterise(&all, inner).unwrap_err().code,
            ErrorCode::MaskEmpty
        );
        // …while inverting the outside shapes makes the whole region editable.
        let inv = DraftMask {
            invert: true,
            ..outside
        };
        let m = rasterise(&inv, inner).unwrap();
        assert_eq!(m.len(), 50 * 40);
        assert!(m.iter().all(|&v| v == 255));
    }
}
