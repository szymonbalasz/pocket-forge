//! The overview image (FR-PRM-49, R138): `map:overview`, the head's layer stack flattened,
//! plain (no outline, no mask), downscaled and encoded per FR-PRM-25.
//!
//! **Never a full decode on the send path.** The bottom image comes from a cached source that
//! reaches the overview's size, and only from one: a complete level (not level 0) of EDT's
//! tile pyramid on disk, else PRJ's decoded `layers[0]` when it is already in memory (RGN uses
//! it). With neither, the overview is not attached ("the map is still loading") and, for an
//! image of at most 4096 px a side (its pyramid levels are all smaller than the overview),
//! PRJ's background decode is started so a later turn has it. Bigger images use the pyramid
//! the canvas builds. A smaller source is never used, so the overview never sticks at a low
//! resolution. Patch layers (cropped PNGs, decoded with the app's size limits) are decoded
//! once, downscaled and kept while they are on the stack.
//!
//! The encoded image is cached in memory per `(project, head revision)`, so its hash stays the
//! same until the map changes and FR-PRM-25's `(id, hash)` rule re-sends it only then.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use image::{RgbImage, RgbaImage, imageops::FilterType};
use pf_imaging::pyramid::{self, BUILDER_VERSION, TILE_SIZE};
use ulid::Ulid;

use crate::context::Context;
use crate::core::Core;
use crate::decoded::DecodedOriginal;
use crate::manifest::{Layer, LayerKind};
use crate::prompt::context::{CHAT_IMAGE_MAX_SIDE, ChatImage, ChatImageRole, chat_jpeg_rgb};
use crate::references::prepare::sha256;
use crate::tiles::{self, KeyKind, PyramidFile};

/// FR-PRM-49: the stable image id.
pub const OVERVIEW_ID: &str = "map:overview";
/// FR-PRM-49: the label.
pub const OVERVIEW_LABEL: &str = "Whole map (overview)";
/// The reason when no cached downscale exists yet.
pub const STILL_LOADING: &str = "the map is still loading";

/// The overview's memory cache (one open project at a time).
#[derive(Default)]
pub struct OverviewCache {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// `(project, head revision)` → the encoded overview.
    image: Option<((Ulid, Ulid), ChatImage)>,
    /// `(project, base layer id)` → the downscaled bottom image (at most the target size).
    base: Option<((Ulid, Ulid), Arc<RgbImage>)>,
    /// `(project file, w, h)` → a downscaled patch layer.
    patches: HashMap<(String, u32, u32), Arc<RgbaImage>>,
}

impl OverviewCache {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Drops everything (project close).
    pub fn clear(&self) {
        *self.lock() = Inner::default();
    }

    /// The cached overview of this head, if built.
    pub fn cached(&self, project_id: Ulid, head: Ulid) -> Option<ChatImage> {
        self.lock()
            .image
            .as_ref()
            .filter(|(k, _)| *k == (project_id, head))
            .map(|(_, i)| i.clone())
    }
}

/// What the build needs from the open project, taken under the state lock.
struct Snapshot {
    dir: PathBuf,
    head: Ulid,
    layers: Vec<Layer>,
    base_id: Ulid,
    base_path: PathBuf,
    size: (u32, u32),
    decoded: DecodedOriginal,
}

fn snapshot(core: &Core, project_id: Ulid) -> Result<Snapshot, String> {
    let state = core.state();
    let p = state
        .project
        .as_ref()
        .filter(|p| p.manifest.project_id == project_id)
        .ok_or("the project isn't open")?;
    let m = &p.manifest;
    let (Some(base_id), Some(base_path), Some(size)) =
        (m.original_image_id(), p.base_path(), m.image_size())
    else {
        return Err("the project has no image".into());
    };
    Ok(Snapshot {
        dir: p.dir.clone(),
        head: m.head_revision,
        layers: m.layers.clone(),
        base_id,
        base_path,
        size,
        decoded: p.decoded.clone(),
    })
}

