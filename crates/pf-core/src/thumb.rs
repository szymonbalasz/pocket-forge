//! Home-grid thumbnails `.pforge/thumb.jpg` (FR-PRJ-50, OQ-PRJ-13 A): the working image,
//! ≤ 512 px long side, JPEG q80. Written in the background after creation and after each commit
//! that changes `layers[]`, temp → rename, outside the commit; it never blocks one. Missing or
//! older than the last layer change → rebuilt on open. A queued job keeps the folder path it was
//! made with, so it writes only while that folder still holds its project (BL-59, #78): after a
//! rename another project may have taken the old name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use serde_json::json;
use ulid::Ulid;

use crate::context::{Context, EventSink};
use crate::fsx;
use crate::manifest::{LayerKind, MANIFEST_FILE, Manifest, REVISIONS_DIR, THUMB_FILE};

pub const THUMB_MAX_SIDE: u32 = 512;
pub const THUMB_QUALITY: u8 = 80;

/// One thumbnail to write. Built on the calling thread from the committed manifest.
#[derive(Debug, Clone)]
pub struct ThumbJob {
    pub project_id: Ulid,
    pub dir: PathBuf,
    /// `layers[0]`'s file; `None` with no image: the thumbnail is removed and the card shows a
    /// placeholder (FR-GEN-03).
    pub original: Option<PathBuf>,
    /// Visible patch layers in draw order: file, top-left, opacity.
    pub patches: Vec<(PathBuf, i64, i64, f32)>,
    /// The temp file name, from the ID seam.
    pub temp: PathBuf,
}

impl ThumbJob {
    pub fn new(ctx: &Context, dir: &Path, m: &Manifest) -> Self {
        let patches = m
            .layers
            .iter()
            .filter(|l| l.kind == LayerKind::Patch && l.visible)
            .filter_map(|l| {
                let (file, rect) = (l.file.as_ref()?, l.rect?);
                Some((dir.join(file), rect.x, rect.y, l.opacity as f32))
            })
            .collect();
        let target = dir.join(THUMB_FILE);
        ThumbJob {
            project_id: m.project_id,
            dir: dir.to_path_buf(),
            original: m.base_file().map(|f| dir.join(f)),
            patches,
            temp: fsx::temp_path(ctx, &target),
        }
    }

    /// True while the job's folder holds its project: `project.json` there has its ID. False
    /// once the folder is gone or another project took its name (FR-PRJ-50, #78).
    fn owns_folder(&self) -> Result<bool, String> {
        #[derive(serde::Deserialize)]
        struct Owner {
            project_id: Ulid,
        }
        match fsx::read_while_locked(&self.dir.join(MANIFEST_FILE)) {
            Ok(bytes) => serde_json::from_slice::<Owner>(&bytes)
                .map(|o| o.project_id == self.project_id)
                .map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Renders and writes the thumbnail. False if the folder isn't this project's any more:
    /// then nothing in it changes. Errors are returned for logging only.
    pub fn run(&self) -> Result<bool, String> {
        let target = self.dir.join(THUMB_FILE);
        let Some(original) = &self.original else {
            // No image (yet, or again after undoing the first pick, FR-GEN-29).
            if !self.owns_folder()? {
                return Ok(false);
            }
            return match std::fs::remove_file(&target) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(true),
            };
        };
        let patches: Vec<_> = self
            .patches
            .iter()
            .map(|(path, x, y, opacity)| pf_imaging::thumbnail::ThumbPatch {
                path,
                x: *x,
                y: *y,
                opacity: *opacity,
            })
            .collect();
        let (jpeg, _, _) = pf_imaging::thumbnail::working_thumbnail_jpeg(
            original,
            &patches,
            THUMB_MAX_SIDE,
            THUMB_QUALITY,
        )
        .map_err(|e| e.to_string())?;
        // Looked at here too, so that not even the temp file lands in another project.
        if !self.owns_folder()? {
            return Ok(false);
        }
        let written = (|| {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&self.temp)?;
            f.write_all(&jpeg)?;
            f.sync_all()
        })();
        let done = written
            .map_err(|e: std::io::Error| e.to_string())
            .and_then(|()| self.put_in_place());
        if !matches!(done, Ok(true)) {
            let _ = std::fs::remove_file(&self.temp);
        }
        done
    }

    /// Renames the temp file to the thumbnail, unless the folder was taken over meanwhile.
    fn put_in_place(&self) -> Result<bool, String> {
        if !self.owns_folder()? {
            return Ok(false);
        }
        fsx::rename_with_retry(&self.temp, &self.dir.join(THUMB_FILE))
            .map_err(|e| e.to_string())?;
        Ok(true)
    }
}

