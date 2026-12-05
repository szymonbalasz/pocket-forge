//! MCP slice 4 (FR-RGN-51, FR-MCP-31, FR-MCP-13): `draft.mask{shapes, invert}` on a real core
//! with the **fake provider** and a real project on disk. Generated images only (KQ-22); no real
//! provider, no spend (§3.7).

use serde_json::{Value, json};
use ulid::Ulid;

use super::fit::{RectPx, RegionFit};
use super::job_tests::{INNER, Lab};
use super::prepare;
use crate::error::{CoreError, ErrorCode};
use crate::manifest::job_dir;

/// A rect mask in the middle of the lab's inner rect (400,300 300×200): 100×50 px.
fn rect_mask() -> Value {
    json!({"shapes": [{"rect": {"x": 500, "y": 350, "w": 100, "h": 50}}]})
}

/// The lab's draft with `mask` in place of the painted `mask_id`.
fn shape_draft(lab: &Lab, mask: Value) -> Value {
    let mut d = lab.draft("repaint the altar");
    let o = d.as_object_mut().unwrap();
    o.remove("mask_id");
    o.insert("mask".into(), mask);
    d
}

fn estimate(lab: &Lab, draft: &Value) -> Result<Value, CoreError> {
    lab.core
        .dispatch("rgn_job_estimate", json!({ "draft": draft }))
}

fn agent_submit(lab: &Lab, draft: &Value) -> Result<Ulid, CoreError> {
    lab.clock.advance(std::time::Duration::from_secs(60));
    let est = estimate(lab, draft)?;
    lab.core
        .dispatch(
            "rgn_job_submit",
            json!({"draft": draft, "estimate_id": est["estimate_id"], "origin": "agent"}),
        )
        .map(|v| v["job_id"].as_str().unwrap().parse().unwrap())
}

