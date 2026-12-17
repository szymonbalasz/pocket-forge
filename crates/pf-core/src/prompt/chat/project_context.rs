//! The `[Project]` block (#77, FR-PRM-48–51): what every turn tells the backend about the
//! whole map, built by the chat core for both hosts (R141), not by a `ChatContextSource`.
//!
//! - **Reads** only the open project's manifest head (`layers[]`), its job records, the image
//!   cache (the overview, [`super::overview`]) and, on Region edit, the published draft's
//!   region (FR-PRM-23), and the brief as saved now (FR-PRM-52/54; an unsaved edit in the
//!   panel is never sent).
//! - **Lines**, in order, each left out when it has nothing: `Brief:`, `Map:`, `Overview:`,
//!   `Current region:`, then `Edits on the map now, oldest first:` and its lines. A part that
//!   can't be built is left out and named in a `Note:` line; the turn still runs.
//! - The edit log comes from the head's `layers[]` (R140), so an undone accept is never listed.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::Value;
use ulid::Ulid;

use crate::core::Core;
use crate::job::{JOB_FILE, JobFile};
use crate::manifest::{Layer, LayerKind, Manifest, job_dir};
use crate::prompt::context::{ChatContext, ChatHost, ChatImage, ChatImageRole};

/// FR-PRM-51: patches listed at most (the newest); earlier ones are counted.
pub const MAX_EDITS: usize = 40;
/// FR-PRM-51: a typed prompt is cut at this many chars, with `…`.
pub const MAX_PROMPT_CHARS: usize = 300;

/// FR-PRM-50: an integer rectangle in full-image px.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// FR-PRM-50: the current region line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegionLine {
    /// New image: the line is left out.
    Omitted,
    /// Region edit with no region yet: `Current region: none yet`.
    NoneYet,
    At(PxRect),
}

/// FR-PRM-51: how the bottom image got there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseEntry {
    /// `Base: <original file name>`.
    Original(String),
    /// `Base: picked from a New image job`.
    Picked,
    /// `Base: dropped in <file name>`.
    Dropped(String),
}

/// FR-PRM-51: one patch layer. `details: None` → `<n>. (details unavailable)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditEntry {
    /// 1-based draw-order number among the patch layers.
    pub n: usize,
    pub details: Option<(PxRect, String)>,
}

/// FR-PRM-51: the edit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditLog {
    pub base: BaseEntry,
    /// Patches older than the listed ones (`(12 earlier edits not listed)`).
    pub earlier: usize,
    /// The newest [`MAX_EDITS`], oldest first.
    pub edits: Vec<EditEntry>,
}

/// FR-PRM-48: everything the `[Project]` block says.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectContext {
    /// FR-PRM-54: the saved brief. `None` → `Brief: (none yet)`.
    pub brief: Option<String>,
    /// FR-PRM-54: the brief's `updated_at`, recorded on the turn (`context.brief_updated_at`).
    pub brief_updated_at: Option<crate::time::Timestamp>,
    /// The brief couldn't be read: its line is left out (a note says why, FR-PRM-48).
    pub brief_unreadable: bool,
    /// `layers[0]`'s size; `None` → `Map: no image yet`.
    pub map_size: Option<(u32, u32)>,
    /// FR-PRM-49: `None` with no bottom image (the line is left out); `Err(reason)` when it
    /// couldn't be built from a cache (`Overview: not attached (<reason>)`).
    pub overview: Option<Result<ChatImage, String>>,
    pub region: RegionLine,
    /// `None` with no bottom image.
    pub edits: Option<EditLog>,
    /// A part that couldn't be built (FR-PRM-48): one `Note:` line each.
    pub notes: Vec<String>,
}

/// FR-PRM-49: what the overview line says, from what the turn actually sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewState {
    /// `Overview: image <n>`: its 1-based place among the attached images.
    Sent(usize),
    /// `Overview: unchanged since an earlier message`.
    AlreadySent,
    /// `Overview: not attached (<reason>)`.
    NotAttached(String),
}

// ---------------------------------------------------------------- text

