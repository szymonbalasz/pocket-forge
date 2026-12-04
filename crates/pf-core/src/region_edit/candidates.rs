//! RGN slices 4–5 commands (spec §9): candidate preview, accept (and re-pick), star, discard,
//! re-tune and the iteration tracker's list. Storage, statuses and the trash are PRJ's store
//! calls (R4); RGN bakes the patch ([`super::blend`]).

use std::sync::Arc;

use image::RgbImage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ulid::Ulid;

use super::blend::{self, Baked, BlendInput, MAX_FEATHER};
use super::fit::{RectPx, RegionFit};
use super::jobs::{is_active, kept};
use super::pixels::PixelSource;
use super::runner::{emit_state, shown_cost};
use super::{pixel_source, prepare};
use crate::commands::{Ok_, ProjectIdInput};
use crate::core::{Command, Core, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::job::{JobFile, JobState, Origin};
use crate::manifest::{CandidateStatus, LayerKind, Rect};
use crate::project::store::{self, LayerCommit, NewPatch};
use crate::tiles;

fn no_project() -> CoreError {
    CoreError::new(ErrorCode::NoProject, "no asset project is open")
}

fn invalid_candidate(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorCode::InvalidCandidate, message).with_field("candidate_id")
}

fn check_blend(b: &BlendInput) -> CoreResult<()> {
    if b.feather_px > MAX_FEATHER {
        return Err(CoreError::invalid(
            "blend.feather_px",
            format!("the feather is 0 to {MAX_FEATHER} px"),
        ));
    }
    Ok(())
}

fn rect_of(v: &Value) -> CoreResult<RectPx> {
    serde_json::from_value(v.clone())
        .map_err(|_| CoreError::new(ErrorCode::Corrupt, "the job's region is unreadable"))
}

/// The job's region at the outer rect's own resolution (no fit scale): the bake works there.
fn outer_fit(job: &JobFile) -> CoreResult<RegionFit> {
    let inner = rect_of(&job.region["inner"])?;
    let outer = rect_of(&job.region["outer"])?;
    Ok(RegionFit {
        inner,
        outer,
        margin: job.region["margin"].as_u64().unwrap_or(0) as u32,
        sent_w: outer.w,
        sent_h: outer.h,
        scale: 1.0,
    })
}

fn imaging(e: impl std::fmt::Display) -> CoreError {
    CoreError::internal(format!("image processing: {e}"))
}

/// Everything a bake needs, taken under the lock; the pixel work runs without it.
pub(crate) struct BakeJob {
    pub(crate) project_id: Ulid,
    pub(crate) job: JobFile,
    pub(crate) candidate_path: std::path::PathBuf,
    pub(crate) src: Arc<dyn PixelSource>,
}

pub(crate) fn bake_job(
    core: &Core,
    project_id: Option<Ulid>,
    job_id: Ulid,
    candidate_id: Ulid,
) -> CoreResult<BakeJob> {
    let state = core.state();
    let p = state.project.as_ref().ok_or_else(no_project)?;
    crate::project::check_open_id(p, project_id)?;
    let job = store::job(p, job_id)?.clone();
    // A New image candidate is picked, never baked as a patch (FR-GEN-27, GEN §9).
    if job.is_generate() {
        return Err(CoreError::new(
            ErrorCode::WrongOperation,
            "that job made a new image; pick it from New image",
        )
        .with_field("job_id"));
    }
    let cand = p
        .manifest
        .candidates
        .iter()
        .find(|c| c.id == candidate_id)
        .ok_or_else(|| {
            CoreError::new(ErrorCode::UnknownId, "unknown candidate").with_field("candidate_id")
        })?;
    if cand.job_id != job_id {
        return Err(invalid_candidate("the candidate belongs to another job"));
    }
    if cand.status == CandidateStatus::Invalid {
        return Err(invalid_candidate("the candidate won't decode"));
    }
    let candidate_path = p.resolve_image(candidate_id)?.path;
    let src = pixel_source(&core.ctx, &state)?;
    Ok(BakeJob {
        project_id: p.manifest.project_id,
        job,
        candidate_path,
        src,
    })
}

