//! `mcp_image_get` (FR-MCP-30, OQ-MCP-15): how an agent sees an image of the open project. One
//! downscaled JPEG (q85, long side ≤ `max_px`, never upscaled, alpha flattened over the neutral
//! mid-grey of #60) plus the source size, the scale and the file's path. Sources: the flattened
//! working image, a crop of it, a candidate (as returned, or baked into its region), or an image
//! file in one of the project's folders. Paths outside the project are refused; a cloud-only file
//! is never hydrated (`not_available_offline`). Decoding and resizing run without the state lock.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::{RgbImage, RgbaImage};
use pf_imaging::{LayerStack, PixelRect};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::core::{Command, Core, Validate};
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::manifest::{CandidateStatus, EXPORTS_DIR, USER_DIRS, WORKING_DIR};

/// `max_px` bounds and default (FR-MCP-30).
pub const MIN_PX: u32 = 256;
pub const MAX_PX: u32 = 2048;
pub const DEFAULT_PX: u32 = 1024;
/// JPEG quality of the copy (FR-MCP-30).
pub const QUALITY: u8 = 85;
/// Largest `region` crop, in source px (§11).
pub const MAX_REGION_PX: u64 = 4096 * 4096;

/// A crop in source px, from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// What to look at.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ImageSource {
    /// The working image: every visible layer flattened, as an export would draw it.
    Working,
    /// A candidate file; `blended` (region edits only) bakes it into its region with the default
    /// blend and shows that region of the working image.
    Candidate {
        job_id: Ulid,
        candidate_id: Ulid,
        #[serde(default)]
        blended: bool,
    },
    /// A crop of the working image at source px.
    Region { rect: CropRect },
    /// An image file in one of the project's folders.
    File { folder: String, name: String },
}

pub struct McpImageGet;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageGetInput {
    pub project_id: Ulid,
    pub source: ImageSource,
    #[serde(default = "default_px")]
    pub max_px: u32,
}

fn default_px() -> u32 {
    DEFAULT_PX
}