/// FR-PRM-49: the overview of the open project's head, from the cache or built from cached
/// downscales; `Err(reason)` when it can't be (the turn says why, FR-PRM-41).
pub fn overview(core: &Core, project_id: Ulid) -> Result<ChatImage, String> {
    let snap = snapshot(core, project_id)?;
    let cache = &core.chat.project_cache.overview;
    if let Some(img) = cache.cached(project_id, snap.head) {
        return Ok(img);
    }
    let (tw, th) = pf_imaging::thumbnail::fit_within(snap.size.0, snap.size.1, CHAT_IMAGE_MAX_SIDE);
    let base_key = (project_id, snap.base_id);
    let cached_base = cache
        .lock()
        .base
        .as_ref()
        .filter(|(k, _)| *k == base_key)
        .map(|(_, b)| b.clone());
    let base = match cached_base {
        Some(b) => b,
        None => {
            let Some(b) = base_downscale(&core.ctx, &snap, tw, th) else {
                warm(&core.ctx, &snap);
                return Err(STILL_LOADING.into());
            };
            let b = Arc::new(b);
            cache.lock().base = Some((base_key, b.clone()));
            b
        }
    };
    let mut canvas = image::DynamicImage::ImageRgb8((*base).clone()).into_rgba8();
    let f = f64::from(base.width()) / f64::from(snap.size.0.max(1));
    let mut used = HashSet::new();
    for l in snap
        .layers
        .iter()
        .filter(|l| l.kind == LayerKind::Patch && l.visible)
    {
        let (Some(file), Some(rect)) = (l.file.as_ref(), l.rect) else {
            continue;
        };
        let pw = ((f64::from(rect.w) * f).round() as u32).max(1);
        let ph = ((f64::from(rect.h) * f).round() as u32).max(1);
        used.insert((file.clone(), pw, ph));
        let Some(small) = patch(cache, &snap.dir, file, pw, ph) else {
            continue;
        };
        let mut small = (*small).clone();
        let opacity = l.opacity.clamp(0.0, 1.0) as f32;
        if opacity < 1.0 {
            for px in small.pixels_mut() {
                px.0[3] = (f32::from(px.0[3]) * opacity).round() as u8;
            }
        }
        let x = (rect.x as f64 * f).round() as i64;
        let y = (rect.y as f64 * f).round() as i64;
        image::imageops::overlay(&mut canvas, &small, x, y);
    }
    cache.lock().patches.retain(|k, _| used.contains(k));
    let rgb = image::DynamicImage::ImageRgba8(canvas).into_rgb8();
    let (jpeg, jw, jh) = chat_jpeg_rgb(rgb).map_err(|e| e.message)?;
    let img = ChatImage {
        id: OVERVIEW_ID.into(),
        role: ChatImageRole::Overview,
        label: OVERVIEW_LABEL.into(),
        w: jw,
        h: jh,
        content_hash: sha256(&jpeg),
        jpeg,
    };
    // Only if the head is still the one it was built for.
    if snapshot(core, project_id).is_ok_and(|s| s.head == snap.head) {
        cache.lock().image = Some(((project_id, snap.head), img.clone()));
    }
    Ok(img)
}

/// A patch layer's PNG, downscaled to `w × h` (cached).
fn patch(cache: &OverviewCache, dir: &Path, file: &str, w: u32, h: u32) -> Option<Arc<RgbaImage>> {
    let key = (file.to_owned(), w, h);
    if let Some(p) = cache.lock().patches.get(&key) {
        return Some(p.clone());
    }
    let img = decode_limited(&dir.join(file))?.into_rgba8();
    let small = Arc::new(image::imageops::resize(&img, w, h, FilterType::Triangle));
    cache.lock().patches.insert(key, small.clone());
    Some(small)
}