/// What the agent must never touch (FR-MCP-13): the draft (mask id, region, times) and the
/// owner's painted mask file, byte for byte.
fn owner_state(lab: &Lab) -> (Value, Vec<u8>) {
    let m = lab.manifest();
    let file = m["masks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["id"] == json!(lab.mask_id))
        .expect("the painted mask is still recorded")["file"]
        .as_str()
        .unwrap()
        .to_owned();
    (
        m["draft"].clone(),
        std::fs::read(lab.project_dir.join(file)).unwrap(),
    )
}

fn masks(lab: &Lab) -> Vec<Value> {
    lab.manifest()["masks"].as_array().unwrap().clone()
}

fn mask_files(lab: &Lab) -> usize {
    std::fs::read_dir(lab.project_dir.join(".pforge/masks"))
        .map(|d| d.count())
        .unwrap_or(0)
}

fn grey(lab: &Lab, file: &str) -> (u32, u32, Vec<u8>) {
    pf_imaging::decode_grey8_png(&std::fs::read(lab.project_dir.join(file)).unwrap()).unwrap()
}

#[test]
fn fr_rgn_51_fr_mcp_31_rect_mask_submit_records_its_mask_in_the_requested_commit() {
    let lab = Lab::new();
    let before = owner_state(&lab);
    let (n_masks, n_files) = (masks(&lab).len(), mask_files(&lab));
    let id = agent_submit(&lab, &shape_draft(&lab, rect_mask())).unwrap();

    let job = lab.job(id);
    let mask_id = job.mask_id.expect("the job names its mask");
    assert_ne!(mask_id, lab.mask_id, "a new mask, not the owner's");
    let all = masks(&lab);
    assert_eq!(all.len(), n_masks + 1);
    assert_eq!(mask_files(&lab), n_files + 1);
    let rec = all.iter().find(|k| k["id"] == json!(mask_id)).unwrap();
    assert_eq!(
        rec["rect"],
        json!({"x": INNER.x, "y": INNER.y, "w": INNER.w, "h": INNER.h}),
        "the mask is at the job's inner rect"
    );
    // The canonical inner-rect mask: 255 exactly inside the rect (local 100..200 × 50..100).
    let (w, h, px) = grey(&lab, rec["file"].as_str().unwrap());
    assert_eq!((w, h), (INNER.w, INNER.h));
    for y in 0..h {
        for x in 0..w {
            let inside = (100..200).contains(&x) && (50..100).contains(&y);
            let v = px[(y * w + x) as usize];
            assert_eq!(v, if inside { 255 } else { 0 }, "({x},{y})");
        }
    }
    // The sent mask (outer rect, `requested` commit) carries it too.
    let sent = job.input_files();
    let (_, _, sent_px) = grey(&lab, &sent[1]);
    assert!(sent_px.contains(&255));
    // The job record was written with the mask in the same commit: state `requested` first.
    assert_eq!(
        lab.states_emitted(id).first().map(String::as_str),
        Some("requested")
    );
    assert_eq!(job.extra["origin"], json!("agent"));
    // FR-MCP-13: the draft and the owner's painted mask are unchanged.
    assert_eq!(owner_state(&lab), before);
}

#[test]
fn fr_rgn_51_ellipse_polygon_and_invert_reach_the_job_mask() {
    let lab = Lab::new();
    let mask = json!({"shapes": [
        {"ellipse": {"cx": 550, "cy": 400, "rx": 40, "ry": 30}},
        {"polygon": {"points": [[400, 300], [460, 300], [400, 360]]}},
    ], "invert": true});
    let id = agent_submit(&lab, &shape_draft(&lab, mask)).unwrap();
    let mask_id = lab.job(id).mask_id.unwrap();
    let rec = masks(&lab)
        .into_iter()
        .find(|k| k["id"] == json!(mask_id))
        .unwrap();
    let (w, _, px) = grey(&lab, rec["file"].as_str().unwrap());
    let at = |x: u32, y: u32| px[(y * w + x) as usize];
    assert_eq!(at(150, 100), 0, "the ellipse centre is inverted away");
    assert_eq!(at(2, 2), 0, "inside the triangle → inverted away");
    assert_eq!(at(290, 190), 255, "elsewhere editable");
}

#[test]
fn fr_rgn_51_estimate_with_shapes_writes_nothing() {
    let lab = Lab::new();
    let before = (lab.manifest(), mask_files(&lab));
    let est = estimate(&lab, &shape_draft(&lab, rect_mask())).unwrap();
    assert!(est["estimate_id"].is_string());
    assert_eq!((lab.manifest(), mask_files(&lab)), before);
    // Same cost-affecting inputs as the painted mask: same estimate id (the mask never costs).
    assert_eq!(
        est["estimate_id"],
        lab.estimate(&lab.draft("x"))["estimate_id"]
    );
}

#[test]
fn fr_rgn_51_a_refused_submit_leaves_no_mask_behind() {
    let lab = Lab::new();
    let draft = shape_draft(&lab, rect_mask());
    let (n_masks, n_files) = (masks(&lab).len(), mask_files(&lab));
    // estimate_stale: an id that isn't this draft's.
    let e = lab
        .core
        .dispatch(
            "rgn_job_submit",
            json!({"draft": draft, "estimate_id": "not-this-one", "origin": "agent"}),
        )
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::EstimateStale);
    // job_active: the owner's job is running.
    let owner = lab.submit("owner's job");
    let e = agent_submit(&lab, &draft).unwrap_err();
    assert_eq!(e.code, ErrorCode::JobActive);
    // Only the owner's job (painted mask) was recorded; no shape mask anywhere.
    assert_eq!(lab.job(owner).mask_id, Some(lab.mask_id));
    assert_eq!((masks(&lab).len(), mask_files(&lab)), (n_masks, n_files));
}

#[test]
fn fr_rgn_51_mask_empty_and_invalid_input_draft_mask() {
    let lab = Lab::new();
    let before = lab.manifest();
    // Shapes with no area inside the inner rect.
    let outside = json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": 50, "h": 50}}]});
    let e = estimate(&lab, &shape_draft(&lab, outside.clone())).unwrap_err();
    assert_eq!(
        (e.code, e.field.as_deref()),
        (ErrorCode::MaskEmpty, Some("draft.mask"))
    );
    assert_eq!(
        agent_submit(&lab, &shape_draft(&lab, outside))
            .unwrap_err()
            .code,
        ErrorCode::MaskEmpty
    );
    // Malformed shape.
    let e = estimate(
        &lab,
        &shape_draft(
            &lab,
            json!({"shapes": [{"rect": {"x": 0, "y": 0, "w": -5, "h": 5}}]}),
        ),
    )
    .unwrap_err();
    assert_eq!(
        (e.code, e.field.as_deref()),
        (ErrorCode::InvalidInput, Some("draft.mask"))
    );
    // Both, or neither, of mask_id and mask.
    let mut both = lab.draft("x");
    both["mask"] = rect_mask();
    let e = estimate(&lab, &both).unwrap_err();
    assert_eq!(
        (e.code, e.field.as_deref()),
        (ErrorCode::InvalidInput, Some("draft.mask"))
    );
    let mut neither = lab.draft("x");
    neither.as_object_mut().unwrap().remove("mask_id");
    let e = estimate(&lab, &neither).unwrap_err();
    assert_eq!(
        (e.code, e.field.as_deref()),
        (ErrorCode::InvalidInput, Some("draft.mask"))
    );
    assert_eq!(lab.manifest(), before);
}