impl Validate for ImageGetInput {
    fn validate(&self) -> CoreResult<()> {
        if !(MIN_PX..=MAX_PX).contains(&self.max_px) {
            return Err(CoreError::invalid(
                "max_px",
                format!("give {MIN_PX} to {MAX_PX} px"),
            ));
        }
        if let ImageSource::File { folder, name } = &self.source {
            let folders = [WORKING_DIR, EXPORTS_DIR];
            if !folders.contains(&folder.as_str()) && !USER_DIRS.contains(&folder.as_str()) {
                return Err(
                    CoreError::new(ErrorCode::UnknownFolder, "not a project folder")
                        .with_field("source.file.folder"),
                );
            }
            if name.is_empty()
                || name.len() > 255
                || name.contains(['/', '\\', ':', '\0'])
                || name == "."
                || name == ".."
            {
                return Err(CoreError::invalid("source.file.name", "not a file name"));
            }
        }
        if let ImageSource::Region { rect } = &self.source
            && (rect.w == 0 || rect.h == 0 || u64::from(rect.w) * u64::from(rect.h) > MAX_REGION_PX)
        {
            return Err(CoreError::invalid(
                "rect",
                "the crop must be 1 px to 4096 × 4096 px",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImageGetOutput {
    /// The JPEG, standard base64.
    pub jpeg_b64: String,
    /// The source's size in px (the crop's for `region`, the region's for a blended candidate).
    pub width: u32,
    pub height: u32,
    /// JPEG px per source px (≤ 1).
    pub scale: f64,
    /// The file shown: the base image for `working` and `region`, the candidate's file, or the
    /// project file. Absolute.
    pub path: PathBuf,
}

/// What to decode once the lock is released.
enum Plan {
    /// Compose `rect` of the working stack (`None` = the whole image).
    Stack {
        src: Arc<dyn crate::region_edit::pixels::PixelSource>,
        rect: Option<PixelRect>,
        path: PathBuf,
    },
    File(PathBuf),
    Blended {
        bake: Box<crate::region_edit::candidates::BakeJob>,
        path: PathBuf,
    },
}

impl Command for McpImageGet {
    const NAME: &'static str = "mcp_image_get";
    type Input = ImageGetInput;
    type Output = ImageGetOutput;

    fn run(core: &Core, input: ImageGetInput) -> CoreResult<ImageGetOutput> {
        let plan = plan(core, &input)?;
        let (rgb, path) = match plan {
            Plan::Stack { src, rect, path } => (compose(&src.layer_stack()?, rect)?, path),
            Plan::File(path) => (decode_file(core, &path)?, path),
            Plan::Blended { bake, path } => (blended(&bake)?, path),
        };
        let (width, height) = rgb.dimensions();
        let (w, h) = pf_imaging::thumbnail::fit_within(width, height, input.max_px);
        let small = if (w, h) == (width, height) {
            rgb
        } else {
            pf_imaging::resize_lanczos3(&rgb, w, h)
                .map_err(|e| CoreError::internal(format!("resizing: {e}")))?
        };
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
            .encode_image(&small)
            .map_err(|e| CoreError::new(ErrorCode::EncodeFailed, format!("encoding: {e}")))?;
        Ok(ImageGetOutput {
            jpeg_b64: crate::b64::encode(&jpeg),
            width,
            height,
            scale: f64::from(w) / f64::from(width),
            path,
        })
    }
}

/// The checks under the state lock: the project, the ids, the path inside the project.
fn plan(core: &Core, input: &ImageGetInput) -> CoreResult<Plan> {
    if let ImageSource::Candidate {
        job_id,
        candidate_id,
        blended: true,
    } = &input.source
    {
        // A region edit's candidate baked into its region (RGN's preview bake).
        let is_generate = {
            let state = core.state();
            let p = open(&state, input.project_id)?;
            job_of(p, *job_id)?.is_generate()
        };
        if !is_generate {
            let bake = crate::region_edit::candidates::bake_job(
                core,
                Some(input.project_id),
                *job_id,
                *candidate_id,
            )?;
            let path = bake.candidate_path.clone();
            return Ok(Plan::Blended {
                bake: Box::new(bake),
                path,
            });
        }
    }
    let state = core.state();
    let p = open(&state, input.project_id)?;
    match &input.source {
        ImageSource::Working | ImageSource::Region { .. } => {
            p.require_image()?;
            let path = p.base_path().unwrap_or_else(|| p.dir.clone());
            let rect = match &input.source {
                ImageSource::Region { rect } => Some(region_rect(p, rect)?),
                _ => None,
            };
            let src = crate::region_edit::pixel_source(&core.ctx, &state)?;
            Ok(Plan::Stack { src, rect, path })
        }
        ImageSource::Candidate {
            job_id,
            candidate_id,
            ..
        } => {
            job_of(p, *job_id)?;
            let c = p
                .manifest
                .candidates
                .iter()
                .find(|c| c.id == *candidate_id && c.job_id == *job_id)
                .ok_or_else(|| {
                    CoreError::new(ErrorCode::UnknownId, "no such candidate in that job")
                        .with_field("candidate_id")
                })?;
            if c.status == CandidateStatus::Invalid {
                return Err(
                    CoreError::new(ErrorCode::Corrupt, "the candidate won't decode")
                        .with_field("candidate_id"),
                );
            }
            Ok(Plan::File(p.resolve_image(*candidate_id)?.path))
        }
        ImageSource::File { folder, name } => {
            let path = inside_project(&p.dir, &p.path(folder).join(name))?;
            Ok(Plan::File(path))
        }
    }
}

fn open(state: &crate::core::State, project_id: Ulid) -> CoreResult<&crate::project::OpenProject> {
    let p = state
        .project
        .as_ref()
        .ok_or_else(|| CoreError::new(ErrorCode::NoProject, "no asset project is open"))?;
    crate::project::check_open_id(p, Some(project_id))?;
    Ok(p)
}

fn job_of(p: &crate::project::OpenProject, job_id: Ulid) -> CoreResult<&crate::job::JobFile> {
    p.jobs.get(&job_id).ok_or_else(|| {
        CoreError::new(ErrorCode::UnknownId, "no such job in this project").with_field("job_id")
    })
}

/// The crop rect, inside the image (`invalid_input(rect)` otherwise).
fn region_rect(p: &crate::project::OpenProject, r: &CropRect) -> CoreResult<PixelRect> {
    let (w, h) = p.manifest.image_size().unwrap_or((0, 0));
    let inside = u64::from(r.x) + u64::from(r.w) <= u64::from(w)
        && u64::from(r.y) + u64::from(r.h) <= u64::from(h);
    if !inside {
        return Err(CoreError::invalid(
            "rect",
            "the crop must lie inside the image",
        ));
    }
    Ok(PixelRect::new(r.x, r.y, r.w, r.h))
}

/// `path` resolved (links and `..`), if it stays inside the project folder.
fn inside_project(dir: &Path, path: &Path) -> CoreResult<PathBuf> {
    let not_found = || CoreError::new(ErrorCode::NotFound, "no such file in the project");
    let root = std::fs::canonicalize(dir).map_err(|_| not_found())?;
    let real = std::fs::canonicalize(path).map_err(|_| not_found())?;
    if !real.starts_with(&root) {
        return Err(CoreError::new(
            ErrorCode::OutsideLibrary,
            "the file is outside the asset project",
        ));
    }
    if !real.is_file() {
        return Err(not_found());
    }
    Ok(crate::library::plain_path(real))
}

fn compose(stack: &LayerStack, rect: Option<PixelRect>) -> CoreResult<RgbImage> {
    let (w, h) = stack.dimensions();
    let rect = rect.unwrap_or(PixelRect::new(0, 0, w, h));
    pf_imaging::compose_rect(stack, rect)
        .map_err(|e| CoreError::internal(format!("flattening the working image: {e}")))
}

/// A file's pixels with alpha flattened over the mid-grey. A cloud-only file isn't hydrated.
fn decode_file(core: &Core, path: &Path) -> CoreResult<RgbImage> {
    if core.ctx.fs.is_cloud_only(path) {
        return Err(CoreError::new(
            ErrorCode::NotAvailableOffline,
            format!("{} is only in the cloud", path.display()),
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            CoreError::new(ErrorCode::NotFound, format!("{} is gone", path.display()))
        } else {
            CoreError::io("reading the image", &e)
        }
    })?;
    let img = image::load_from_memory(&bytes)
        .map_err(|e| CoreError::new(ErrorCode::Corrupt, format!("not a readable image: {e}")))?;
    Ok(pf_imaging::to_rgb8_flattened(img))
}

/// The candidate baked into its region (default blend) over that region of the working image.
fn blended(b: &crate::region_edit::candidates::BakeJob) -> CoreResult<RgbImage> {
    let baked = crate::region_edit::candidates::bake(b, Default::default())?;
    let r = baked.rect;
    let mut under: RgbaImage = image::DynamicImage::ImageRgb8(compose(
        &b.src.layer_stack()?,
        Some(PixelRect::new(r.x, r.y, r.w, r.h)),
    )?)
    .into_rgba8();
    image::imageops::overlay(&mut under, &baked.rgba, 0, 0);
    Ok(image::DynamicImage::ImageRgba8(under).into_rgb8())
}