/// FR-RGN-25/26: the candidate resized to the outer rect (#40, also an odd aspect), the current
/// stack's pixels there, the canonical mask padded to it, then [`blend::bake`].
pub(crate) fn bake(b: &BakeJob, blend: BlendInput) -> CoreResult<Baked> {
    let fit = outer_fit(&b.job)?;
    let bytes = std::fs::read(&b.candidate_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            CoreError::new(
                ErrorCode::SourceMissing,
                "the candidate's file is gone (purged from the trash?)",
            )
        } else {
            CoreError::io("reading the candidate", &e)
        }
    })?;
    let cand = image::load_from_memory(&bytes)
        .map_err(|e| invalid_candidate(format!("the candidate won't decode: {e}")))?
        .to_rgb8();
    let (ow, oh) = (fit.outer.w, fit.outer.h);
    let cand: RgbImage = if cand.dimensions() == (ow, oh) {
        cand
    } else {
        pf_imaging::resize_lanczos3(&cand, ow, oh).map_err(imaging)?
    };
    let base = prepare::sent_region(&*b.src, &fit)?;
    let mask_id = b
        .job
        .mask_id
        .ok_or_else(|| CoreError::new(ErrorCode::SourceMissing, "the job has no mask"))?;
    let mask = b.src.mask(mask_id).map_err(|e| {
        if e.code == ErrorCode::UnknownId {
            CoreError::new(ErrorCode::SourceMissing, "the job's mask is gone")
        } else {
            e
        }
    })?;
    let mask = prepare::sent_mask(&mask, &fit)?;
    Ok(blend::bake(&base, &cand, &mask, fit.outer, blend))
}

fn encode_rgba(img: &image::RgbaImage) -> CoreResult<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(
        img.as_raw(),
        img.width(),
        img.height(),
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| CoreError::internal(format!("encoding the patch: {e}")))?;
    Ok(out)
}

fn manifest_rect(r: RectPx) -> Rect {
    Rect {
        x: i64::from(r.x),
        y: i64::from(r.y),
        w: r.w,
        h: r.h,
    }
}

// ---------------------------------------------------------------- rgn_candidate_preview

/// `rgn_candidate_preview` (FR-RGN-25, R16, R44): the baked preview under a transient key.
pub struct RgnCandidatePreview;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateBlendInput {
    /// FR-RGN-54: when given, it must be the open project.
    #[serde(default)]
    pub project_id: Option<Ulid>,
    pub job_id: Ulid,
    pub candidate_id: Ulid,
    #[serde(default)]
    pub blend: BlendInput,
}