/// A layer file decoded with the app's largest image side (`pf_imaging::MAX_SIDE`) as well as
/// the image crate's default allocation cap.
fn decode_limited(path: &Path) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(pf_imaging::MAX_SIDE);
    limits.max_image_height = Some(pf_imaging::MAX_SIDE);
    reader.limits(limits);
    reader.decode().ok()
}

/// The bottom image at `w × h`, from a complete pyramid level that reaches that size, else
/// from the decoded original already in memory. `None` while neither exists: a smaller source
/// is never used (or cached). Never decodes the full-size file.
fn base_downscale(ctx: &Context, snap: &Snapshot, w: u32, h: u32) -> Option<RgbImage> {
    if let Some(level) = pyramid_level(ctx, snap, w.max(h)) {
        return downscale(&level, w, h);
    }
    let full = snap.decoded.ready()?;
    downscale(&full, w, h)
}

/// `img` resized to `w × h`: a fast area pass down to twice the target, then Lanczos3.
fn downscale(img: &RgbImage, w: u32, h: u32) -> Option<RgbImage> {
    if img.dimensions() == (w, h) {
        return Some(img.clone());
    }
    let half;
    let src = if img.width() > 2 * w && img.height() > 2 * h {
        half = image::imageops::thumbnail(img, 2 * w, 2 * h);
        &half
    } else {
        img
    };
    pf_imaging::resize_lanczos3(src, w, h).ok()
}

/// The smallest complete pyramid level whose long side is at least `long`, stitched from its
/// tiles; `None` when no complete level is that big. Level 0 (the full-size, lossless level)
/// is used only when it is the only level (an image within one tile).
fn pyramid_level(ctx: &Context, snap: &Snapshot, long: u32) -> Option<RgbImage> {
    let meta = std::fs::metadata(&snap.base_path).ok()?;
    let key = tiles::cache_key(
        snap.base_id,
        meta.len(),
        tiles::mtime_ns(&meta),
        KeyKind::Pyramid,
    );
    let dir = tiles::cache_root(&ctx.data_dir).join(&key);
    let file: PyramidFile =
        serde_json::from_slice(&std::fs::read(dir.join("pyramid.json")).ok()?).ok()?;
    if file.key != key
        || (file.width, file.height) != snap.size
        || file.builder_version != BUILDER_VERSION
    {
        return None;
    }
    let specs = pyramid::levels(snap.size.0, snap.size.1);
    let usable: Vec<_> = specs
        .iter()
        .filter(|s| s.level > 0 || specs.len() == 1)
        .filter(|s| file.levels.iter().any(|l| l.level == s.level && l.complete))
        .collect();
    let spec = usable
        .iter()
        .rev()
        .find(|s| s.width.max(s.height) >= long)?;
    let mut out = RgbImage::new(spec.width, spec.height);
    for row in 0..spec.rows {
        for col in 0..spec.cols {
            let tile = decode_limited(&pyramid::tile_path(&dir, spec, col, row))?.into_rgb8();
            image::imageops::replace(
                &mut out,
                &tile,
                i64::from(col * TILE_SIZE),
                i64::from(row * TILE_SIZE),
            );
        }
    }
    Some(out)
}

/// No cached downscale yet: start PRJ's background decode of `layers[0]` for an image the
/// ≤ 4096 px a side, off the send path. A bigger one has a pyramid level of the overview's
/// size (the canvas builds it).
/// Deterministic test contexts (`inline_background`) never warm: a decode racing the test's
/// next region edit command would make it flaky; those tests start the decode themselves.
fn warm(ctx: &Arc<Context>, snap: &Snapshot) {
    if ctx.inline_background
        || snap.size.0.max(snap.size.1) > tiles::WHOLE_IMAGE_MAX_SIDE
        || snap.decoded.is_started()
    {
        return;
    }
    let (ctx, decoded) = (ctx.clone(), snap.decoded.clone());
    let _ = std::thread::Builder::new()
        .name("pf-chat-overview-warm".into())
        .spawn(move || decoded.start(&ctx));
}