/// FR-PRM-50: one of nine words by the third the centre falls in. Integer math on the doubled
/// centre; a centre exactly on a third line belongs to the third after it (so `W/3` is
/// already the middle column, `2W/3` the right one).
pub fn where_word(r: PxRect, image_w: u32, image_h: u32) -> &'static str {
    fn third(pos: u32, len: u32, full: u32) -> usize {
        if full == 0 {
            return 1;
        }
        let c2 = 2 * u64::from(pos) + u64::from(len);
        ((3 * c2) / (2 * u64::from(full))).min(2) as usize
    }
    const WORDS: [[&str; 3]; 3] = [
        ["top left", "top", "top right"],
        ["left", "centre", "right"],
        ["bottom left", "bottom", "bottom right"],
    ];
    WORDS[third(r.y, r.h, image_h)][third(r.x, r.w, image_w)]
}

/// FR-PRM-51: one line, cut at 300 chars (not bytes) with `…`.
pub fn one_line_prompt(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= MAX_PROMPT_CHARS {
        return flat;
    }
    let mut cut: String = flat.chars().take(MAX_PROMPT_CHARS).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

fn rect_text(r: PxRect) -> String {
    format!("x {}, y {}, {}×{} px", r.x, r.y, r.w, r.h)
}

/// FR-PRM-48: the `[Project]` block, its lines in the spec's order. `overview` is `None` when
/// the line is left out (no bottom image).
pub fn project_block(p: &ProjectContext, overview: Option<&OverviewState>) -> String {
    let mut s = String::from("[Project]\n");
    match p.brief.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
        Some(b) => {
            s.push_str("Brief:\n");
            s.push_str(b);
            s.push('\n');
        }
        None if p.brief_unreadable => {}
        None => s.push_str("Brief: (none yet)\n"),
    }
    match p.map_size {
        Some((w, h)) => s.push_str(&format!("Map: {w}×{h} px\n")),
        None => s.push_str("Map: no image yet\n"),
    }
    match overview {
        Some(OverviewState::Sent(n)) => s.push_str(&format!("Overview: image {n}\n")),
        Some(OverviewState::AlreadySent) => {
            s.push_str("Overview: unchanged since an earlier message\n");
        }
        Some(OverviewState::NotAttached(why)) => {
            s.push_str(&format!("Overview: not attached ({why})\n"));
        }
        None => {}
    }
    match (&p.region, p.map_size) {
        (RegionLine::At(r), Some((w, h))) => s.push_str(&format!(
            "Current region: {} (of {w}×{h}), {}\n",
            rect_text(*r),
            where_word(*r, w, h)
        )),
        (RegionLine::NoneYet, _) => s.push_str("Current region: none yet\n"),
        _ => {}
    }
    if let (Some(log), Some((w, h))) = (&p.edits, p.map_size) {
        s.push_str("Edits on the map now, oldest first:\n");
        match &log.base {
            BaseEntry::Original(name) => s.push_str(&format!("Base: {name}\n")),
            BaseEntry::Picked => s.push_str("Base: picked from a New image job\n"),
            BaseEntry::Dropped(name) => s.push_str(&format!("Base: dropped in {name}\n")),
        }
        if log.earlier > 0 {
            s.push_str(&format!(
                "({} earlier edit{} not listed)\n",
                log.earlier,
                if log.earlier == 1 { "" } else { "s" }
            ));
        }
        for e in &log.edits {
            match &e.details {
                Some((r, prompt)) => s.push_str(&format!(
                    "{}. {}, {}: \"{prompt}\"\n",
                    e.n,
                    rect_text(*r),
                    where_word(*r, w, h)
                )),
                None => s.push_str(&format!("{}. (details unavailable)\n", e.n)),
            }
        }
    }
    for n in &p.notes {
        s.push_str(&format!("Note: {n}\n"));
    }
    s.push_str("[/Project]");
    s
}

// ---------------------------------------------------------------- the overview in the turn

/// R139: puts the overview into the host's images: second on Region edit (after
/// `rgn:overlay`, first when there is none), last on New image, so FR-PRM-25's drop-from-tail
/// drops it first there. A build failure is a fact (FR-PRM-41).
pub fn attach_overview(p: &ProjectContext, ctx: &mut ChatContext) {
    match &p.overview {
        Some(Ok(img)) => {
            let at = match ctx.host {
                ChatHost::Rgn => ctx
                    .images
                    .iter()
                    .position(|i| i.role == ChatImageRole::RegionOverlay)
                    .map_or(0, |i| i + 1),
                ChatHost::Gen => ctx.images.len(),
            };
            ctx.images.insert(at, img.clone());
        }
        Some(Err(why)) => ctx.facts.push(format!(
            "the overview of the whole map isn't attached ({why})"
        )),
        None => {}
    }
}