#[test]
fn fr_rgn_51_empty_only_after_the_resample_is_mask_invalid_empty() {
    // A 1 px mask in a 1024² outer rect sent at 32²: the box average rounds to 0.
    let r = RectPx {
        x: 0,
        y: 0,
        w: 1024,
        h: 1024,
    };
    let fit = RegionFit {
        inner: r,
        outer: r,
        margin: 0,
        sent_w: 32,
        sent_h: 32,
        scale: 32.0 / 1024.0,
    };
    let mut grey = vec![0u8; 1024 * 1024];
    grey[512 * 1024 + 512] = 255;
    let e = prepare::sent_mask_grey(r, &grey, &fit).unwrap_err();
    assert_eq!(e.code, ErrorCode::MaskInvalid);
    assert_eq!(e.detail["reason"], json!("empty"));
}

#[test]
fn fr_mcp_13_accept_of_a_shape_job_adds_a_patch_and_revision_draft_untouched() {
    let lab = Lab::new();
    let before = owner_state(&lab);
    let id = agent_submit(&lab, &shape_draft(&lab, rect_mask())).unwrap();
    lab.drive();
    let mask_id = lab.job(id).mask_id.unwrap();
    let cands = lab.candidates(id);
    assert!(!cands.is_empty());
    let revs = |lab: &Lab| {
        lab.core
            .dispatch("project_list_revisions", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .len()
    };
    let (n_layers, n_revs) = (
        lab.manifest()["layers"].as_array().unwrap().len(),
        revs(&lab),
    );
    lab.core
        .dispatch(
            "rgn_candidate_accept",
            json!({"job_id": id, "candidate_id": cands[0].id,
                   "blend": {"feather_px": 4, "colour_match": false}}),
        )
        .unwrap();
    let layers = lab.manifest()["layers"].as_array().unwrap().clone();
    assert_eq!(layers.len(), n_layers + 1, "a patch layer");
    assert_eq!(
        layers.last().unwrap()["mask_id"],
        json!(mask_id),
        "baked with the shape mask"
    );
    assert_eq!(revs(&lab), n_revs + 1, "a History row");
    // The agent's mask stays referenced (by the job and the layer) and the owner's state is
    // unchanged (FR-MCP-13).
    assert!(masks(&lab).iter().any(|k| k["id"] == json!(mask_id)));
    assert_eq!(owner_state(&lab), before);
}

#[test]
fn fr_rgn_51_the_shape_mask_survives_a_restart_and_retry_takes_it_over() {
    let lab = Lab::new();
    let id = agent_submit(&lab, &shape_draft(&lab, rect_mask())).unwrap();
    lab.drive();
    let mask_id = lab.job(id).mask_id.unwrap();
    lab.close();
    let lab = lab.restart();
    lab.open();
    let rec = masks(&lab)
        .into_iter()
        .find(|k| k["id"] == json!(mask_id))
        .expect("still recorded after a reopen (no sweep drops it)");
    assert!(
        lab.project_dir
            .join(rec["file"].as_str().unwrap())
            .is_file()
    );
    assert!(
        lab.project_dir
            .join(job_dir(id))
            .join(crate::job::JOB_FILE)
            .is_file()
    );
    let retry = lab
        .core
        .dispatch("rgn_job_retry_draft", json!({"job_id": id}))
        .unwrap();
    assert_eq!(retry["mask_id"], json!(mask_id));
    assert!(retry.get("mask").is_none(), "the output keeps its shape");
}