impl Validate for CandidateBlendInput {
    fn validate(&self) -> CoreResult<()> {
        check_blend(&self.blend)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PreviewOutput {
    pub key: String,
    pub url: String,
    /// Where the preview sits, image px.
    pub rect: RectPx,
    /// `colour_match_skipped` (FR-RGN-26).
    pub notices: Vec<String>,
}

impl Command for RgnCandidatePreview {
    const NAME: &'static str = "rgn_candidate_preview";
    type Input = CandidateBlendInput;
    type Output = PreviewOutput;

    fn run(core: &Core, input: CandidateBlendInput) -> CoreResult<PreviewOutput> {
        let b = bake_job(core, input.project_id, input.job_id, input.candidate_id)?;
        let baked = bake(&b, input.blend)?;
        let png = encode_rgba(&baked.rgba)?;
        let reg = tiles::register_transient_image(core, b.project_id, png)?;
        Ok(PreviewOutput {
            key: reg.key,
            url: reg.url,
            rect: baked.rect,
            notices: baked.notices,
        })
    }
}

// ---------------------------------------------------------------- rgn_candidate_accept

/// `rgn_candidate_accept` (FR-RGN-27/28/36): one PRJ commit with the baked patch layer, the
/// statuses, the trash and an `accept` revision. Also a re-pick (R32).
pub struct RgnCandidateAccept;

impl Command for RgnCandidateAccept {
    const NAME: &'static str = "rgn_candidate_accept";
    type Input = CandidateBlendInput;
    type Output = LayerCommit;

    fn run(core: &Core, input: CandidateBlendInput) -> CoreResult<LayerCommit> {
        {
            let state = core.state();
            let p = state.project.as_ref().ok_or_else(no_project)?;
            crate::project::check_open_id(p, input.project_id)?;
            p.require_writable()?;
            // R97: before the bake, whose rect may not fit the other base image.
            if let Ok(j) = store::job(p, input.job_id) {
                store::check_same_base(p, j)?;
            }
        }
        let b = bake_job(core, input.project_id, input.job_id, input.candidate_id)?;
        let baked = bake(&b, input.blend)?;
        let patch = NewPatch {
            png: encode_rgba(&baked.rgba)?,
            rect: Some(manifest_rect(baked.rect)),
            region: b.job.region.clone(),
            blend: baked.blend,
        };
        let mut state = core.state();
        let install_id = state.settings.install_id;
        let p = state.project.as_mut().ok_or_else(no_project)?;
        if p.manifest.project_id != b.project_id {
            return Err(no_project());
        }
        let out = store::accept_candidate(
            &core.ctx,
            install_id,
            p,
            input.job_id,
            input.candidate_id,
            patch,
            None,
        )?;
        if let Ok(j) = store::job(p, input.job_id) {
            emit_state(&core.ctx, j, None);
        }
        let project_id = p.manifest.project_id;
        let seq = crate::project::revision_seq(p, out.revision_id);
        drop(state);
        // #61: the chat starts a fresh thread after an accept (PRM FR-PRM-47).
        crate::prompt::chat::start_after_commit(
            core,
            project_id,
            crate::prompt::chat::thread::StartReason::Accepted,
            out.revision_id,
            seq,
        );
        Ok(out)
    }
}

// ---------------------------------------------------------------- rgn_candidate_star / _discard

/// `rgn_candidate_star` (FR-RGN-28).
pub struct RgnCandidateStar;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StarInput {
    /// FR-RGN-54: when given, it must be the open project.
    #[serde(default)]
    pub project_id: Option<Ulid>,
    pub job_id: Ulid,
    pub candidate_id: Ulid,
    pub starred: bool,
}

impl Validate for StarInput {}

/// The candidate must exist and belong to the job.
fn owner_in(p: &crate::project::OpenProject, job_id: Ulid, candidate_id: Ulid) -> CoreResult<()> {
    let c = p
        .manifest
        .candidates
        .iter()
        .find(|c| c.id == candidate_id)
        .ok_or_else(|| {
            CoreError::new(ErrorCode::UnknownId, "unknown candidate").with_field("candidate_id")
        })?;
    if c.job_id != job_id {
        return Err(invalid_candidate("the candidate belongs to another job"));
    }
    Ok(())
}

impl Command for RgnCandidateStar {
    const NAME: &'static str = "rgn_candidate_star";
    type Input = StarInput;
    type Output = Ok_;

    fn run(core: &Core, input: StarInput) -> CoreResult<Ok_> {
        let mut state = core.state();
        let install_id = state.settings.install_id;
        let p = state.project.as_mut().ok_or_else(no_project)?;
        crate::project::check_open_id(p, input.project_id)?;
        owner_in(p, input.job_id, input.candidate_id)?;
        store::set_star(&core.ctx, install_id, p, input.candidate_id, input.starred)?;
        Ok(Ok_ {})
    }
}

/// `rgn_candidate_discard` (FR-RGN-28): `discarded`, its file to the trash.
pub struct RgnCandidateDiscard;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateInput {
    /// FR-RGN-54: when given, it must be the open project.
    #[serde(default)]
    pub project_id: Option<Ulid>,
    pub job_id: Ulid,
    pub candidate_id: Ulid,
}

impl Validate for CandidateInput {}

impl Command for RgnCandidateDiscard {
    const NAME: &'static str = "rgn_candidate_discard";
    type Input = CandidateInput;
    type Output = Ok_;

    fn run(core: &Core, input: CandidateInput) -> CoreResult<Ok_> {
        let mut state = core.state();
        let install_id = state.settings.install_id;
        let p = state.project.as_mut().ok_or_else(no_project)?;
        crate::project::check_open_id(p, input.project_id)?;
        owner_in(p, input.job_id, input.candidate_id)?;
        store::discard_candidate(&core.ctx, install_id, p, input.candidate_id)?;
        Ok(Ok_ {})
    }
}

/// `rgn_job_discard_rest` (#56): "Discard the rest", one commit that discards every candidate of
/// the job except the accepted and starred ones. Restore is the trash's, as for a discard.
pub struct RgnJobDiscardRest;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscardRestInput {
    pub job_id: Ulid,
}

impl Validate for DiscardRestInput {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DiscardRestOutput {
    /// Candidate files this sent to the trash.
    pub trashed: usize,
}

impl Command for RgnJobDiscardRest {
    const NAME: &'static str = "rgn_job_discard_rest";
    type Input = DiscardRestInput;
    type Output = DiscardRestOutput;

    fn run(core: &Core, input: DiscardRestInput) -> CoreResult<DiscardRestOutput> {
        let mut state = core.state();
        let install_id = state.settings.install_id;
        let p = state.project.as_mut().ok_or_else(no_project)?;
        p.require_writable()?;
        let job = store::job(p, input.job_id)?;
        if is_active(job.state) {
            return Err(CoreError::new(
                ErrorCode::JobActive,
                "the job is still running; cancel it first",
            ));
        }
        let trashed = store::discard_rest(&core.ctx, install_id, p, input.job_id)?;
        Ok(DiscardRestOutput { trashed })
    }
}

// ---------------------------------------------------------------- rgn_iteration_discard_all

/// `rgn_iteration_discard_all` (#61, FR-RGN-46): every candidate of a result set still in
/// `results/` to the trash in one commit, starred ones included, never the accepted one. Refused
/// while the job runs. The output's `undo_id` is what `rgn_iteration_discard_all_undo` takes.
pub struct RgnIterationDiscardAll;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DiscardAllOutput {
    /// Candidate files this sent to the trash.
    pub trashed: usize,
    /// The trash item, for the Undo; `null` when there was nothing to discard (no commit).
    pub undo_id: Option<Ulid>,
}

impl Command for RgnIterationDiscardAll {
    const NAME: &'static str = "rgn_iteration_discard_all";
    type Input = DiscardRestInput;
    type Output = DiscardAllOutput;

    fn run(core: &Core, input: DiscardRestInput) -> CoreResult<DiscardAllOutput> {
        let mut guard = core.state();
        let state = &mut *guard;
        let install_id = state.settings.install_id;
        let p = state.project.as_mut().ok_or_else(no_project)?;
        p.require_writable()?;
        let job = store::job(p, input.job_id)?;
        // While the runner drives it, its copy is newer than the store's.
        let live = state.rgn.runner.job(job.id).map_or(job.state, |j| j.state);
        if is_active(job.state) || is_active(live) {
            return Err(CoreError::new(
                ErrorCode::JobActive,
                "the job is still running; cancel it first",
            ));
        }
        let Some(done) = store::discard_all(&core.ctx, install_id, p, input.job_id)? else {
            return Ok(DiscardAllOutput {
                trashed: 0,
                undo_id: None,
            });
        };
        let out = DiscardAllOutput {
            trashed: done.prior.len(),
            undo_id: Some(done.item_id),
        };
        state.rgn.discard_all_undo.insert(done.item_id, done);
        Ok(out)
    }
}

/// `rgn_iteration_discard_all_undo` (#61, FR-RGN-46): the toast's Undo. Restores every candidate
/// of that Discard all as it was (status and star), plus the job's inputs if they followed, in one
/// commit. Works once; `unknown_id` when the ticket is gone (another session, already undone, or
/// the item restored or purged from Storage).
pub struct RgnIterationDiscardAllUndo;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscardAllUndoInput {
    pub undo_id: Ulid,
}

impl Validate for DiscardAllUndoInput {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DiscardAllUndoOutput {
    /// Candidates brought back.
    pub restored: usize,
}

impl Command for RgnIterationDiscardAllUndo {
    const NAME: &'static str = "rgn_iteration_discard_all_undo";
    type Input = DiscardAllUndoInput;
    type Output = DiscardAllUndoOutput;

    fn run(core: &Core, input: DiscardAllUndoInput) -> CoreResult<DiscardAllUndoOutput> {
        let mut guard = core.state();
        let state = &mut *guard;
        let install_id = state.settings.install_id;
        let p = state.project.as_mut().ok_or_else(no_project)?;
        p.require_writable()?;
        let gone = || {
            CoreError::new(ErrorCode::UnknownId, "there is nothing to undo").with_field("undo_id")
        };
        let undo = state
            .rgn
            .discard_all_undo
            .get(&input.undo_id)
            .ok_or_else(gone)?;
        if !p.jobs.contains_key(&undo.job_id) {
            // A ticket from another project.
            return Err(gone());
        }
        let result = store::undo_discard_all(&core.ctx, install_id, p, undo);
        if result
            .as_ref()
            .map_or_else(|e| e.code == ErrorCode::UnknownId, |_| true)
        {
            state.rgn.discard_all_undo.remove(&input.undo_id);
        }
        let restored = result?;
        Ok(DiscardAllUndoOutput { restored })
    }
}

// ---------------------------------------------------------------- rgn_patch_retune

/// `rgn_patch_retune` (FR-RGN-29, R3): re-bakes from the untouched candidate into a new layer
/// id and file, plus a `retune` revision.
pub struct RgnPatchRetune;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetuneInput {
    pub layer_id: Ulid,
    pub blend: BlendInput,
}

impl Validate for RetuneInput {
    fn validate(&self) -> CoreResult<()> {
        check_blend(&self.blend)
    }
}

impl Command for RgnPatchRetune {
    const NAME: &'static str = "rgn_patch_retune";
    type Input = RetuneInput;
    type Output = LayerCommit;

    fn run(core: &Core, input: RetuneInput) -> CoreResult<LayerCommit> {
        let (job_id, candidate_id) = {
            let state = core.state();
            let p = state.project.as_ref().ok_or_else(no_project)?;
            p.require_writable()?;
            let layer = p
                .manifest
                .layers
                .iter()
                .find(|l| l.id == input.layer_id && l.kind == LayerKind::Patch)
                .ok_or_else(|| {
                    CoreError::new(ErrorCode::UnknownId, "unknown patch layer")
                        .with_field("layer_id")
                })?;
            match (layer.job_id, layer.candidate_id) {
                (Some(j), Some(c)) => (j, c),
                _ => {
                    return Err(CoreError::new(
                        ErrorCode::SourceMissing,
                        "the layer doesn't name its job and candidate",
                    ));
                }
            }
        };
        let b = bake_job(core, None, job_id, candidate_id).map_err(|e| {
            if e.code == ErrorCode::UnknownId {
                CoreError::new(ErrorCode::SourceMissing, e.message)
            } else {
                e
            }
        })?;
        let baked = bake(&b, input.blend)?;
        let patch = NewPatch {
            png: encode_rgba(&baked.rgba)?,
            rect: Some(manifest_rect(baked.rect)),
            region: b.job.region.clone(),
            blend: baked.blend,
        };
        let mut state = core.state();
        let install_id = state.settings.install_id;
        let p = state.project.as_mut().ok_or_else(no_project)?;
        store::replace_patch_layer(&core.ctx, install_id, p, input.layer_id, patch)
    }
}

// ---------------------------------------------------------------- rgn_iterations_list

/// `rgn_iterations_list` (FR-RGN-40): the project's iterations newest first, plus the newest
/// job before it has candidates while it's unresolved (the active job's strip, or a failed one
/// still offering Retry / Dismiss).
pub struct RgnIterationsList;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IterationRow {
    pub job_id: Ulid,
    pub n: Option<u32>,
    pub dir: Option<String>,
    pub slug: Option<String>,
    pub state: JobState,
    /// Candidates not in the trash (and not invalid).
    pub kept: usize,
    /// Candidates Discard all would bin (#61): not accepted, file not in the trash.
    pub discardable: usize,
    pub returned: usize,
    /// The actual cost when known, else the estimate.
    pub cost: Value,
    /// A layer from this job is in the current stack (the ✓).
    pub accepted_in_stack: bool,
    /// `references[]` count for the chip (FR-RGN-45).
    pub references: usize,
    /// The chip's tooltip (FR-RGN-45): each file sent, with its pack (null = the project) and
    /// role, in request order.
    pub reference_files: Vec<ReferenceFile>,
    /// `edit_masked` or `generate` (FR-GEN-25: generate rows get the `new image` badge, R77).
    pub operation: String,
    /// A generate job's sent size (`output{}`, FR-GEN-22); `null` for a region edit.
    pub output: Value,
    /// The job's provider handle is saved (R108: a `lost` job with its handle may still finish
    /// at the provider; one without can't be recovered).
    pub handle_kept: bool,
    /// The job's normalised error (`{code, hint}`), `null` when none: the strip's hint after a
    /// reopen, when no live event has carried it yet (R108).
    pub error: Value,
    /// `"agent"` for a job an agent submitted (FR-RGN-52: the chip's `agent` badge); `null`
    /// for the owner's own.
    pub origin: Option<Origin>,
    /// FR-RGN-53 / FR-MCP-29: an agent job's request as sent, shown read-only; `null` on owner
    /// jobs.
    pub request: Option<AgentRequest>,
}

/// What an agent job sent (FR-RGN-53): the final prompt as sent, the model and the sent controls
/// (the candidate count under its control's name, as Retry restores it).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AgentRequest {
    pub final_prompt: String,
    pub model_id: String,
    pub controls: std::collections::BTreeMap<String, Value>,
}

/// One sent reference as the tracker tooltip lists it (FR-RGN-45).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReferenceFile {
    pub file: String,
    pub pack_name: Option<String>,
    pub role: Option<String>,
}

/// A job's sent references for the chip: the sketch is not one (FR-GEN-25).
fn chip_references(job: &JobFile) -> impl Iterator<Item = &Value> {
    job.references.iter().filter(|r| r["source"] != "structure")
}

/// The tooltip rows of a job's `references[]` (schema §4.6).
fn reference_files(job: &JobFile) -> Vec<ReferenceFile> {
    chip_references(job)
        .map(|r| {
            let path = r["path"].as_str().unwrap_or_default();
            ReferenceFile {
                file: path.rsplit('/').next().unwrap_or(path).to_owned(),
                pack_name: r["pack_name"].as_str().map(str::to_owned),
                role: r["role"].as_str().map(str::to_owned),
            }
        })
        .collect()
}

impl Command for RgnIterationsList {
    const NAME: &'static str = "rgn_iterations_list";
    type Input = ProjectIdInput;
    type Output = Vec<IterationRow>;

    fn run(core: &Core, input: ProjectIdInput) -> CoreResult<Vec<IterationRow>> {
        let state = core.state();
        let p = state.project.as_ref().ok_or_else(no_project)?;
        crate::project::check_open_id(p, input.project_id)?;
        let row = |j: &JobFile| {
            let (n, dir, slug) = match &j.iteration {
                Some(it) => {
                    let name = it.dir.rsplit('/').next().unwrap_or(&it.dir);
                    let slug = name.split_once(' ').map_or("", |(_, s)| s);
                    (Some(it.n), Some(it.dir.clone()), Some(slug.to_owned()))
                }
                None => (None, None, None),
            };
            // While the runner drives it, its copy is newer than the store's.
            let live = state.rgn.runner.job(j.id).unwrap_or(j);
            IterationRow {
                job_id: j.id,
                n,
                dir,
                slug,
                state: live.state,
                kept: kept(p, j.id),
                discardable: p
                    .manifest
                    .candidates
                    .iter()
                    .filter(|c| store::discardable(c, j.id))
                    .count(),
                returned: j.candidate_ids.len(),
                cost: shown_cost(live),
                accepted_in_stack: p.manifest.layers.iter().any(|l| l.job_id == Some(j.id)),
                references: chip_references(j).count(),
                reference_files: reference_files(j),
                operation: if j.operation.is_empty() {
                    crate::job::OPERATION_EDIT.to_owned()
                } else {
                    j.operation.clone()
                },
                output: j.extra.get("output").cloned().unwrap_or(Value::Null),
                handle_kept: live.has_handle(),
                error: live.error.clone().unwrap_or(Value::Null),
                origin: j.origin(),
                request: j.is_agent().then(|| AgentRequest {
                    final_prompt: j.final_prompt.clone(),
                    model_id: j.model_id.clone(),
                    controls: super::jobs::retry_controls(j),
                }),
            }
        };
        let mut rows: Vec<IterationRow> = p
            .jobs
            .values()
            .filter(|j| j.iteration.is_some())
            .map(row)
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.n));
        let newest = p.jobs.values().max_by_key(|j| (j.created_at, j.id));
        if let Some(j) = newest
            && j.iteration.is_none()
            && (is_active(j.state) || j.resolved_at.is_none())
        {
            rows.insert(0, row(j));
        }
        Ok(rows)
    }
}