/// FR-PRM-49: the overview line from what the turn sends (after FR-PRM-25's selection).
/// `None` when the project has no bottom image.
pub fn overview_state(
    p: &ProjectContext,
    include_images: bool,
    sent: &[ChatImage],
    already: &[ChatImage],
) -> Option<OverviewState> {
    let is_ov = |i: &ChatImage| i.role == ChatImageRole::Overview;
    Some(match p.overview.as_ref()? {
        Err(why) => OverviewState::NotAttached(why.clone()),
        Ok(_) if !include_images => OverviewState::NotAttached("images are off".into()),
        Ok(_) => {
            if let Some(i) = sent.iter().position(is_ov) {
                OverviewState::Sent(i + 1)
            } else if already.iter().any(is_ov) {
                OverviewState::AlreadySent
            } else {
                OverviewState::NotAttached("turn limit".into())
            }
        }
    })
}

// ---------------------------------------------------------------- the builder

/// What the builder takes from the open project under the state lock (then released).
struct Snapshot {
    dir: PathBuf,
    head: Ulid,
    manifest_layers: Vec<Layer>,
    original_file: Option<String>,
    map_size: Option<(u32, u32)>,
}

/// The edit log of one head revision, kept with the overview cache (the preview runs often).
#[derive(Default)]
pub struct EditLogCache {
    entry: Mutex<Option<((Ulid, Ulid), EditLog)>>,
}