/// True if the thumbnail is missing or older than the newest revision file (every layer change
/// writes a revision). Compares file times only, so it works under a fake clock.
pub fn needs_rebuild(dir: &Path) -> bool {
    let mtime = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(thumb) = mtime(&dir.join(THUMB_FILE)) else {
        return true;
    };
    let newest = std::fs::read_dir(dir.join(REVISIONS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| mtime(&e.path()))
        .max();
    newest.is_some_and(|n| n > thumb)
}

/// The thumbnail worker: one background thread, started on the first request. Requests for the
/// same project coalesce (only the newest is rendered).
#[derive(Clone)]
pub struct Thumbnails {
    tx: Arc<Mutex<Option<Sender<ThumbJob>>>>,
    events: Arc<dyn EventSink>,
    inline: bool,
}

impl std::fmt::Debug for Thumbnails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumbnails")
            .field("inline", &self.inline)
            .finish_non_exhaustive()
    }
}

impl Thumbnails {
    pub fn new(ctx: &Context) -> Self {
        Thumbnails {
            tx: Arc::default(),
            events: ctx.events.clone(),
            inline: ctx.inline_background,
        }
    }

    /// Queues a thumbnail. Never blocks on the render.
    pub fn request(&self, job: ThumbJob) {
        if self.inline {
            finish(&*self.events, &job, job.run());
            return;
        }
        let mut tx = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        if tx.is_none() {
            let (send, recv) = channel();
            let events = self.events.clone();
            let spawned = std::thread::Builder::new()
                .name("pf-thumbnails".into())
                .spawn(move || worker(&recv, &*events));
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "can't start the thumbnail worker");
                return;
            }
            *tx = Some(send);
        }
        if let Some(send) = tx.as_ref()
            && send.send(job).is_err()
        {
            *tx = None;
        }
    }
}

fn worker(recv: &Receiver<ThumbJob>, events: &dyn EventSink) {
    while let Ok(first) = recv.recv() {
        // Coalesce whatever queued up meanwhile: the newest request per project wins.
        let mut latest: HashMap<PathBuf, ThumbJob> = HashMap::new();
        latest.insert(first.dir.clone(), first);
        while let Ok(more) = recv.try_recv() {
            latest.insert(more.dir.clone(), more);
        }
        for job in latest.into_values() {
            finish(events, &job, job.run());
        }
    }
}

fn finish(events: &dyn EventSink, job: &ThumbJob, result: Result<bool, String>) {
    match result {
        Ok(true) => events.emit(
            "project:thumb-updated",
            json!({ "project_id": job.project_id }),
        ),
        Ok(false) => {}
        Err(e) => tracing::warn!(dir = %job.dir.display(), error = %e, "thumbnail not written"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Kind;
    use crate::test_support::*;

    /// A thumbnail job of a project that was renamed after it was queued, and the project that
    /// took the old name since (BL-59, #78).
    fn taken_over(e: &Env) -> (ThumbJob, PathBuf) {
        let dir = e.project("Crypt");
        let job = ThumbJob::new(&e.ctx, &dir, &e.open(&dir).manifest);
        rename_dir(&dir, &dir.with_file_name("Vault"));
        let src = e.outside("other/Crypt.png", &png_bytes(40, 30, 200));
        let items = e.create(Kind::Map, &[src]);
        let crate::create::CreateItem::Created { path, .. } = &items[0] else {
            panic!("{items:?}")
        };
        assert_eq!(path, &dir, "another project took the old name");
        (job, dir)
    }

    #[test]
    fn fr_prj_50_a_queued_thumbnail_never_lands_in_a_project_that_took_the_name() {
        let e = env();
        let (job, other) = taken_over(&e);
        let before = tree(&other);
        Thumbnails::new(&e.ctx).request(job.clone());
        assert_eq!(tree(&other), before, "nothing is written into it");
        assert!(
            !e.events
                .names()
                .contains(&"project:thumb-updated".to_owned()),
            "and nothing says so"
        );
        // Not even a temp file for a moment: one that can't be created would be an error.
        let blocked = ThumbJob {
            temp: other.join("no-such-folder").join("t"),
            ..job
        };
        assert_eq!(blocked.run(), Ok(false));
    }

    #[test]
    fn fr_prj_50_a_folder_taken_over_after_the_temp_write_keeps_its_own_thumbnail() {
        let e = env();
        let (job, other) = taken_over(&e);
        let thumb = other.join(THUMB_FILE);
        std::fs::write(&thumb, b"its own").unwrap();
        std::fs::write(&job.temp, b"the renamed project's").unwrap();
        assert_eq!(job.put_in_place(), Ok(false));
        assert_eq!(std::fs::read(&thumb).unwrap(), b"its own");
    }

    #[test]
    fn fr_prj_50_a_job_with_no_image_never_removes_another_projects_thumbnail() {
        let e = env();
        let (mut job, other) = taken_over(&e);
        job.original = None;
        let thumb = other.join(THUMB_FILE);
        std::fs::write(&thumb, b"its own").unwrap();
        assert_eq!(job.run(), Ok(false));
        assert!(thumb.is_file());
        // In its own folder it still does (FR-GEN-03).
        job.dir = other.with_file_name("Vault");
        std::fs::write(job.dir.join(THUMB_FILE), b"stale").unwrap();
        assert_eq!(job.run(), Ok(true));
        assert!(!job.dir.join(THUMB_FILE).exists());
    }
}