impl EditLogCache {
    pub fn clear(&self) {
        *self.entry.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn file_name(project_path: &str) -> String {
    Path::new(project_path).file_name().map_or_else(
        || project_path.to_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn px_rect(v: &Value) -> Option<PxRect> {
    let n = |k: &str| v.get(k)?.as_f64().filter(|f| f.is_finite() && *f >= 0.0);
    let (x, y, w, h) = (n("x")?, n("y")?, n("w")?, n("h")?);
    let r = PxRect {
        x: x.round() as u32,
        y: y.round() as u32,
        w: w.round() as u32,
        h: h.round() as u32,
    };
    (r.w > 0 && r.h > 0).then_some(r)
}

/// FR-PRM-51: the log from the head's `layers[]`; reads each patch's job file.
pub(super) fn edit_log(
    dir: &Path,
    layers: &[Layer],
    original_file: Option<&str>,
) -> Option<EditLog> {
    let base = layers.first().filter(|l| l.is_base_image())?;
    let base = match base.kind {
        LayerKind::Base if base.job_id.is_some() => BaseEntry::Picked,
        LayerKind::Base => BaseEntry::Dropped(file_name(base.file.as_deref().unwrap_or(""))),
        _ => BaseEntry::Original(file_name(original_file.unwrap_or(""))),
    };
    let patches: Vec<&Layer> = layers
        .iter()
        .filter(|l| l.kind == LayerKind::Patch)
        .collect();
    let earlier = patches.len().saturating_sub(MAX_EDITS);
    let edits = patches
        .iter()
        .enumerate()
        .skip(earlier)
        .map(|(i, l)| EditEntry {
            n: i + 1,
            details: patch_details(dir, l),
        })
        .collect();
    Some(EditLog {
        base,
        earlier,
        edits,
    })
}

/// A patch's inner region (the layer's `region.inner`, as the job recorded it, else its
/// placement) and its job's typed prompt (else its final prompt).
fn patch_details(dir: &Path, l: &Layer) -> Option<(PxRect, String)> {
    let job_id = l.job_id?;
    let bytes = std::fs::read(dir.join(job_dir(job_id)).join(JOB_FILE)).ok()?;
    let job: JobFile = serde_json::from_slice(&bytes).ok()?;
    let rect = l
        .region
        .as_ref()
        .and_then(|r| px_rect(r.get("inner")?))
        .or_else(|| job.region.get("inner").and_then(px_rect))
        .or_else(|| {
            l.rect.map(|r| PxRect {
                x: r.x.max(0) as u32,
                y: r.y.max(0) as u32,
                w: r.w,
                h: r.h,
            })
        })?;
    let typed = job.typed_prompt();
    let prompt = if typed.trim().is_empty() {
        &job.final_prompt
    } else {
        typed
    };
    Some((rect, one_line_prompt(prompt)))
}

fn snapshot(core: &Core, project_id: Ulid) -> Option<Snapshot> {
    let state = core.state();
    let p = state
        .project
        .as_ref()
        .filter(|p| p.manifest.project_id == project_id)?;
    let m: &Manifest = &p.manifest;
    Some(Snapshot {
        dir: p.dir.clone(),
        head: m.head_revision,
        manifest_layers: m.layers.clone(),
        original_file: m.original.as_ref().map(|o| o.file.clone()),
        map_size: m.image_size(),
    })
}

/// FR-PRM-48: builds the project context of a turn (or of the preview). `published` is the
/// host's published draft (Region edit's carries the region, FR-PRM-50). Never fails: a part
/// that can't be built becomes a note.
pub fn build(core: &Core, project_id: Ulid, host: ChatHost, published: &Value) -> ProjectContext {
    let Some(snap) = snapshot(core, project_id) else {
        return ProjectContext {
            brief: None,
            brief_updated_at: None,
            brief_unreadable: false,
            map_size: None,
            overview: None,
            region: RegionLine::Omitted,
            edits: None,
            notes: vec!["the project couldn't be read".into()],
        };
    };
    let mut notes = Vec::new();
    // FR-PRM-54: the brief as saved at send time, read once for the block and the turn record.
    // A read failure (a lock past the retry) leaves the line out with a note (FR-PRM-48).
    let (brief, brief_updated_at, brief_unreadable) =
        match super::brief::load(&core.ctx, &snap.dir, false) {
            Ok(l) => l.brief.map_or((None, None, false), |b| {
                (Some(b.text), Some(b.updated_at), false)
            }),
            Err(_) => {
                notes.push("the brief couldn't be read".into());
                (None, None, true)
            }
        };
    let region = match host {
        ChatHost::Gen => RegionLine::Omitted,
        ChatHost::Rgn => {
            match (
                crate::region_edit::chat::published_region(published),
                snap.map_size,
            ) {
                (None, _) => RegionLine::NoneYet,
                (Some(_), None) => RegionLine::NoneYet,
                (Some(inner), Some((w, h))) => {
                    match crate::region_edit::fit::snap_region(inner, w, h) {
                        Ok(r) => RegionLine::At(PxRect {
                            x: r.x,
                            y: r.y,
                            w: r.w,
                            h: r.h,
                        }),
                        Err(_) => {
                            notes.push("the current region is outside the image".into());
                            RegionLine::Omitted
                        }
                    }
                }
            }
        }
    };
    let key = (project_id, snap.head);
    let edits = {
        let cache = &core.chat.project_cache.edits;
        let hit = cache
            .entry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, log)| log.clone());
        hit.or_else(|| {
            let log = edit_log(
                &snap.dir,
                &snap.manifest_layers,
                snap.original_file.as_deref(),
            )?;
            // A job file that couldn't be read (a lock, a sync) is tried again next turn.
            if log.edits.iter().all(|e| e.details.is_some()) {
                *cache.entry.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, log.clone()));
            }
            Some(log)
        })
    };
    let overview = snap
        .map_size
        .map(|_| super::overview::overview(core, project_id));
    ProjectContext {
        brief,
        brief_updated_at,
        brief_unreadable,
        map_size: snap.map_size,
        overview,
        region,
        edits,
        notes,
    }
}

/// What the chat core keeps per open project for the block: the edit log and the overview,
/// per head revision (FR-PRM-49). Cleared when the project closes.
#[derive(Default)]
pub struct ProjectCache {
    pub edits: EditLogCache,
    pub overview: super::overview::OverviewCache,
}

impl ProjectCache {
    pub fn clear(&self) {
        self.edits.clear();
        self.overview.clear();
    }
}

impl std::fmt::Debug for ProjectCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectCache").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{BaseImage, Rect};
    use crate::prompt::context::{CHAT_MAX_IMAGES, ChatModel, limit_images};

    /// A fresh id (the crate has no random ULIDs; the seam is the context's).
    fn id() -> Ulid {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Ulid::from_parts(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed), 7)
    }

    fn img(id: &str, role: ChatImageRole) -> ChatImage {
        ChatImage {
            id: id.into(),
            role,
            label: id.into(),
            w: 8,
            h: 8,
            content_hash: format!("h-{id}"),
            jpeg: vec![0; 16],
        }
    }

    fn full() -> ProjectContext {
        ProjectContext {
            brief: Some("A sunken temple.\nNext: the crypt.".into()),
            brief_updated_at: None,
            brief_unreadable: false,
            map_size: Some((1200, 900)),
            overview: Some(Ok(img("map:overview", ChatImageRole::Overview))),
            region: RegionLine::At(PxRect {
                x: 400,
                y: 300,
                w: 300,
                h: 200,
            }),
            edits: Some(EditLog {
                base: BaseEntry::Original("rooms.png".into()),
                earlier: 2,
                edits: vec![
                    EditEntry {
                        n: 3,
                        details: Some((
                            PxRect {
                                x: 0,
                                y: 0,
                                w: 100,
                                h: 100,
                            },
                            "a kitchen".into(),
                        )),
                    },
                    EditEntry {
                        n: 4,
                        details: None,
                    },
                ],
            }),
            notes: vec!["something was off".into()],
        }
    }

    #[test]
    fn fr_prm_48_project_block_line_order() {
        let block = project_block(&full(), Some(&OverviewState::Sent(2)));
        assert_eq!(
            block,
            "[Project]\n\
             Brief:\nA sunken temple.\nNext: the crypt.\n\
             Map: 1200×900 px\n\
             Overview: image 2\n\
             Current region: x 400, y 300, 300×200 px (of 1200×900), centre\n\
             Edits on the map now, oldest first:\n\
             Base: rooms.png\n\
             (2 earlier edits not listed)\n\
             3. x 0, y 0, 100×100 px, top left: \"a kitchen\"\n\
             4. (details unavailable)\n\
             Note: something was off\n\
             [/Project]"
        );
    }

    #[test]
    fn fr_prm_48_project_block_omissions() {
        // No image, New image, no brief: only the brief and the map lines.
        let empty = ProjectContext {
            brief: None,
            brief_updated_at: None,
            brief_unreadable: false,
            map_size: None,
            overview: None,
            region: RegionLine::Omitted,
            edits: None,
            notes: vec![],
        };
        assert_eq!(
            project_block(&empty, None),
            "[Project]\nBrief: (none yet)\nMap: no image yet\n[/Project]"
        );
        // A blank brief is "none yet"; Region edit without a region says so.
        let mut p = full();
        p.brief = Some("  \n ".into());
        p.region = RegionLine::NoneYet;
        p.edits = Some(EditLog {
            base: BaseEntry::Picked,
            earlier: 0,
            edits: vec![],
        });
        p.notes.clear();
        let block = project_block(&p, Some(&OverviewState::AlreadySent));
        assert_eq!(
            block,
            "[Project]\nBrief: (none yet)\nMap: 1200×900 px\n\
             Overview: unchanged since an earlier message\nCurrent region: none yet\n\
             Edits on the map now, oldest first:\nBase: picked from a New image job\n[/Project]"
        );
        // The other overview states and the dropped-in base.
        p.edits.as_mut().unwrap().base = BaseEntry::Dropped("sketch.png".into());
        p.region = RegionLine::Omitted;
        let block = project_block(&p, Some(&OverviewState::NotAttached("turn limit".into())));
        assert!(block.contains("Overview: not attached (turn limit)\n"));
        assert!(block.contains("Base: dropped in sketch.png\n"));
        assert!(!block.contains("Current region"));
        // One earlier edit: singular.
        p.edits.as_mut().unwrap().earlier = 1;
        assert!(project_block(&p, None).contains("(1 earlier edit not listed)\n"));
        assert!(!project_block(&p, None).contains("Overview:"));
    }

    #[test]
    fn fr_prm_50_nine_where_words_at_the_boundaries() {
        let at = |x, y, w, h| where_word(PxRect { x, y, w, h }, 900, 900);
        // Centres in each third of a 900 × 900 map (thirds at 300 and 600).
        assert_eq!(at(0, 0, 100, 100), "top left");
        assert_eq!(at(400, 0, 100, 100), "top");
        assert_eq!(at(800, 0, 100, 100), "top right");
        assert_eq!(at(0, 400, 100, 100), "left");
        assert_eq!(at(400, 400, 100, 100), "centre");
        assert_eq!(at(800, 400, 100, 100), "right");
        assert_eq!(at(0, 800, 100, 100), "bottom left");
        assert_eq!(at(400, 800, 100, 100), "bottom");
        assert_eq!(at(800, 800, 100, 100), "bottom right");
        // A centre exactly on a third line belongs to the third after it.
        assert_eq!(at(250, 250, 100, 100), "centre", "centre (300, 300)");
        assert_eq!(at(249, 249, 100, 100), "top left", "centre (299, 299)");
        assert_eq!(at(550, 550, 100, 100), "bottom right", "centre (600, 600)");
        assert_eq!(at(549, 549, 100, 100), "centre", "centre (599, 599)");
        // Half-pixel centres (odd sizes) and the whole map.
        assert_eq!(at(249, 0, 101, 1), "top left", "centre x 299.5");
        assert_eq!(at(250, 0, 101, 1), "top", "centre x 300.5");
        assert_eq!(at(0, 0, 900, 900), "centre");
        // A region touching the far edge stays in range.
        assert_eq!(at(899, 899, 1, 1), "bottom right");
    }

    #[test]
    fn fr_prm_51_prompt_is_one_line_cut_at_300_chars() {
        assert_eq!(one_line_prompt("  a\n  stone\tfloor "), "a stone floor");
        let long = "é".repeat(310);
        let cut = one_line_prompt(&long);
        assert_eq!(cut.chars().count(), 301);
        assert!(cut.ends_with('…'));
        assert_eq!(one_line_prompt(&"x".repeat(300)), "x".repeat(300));
    }

    fn patch(job_id: Option<Ulid>, region: Option<Value>, rect: Option<Rect>) -> Layer {
        let mut l = Layer::original(id(), 10, 10);
        l.kind = LayerKind::Patch;
        l.file = Some("x.png".into());
        l.job_id = job_id;
        l.region = region;
        l.rect = rect;
        l
    }

    fn write_job(dir: &Path, id: Ulid, typed: Option<&str>, final_prompt: &str) {
        let mut job = serde_json::json!({
            "schema_version": 1, "id": id,
            "created_at": "2026-12-17T10:00:00.000Z", "updated_at": "2026-12-17T10:00:00.000Z",
            "state": "closed", "final_prompt": final_prompt,
            "region": {"inner": {"x": 1, "y": 2, "w": 3, "h": 4}},
        });
        if let Some(t) = typed {
            job["typed_prompt"] = serde_json::json!(t);
        }
        let d = dir.join(job_dir(id));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(JOB_FILE), job.to_string()).unwrap();
    }

    #[test]
    fn fr_prm_51_edit_log_from_layers() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, broken, missing) = (id(), id(), id(), id());
        write_job(dir.path(), a, Some("a kitchen"), "a kitchen. Blend in.");
        write_job(dir.path(), b, None, "a well\nwith a bucket");
        let d = dir.path().join(job_dir(broken));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(JOB_FILE), "{ not json").unwrap();
        let inner = serde_json::json!({"inner": {"x": 400.0, "y": 300.0, "w": 300.0, "h": 200.0}});
        let layers = vec![
            Layer::original(id(), 1200, 900),
            patch(Some(a), Some(inner), None),
            // No region on the layer: the job's, then the placement.
            patch(Some(b), None, None),
            patch(Some(broken), None, None),
            patch(Some(missing), None, None),
            patch(None, None, None),
        ];
        let log = edit_log(dir.path(), &layers, Some("working/rooms.png")).unwrap();
        assert_eq!(log.base, BaseEntry::Original("rooms.png".into()));
        assert_eq!(log.earlier, 0);
        let px = |x, y, w, h| PxRect { x, y, w, h };
        assert_eq!(
            log.edits,
            vec![
                EditEntry {
                    n: 1,
                    details: Some((px(400, 300, 300, 200), "a kitchen".into()))
                },
                EditEntry {
                    n: 2,
                    details: Some((px(1, 2, 3, 4), "a well with a bucket".into()))
                },
                EditEntry {
                    n: 3,
                    details: None
                },
                EditEntry {
                    n: 4,
                    details: None
                },
                EditEntry {
                    n: 5,
                    details: None
                },
            ]
        );
        // No bottom image: no log.
        assert!(edit_log(dir.path(), &[], None).is_none());
        // A picked base and a dropped one.
        let base = |job_id| {
            Layer::base(
                id(),
                BaseImage {
                    file: "working/001 crypt 01.png".into(),
                    content_hash: "h".into(),
                    width: 10,
                    height: 10,
                    job_id,
                    candidate_id: None,
                },
            )
        };
        let picked = edit_log(dir.path(), &[base(Some(a))], None).unwrap();
        assert_eq!(picked.base, BaseEntry::Picked);
        let dropped = edit_log(dir.path(), &[base(None)], None).unwrap();
        assert_eq!(dropped.base, BaseEntry::Dropped("001 crypt 01.png".into()));
    }

    #[test]
    fn fr_prm_51_only_the_newest_40_patches_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let mut layers = vec![Layer::original(id(), 100, 100)];
        layers.extend((0..52).map(|_| patch(Some(id()), None, None)));
        let log = edit_log(dir.path(), &layers, None).unwrap();
        assert_eq!(log.earlier, 12);
        assert_eq!(log.edits.len(), MAX_EDITS);
        assert_eq!(log.edits[0].n, 13);
        assert_eq!(log.edits.last().unwrap().n, 52);
        let p = ProjectContext {
            brief: None,
            brief_updated_at: None,
            brief_unreadable: false,
            map_size: Some((100, 100)),
            overview: None,
            region: RegionLine::Omitted,
            edits: Some(log),
            notes: vec![],
        };
        let block = project_block(&p, None);
        assert!(block.contains("(12 earlier edits not listed)\n13. (details unavailable)\n"));
        assert!(block.contains("52. (details unavailable)\n[/Project]"));
    }

    fn ctx(host: ChatHost, images: Vec<ChatImage>) -> ChatContext {
        ChatContext {
            host,
            kind: crate::manifest::Kind::Map,
            images,
            typed_prompt: String::new(),
            helpers: vec![],
            blend_instruction: None,
            final_prompt: String::new(),
            model: ChatModel {
                id: String::new(),
                name: String::new(),
            },
            controls: vec![],
            facts: vec![],
        }
    }

    #[test]
    fn fr_prm_49_overview_position_and_drop_first_on_new_image() {
        let p = full();
        // Region edit: second, after the overlay; first when there is none.
        let mut c = ctx(
            ChatHost::Rgn,
            vec![img("rgn:overlay", ChatImageRole::RegionOverlay)],
        );
        attach_overview(&p, &mut c);
        let ids: Vec<&str> = c.images.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["rgn:overlay", "map:overview"]);
        let mut c = ctx(ChatHost::Rgn, vec![]);
        attach_overview(&p, &mut c);
        assert_eq!(c.images[0].id, "map:overview");
        // New image: last, so the 6-image cap drops it first.
        let refs: Vec<ChatImage> = std::iter::once(img("structure:s", ChatImageRole::Structure))
            .chain((0..5).map(|i| img(&format!("ref:{i}"), ChatImageRole::Reference)))
            .collect();
        let mut c = ctx(ChatHost::Gen, refs);
        attach_overview(&p, &mut c);
        assert_eq!(c.images.last().unwrap().id, "map:overview");
        let mut sent = c.images.clone();
        let dropped = limit_images(&mut sent);
        assert_eq!(sent.len(), CHAT_MAX_IMAGES);
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].id, "map:overview");
        assert_eq!(
            overview_state(&p, true, &sent, &[]),
            Some(OverviewState::NotAttached("turn limit".into()))
        );
        // With room it is numbered by its place among the sent images.
        let few = vec![
            img("structure:s", ChatImageRole::Structure),
            p.overview.clone().unwrap().unwrap(),
        ];
        assert_eq!(
            overview_state(&p, true, &few, &[]),
            Some(OverviewState::Sent(2))
        );
        assert_eq!(
            overview_state(&p, true, &[], &few[1..]),
            Some(OverviewState::AlreadySent)
        );
        assert_eq!(
            overview_state(&p, false, &[], &[]),
            Some(OverviewState::NotAttached("images are off".into()))
        );
        // A build failure: not attached, and a fact (FR-PRM-41).
        let mut q = full();
        q.overview = Some(Err("the map is still loading".into()));
        let mut c = ctx(ChatHost::Rgn, vec![]);
        attach_overview(&q, &mut c);
        assert!(c.images.is_empty());
        assert_eq!(c.facts.len(), 1);
        assert_eq!(
            overview_state(&q, true, &[], &[]),
            Some(OverviewState::NotAttached(
                "the map is still loading".into()
            ))
        );
        // No bottom image: no line.
        q.overview = None;
        assert_eq!(overview_state(&q, true, &[], &[]), None);
    }
}
