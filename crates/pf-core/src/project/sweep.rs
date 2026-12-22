//! Open-time recovery (FR-PRJ-20, 24, 28, 29; schema §3): temp files, the job and revision
//! indexes, roll-forward of commit follow-ups, trash file moves, and the orphan sweep of
//! `.pforge/`. User-owned folders, and files the app didn't name, are never swept (FR-PRJ-47).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde_json::json;
use ulid::Ulid;

use super::{OpenProject, RevisionRefs, Warning, commit, read_json, write_job};
use crate::context::Context;
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::fsx;
use crate::job::{JOB_FILE, JobFile, JobState};
use crate::library;
use crate::manifest::*;
use crate::naming;
use crate::prompt::chat::thread::CHAT_DIR;
use crate::settings::Settings;

/// Deletes temp files in the app-owned parts of a project (FR-PRJ-20). In `exports/` (BL-32) and
/// `.pforge/chat/` (#78) only stale ones: a fresh temp may be a running export's, which
/// FR-EXP-17's sweep keeps too, or the thread save of a chat turn that a rename just stopped.
pub(super) fn remove_temp_files(dir: &Path) {
    fsx::remove_temp_files_shallow(dir);
    for sub in [WORKING_DIR, RESULTS_DIR] {
        fsx::remove_temp_files(&dir.join(sub));
    }
    let pforge = dir.join(PFORGE_DIR);
    fsx::remove_temp_files_shallow(&pforge);
    for entry in std::fs::read_dir(&pforge).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) && entry.file_name() != CHAT_DIR {
            fsx::remove_temp_files(&entry.path());
        }
    }
    for sub in [pforge.join(CHAT_DIR), dir.join(EXPORTS_DIR)] {
        fsx::remove_stale_temp_files(&sub, fsx::STALE_TEMP_FILE_AGE);
    }
}

fn read_dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The job files that could be read, and whether any could not (cloud-only while offline, a
/// sync still writing it): then what the jobs reference isn't fully known (R102).
fn load_jobs(dir: &Path) -> (BTreeMap<Ulid, JobFile>, bool) {
    let mut jobs = BTreeMap::new();
    let mut unreadable = false;
    for name in read_dir_names(&dir.join(JOBS_DIR)) {
        let path = dir.join(JOBS_DIR).join(&name).join(JOB_FILE);
        if !path.is_file() {
            continue;
        }
        match read_json::<JobFile>(&path) {
            Ok(job) => {
                jobs.insert(job.id, job);
            }
            Err(e) => {
                unreadable = true;
                tracing::warn!(error = %e, "job file unreadable; skipped");
            }
        }
    }
    (jobs, unreadable)
}

/// The revision files that could be read, and whether any could not (R102, as [`load_jobs`]).
fn load_revisions(dir: &Path) -> (Vec<RevisionFile>, bool) {
    let mut revs = vec![];
    let mut unreadable = false;
    for name in read_dir_names(&dir.join(REVISIONS_DIR)) {
        if !name.ends_with(".json") || name.contains(fsx::TEMP_MARKER) {
            continue;
        }
        match read_json::<RevisionFile>(&dir.join(REVISIONS_DIR).join(&name)) {
            Ok(rev) => revs.push(rev),
            Err(e) => {
                unreadable = true;
                tracing::warn!(error = %e, "revision file unreadable; skipped");
            }
        }
    }
    revs.sort_by_key(|r| (r.seq, r.created_at, r.id));
    (revs, unreadable)
}

/// Loads the job files (authoritative, R2) and the revision files, and rebuilds the manifest's
/// `jobs[]` and `revisions[]` indexes from them in memory (written at the next commit).
pub(super) fn load_history(p: &mut OpenProject) -> CoreResult<()> {
    let (jobs, jobs_unreadable) = load_jobs(&p.dir);
    p.jobs = jobs;
    let old_rows: BTreeMap<Ulid, Extra> = p
        .manifest
        .jobs
        .iter()
        .map(|j| (j.id, j.extra.clone()))
        .collect();
    let mut rows: Vec<JobIndex> = p
        .jobs
        .values()
        .map(|j| JobIndex {
            id: j.id,
            state: j.state,
            iteration: j.iteration.as_ref().map(|i| i.n),
            extra: old_rows.get(&j.id).cloned().unwrap_or_default(),
        })
        .collect();
    // A job whose file isn't here (yet) keeps its index row.
    for old in &p.manifest.jobs {
        if !p.jobs.contains_key(&old.id) {
            rows.push(old.clone());
        }
    }
    p.manifest.jobs = rows;

    let (revs, revs_unreadable) = load_revisions(&p.dir);
    let mut refs = RevisionRefs {
        incomplete: jobs_unreadable || revs_unreadable,
        ..RevisionRefs::default()
    };
    let mut entries: Vec<RevisionEntry> = revs.iter().map(|r| r.entry()).collect();
    for r in &revs {
        refs.add(r);
    }
    for old in &p.manifest.revisions {
        if !entries.iter().any(|e| e.id == old.id) {
            entries.push(old.clone());
        }
    }
    entries.sort_by_key(|e| (e.seq, e.created_at, e.id));
    p.manifest.revisions = entries;
    p.refs = refs;
    Ok(())
}

/// Roll-forward and sweep on open (FR-PRJ-20, 29, schema §3). Nothing is written in a
/// read-only project.
pub(super) fn on_open(ctx: &Context, install_id: Ulid, p: &mut OpenProject) -> CoreResult<()> {
    let mut lost = vec![];
    if p.read_only.is_none() {
        // FR-PRJ-34, OQ-PRJ-10 A: settle job.json copies before rolling jobs forward.
        super::conflict::settle_job_copies(ctx, p);
        super::conflict::settle_chat_copies(ctx, p);
        let now = ctx.now();
        let ids: Vec<Ulid> = p.jobs.keys().copied().collect();
        for id in ids {
            let Some(job) = p.jobs.get(&id) else { continue };
            let mut next = job.clone();
            let mine: Vec<&Candidate> = p
                .manifest
                .candidates
                .iter()
                .filter(|c| c.job_id == id)
                .collect();
            let target = match job.state {
                // FR-PRJ-29 / R102: no handle was saved before the crash. Not while this process
                // is submitting it, nor while it's young (another machine may be).
                JobState::Requested if job.requested_gone(&ctx.submitting, now) => {
                    Some(JobState::Lost)
                }
                // Candidates committed, the `fetched` follow-up wasn't.
                JobState::Succeeded if !mine.is_empty() => Some(JobState::Fetched),
                _ => None,
            };
            if let Some(t) = target {
                if t == JobState::Fetched {
                    next.candidate_ids = mine.iter().map(|c| c.id).collect();
                }
                if t == JobState::Lost {
                    next.error = Some(crate::job::lost_before_handle_error());
                }
                let _ = next.transition(t, now);
            }
            // Accepted, or nothing left to compare, but the `closed` follow-up wasn't written.
            if next.state == JobState::Fetched
                && !mine.is_empty()
                && (mine.iter().any(|c| c.status == CandidateStatus::Accepted)
                    || mine.iter().all(|c| c.status != CandidateStatus::New))
            {
                let _ = next.transition(JobState::Closed, now);
                next.resolved_at.get_or_insert(now);
            }
            if next != *job {
                if job.state == JobState::Requested {
                    lost.push(id);
                }
                write_job(ctx, p, &next)?;
                if let Some(row) = p.manifest.jobs.iter_mut().find(|r| r.id == id) {
                    row.state = next.state;
                }
                p.jobs.insert(id, next);
            }
        }
        apply_file_moves(p);
        // Nothing is committed while a conflict waits for the user's pick (FR-PRJ-36).
        if p.conflict.is_none() {
            // R102: with a revision or job file unreadable, nothing is called an orphan.
            let orphans = find_orphans(p).unwrap_or_default();
            if !orphans.is_empty() || !super::conflict::side_copies(p).is_empty() {
                let swept = commit(ctx, install_id, p, |ctx, _, m, plan| {
                    plan.keep_at = true;
                    if !orphans.is_empty() {
                        super::store::trash_files(ctx, m, TrashKind::Orphan, orphans, "orphan");
                    }
                    Ok(())
                });
                match swept {
                    Ok(_) => {}
                    // R108: a locked project.json doesn't fail the open; the sweep waits for
                    // the next open (nothing moved: the trash moves follow the commit).
                    Err(e) if e.code == ErrorCode::Locked => {
                        tracing::warn!("open sweep deferred: project.json is locked");
                        return finish(p, lost);
                    }
                    Err(e) => return Err(e),
                }
            }
            // FR-PRJ-32: items older than 30 days are deleted. Not fatal: retried next open.
            if let Err(e) = super::retention::purge_expired(ctx, install_id, p) {
                tracing::warn!(error = %e, "trash purge failed; retried at the next open");
            }
        }
    }
    finish(p, lost)
}

/// The open's job warnings: interrupted submits marked lost, and jobs that can resume.
fn finish(p: &mut OpenProject, lost: Vec<Ulid>) -> CoreResult<()> {
    if !lost.is_empty() {
        p.warnings.push(Warning {
            code: "lost",
            message: format!(
                "{} job(s) were interrupted before the provider accepted them.",
                lost.len()
            ),
            detail: json!({ "job_ids": lost }),
        });
    }
    let resumable: Vec<serde_json::Value> = p
        .jobs
        .values()
        .filter(|j| !j.state.is_terminal())
        .map(|j| json!({ "job_id": j.id, "state": j.state }))
        .collect();
    if !resumable.is_empty() {
        p.warnings.push(Warning {
            code: "resumable",
            message: format!("{} job(s) can resume.", resumable.len()),
            detail: json!({ "jobs": resumable }),
        });
    }
    Ok(())
}

/// Brings files in line with the committed manifest (schema §3, §4.8): files of trash items move
/// into `.pforge/trash/<id>/…`, and a live candidate or job input missing from its place is moved
/// back from the trash (a star, restore or re-pick). Iteration folders left empty are removed
/// (FR-PRJ-31). Failures are logged and retried at the next commit or open.
pub(crate) fn apply_file_moves(p: &OpenProject) {
    let m = &p.manifest;
    let mut trashed: HashSet<&str> = HashSet::new();
    for item in &m.trash {
        for from in &item.files {
            trashed.insert(from);
            let (src, dst) = (p.path(from), p.path(&item.trashed_path(from)));
            if src.exists() && !dst.exists() {
                match fsx::move_file(&src, &dst) {
                    Ok(()) => remove_empty_result_dir(p, from),
                    Err(e) => tracing::warn!(error = %e, "trash move failed; retried later"),
                }
            }
        }
    }
    let mut live: Vec<String> = m
        .candidates
        .iter()
        .filter(|c| c.trash_id.is_none())
        .map(|c| c.file.clone())
        .collect();
    live.extend(p.jobs.values().flat_map(|j| j.input_files()));
    for rel in live {
        if trashed.contains(rel.as_str()) || p.path(&rel).exists() {
            continue;
        }
        let found = read_dir_names(&p.path(TRASH_DIR))
            .into_iter()
            .map(|id| p.path(&format!("{TRASH_DIR}/{id}/{rel}")))
            .find(|c| c.is_file());
        if let Some(src) = found
            && let Err(e) = fsx::move_file(&src, &p.path(&rel))
        {
            tracing::warn!(error = %e, "restore from the trash failed; retried later");
        }
    }
}

fn remove_empty_result_dir(p: &OpenProject, rel: &str) {
    if let Some((dir, _)) = rel.rsplit_once('/')
        && dir.starts_with(&format!("{RESULTS_DIR}/"))
    {
        fsx::remove_dir_if_empty(&p.path(dir));
    }
}

/// How old a job folder without a `job.json` must be before its files count as orphans: a
/// younger one may still be syncing (its `job.json` arrives later), and the mask it uses isn't
/// known yet. An older one is left over from a crash between the input PNGs and `job.json`.
const JOBLESS_FOLDER_AGE: std::time::Duration = std::time::Duration::from_secs(7 * 86_400);

/// True if every file in `dir` was last modified more than [`JOBLESS_FOLDER_AGE`] ago.
fn all_files_old(dir: &Path) -> bool {
    let now = std::time::SystemTime::now();
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .all(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > JOBLESS_FOLDER_AGE)
        })
}

/// Files in `.pforge/` that no manifest field, revision or job file references (FR-PRJ-20).
/// `None` when that can't be known this open (R102): a revision or job file is unreadable, or a
/// job folder's `job.json` hasn't arrived yet. Then nothing is swept.
fn find_orphans(p: &OpenProject) -> Option<Vec<String>> {
    if p.refs.incomplete {
        return None;
    }
    let m = &p.manifest;
    let mut layers: HashSet<Ulid> = p.refs.layers.clone();
    layers.extend(m.layers.iter().map(|l| l.id));
    let mut masks: HashSet<Ulid> = p.refs.masks.clone();
    masks.extend(m.masks.iter().map(|k| k.id));
    masks.extend(m.draft.as_ref().and_then(|d| d.mask_id));
    masks.extend(m.layers.iter().filter_map(|l| l.mask_id));
    masks.extend(p.jobs.values().filter_map(|j| j.mask_id));
    let in_trash: HashSet<&str> = m
        .trash
        .iter()
        .flat_map(|i| i.files.iter().map(String::as_str))
        .collect();
    let id_png = |name: &str| {
        name.strip_suffix(".png")
            .and_then(|s| s.parse::<Ulid>().ok())
    };

    let mut orphans = vec![];
    for (dir, keep) in [(LAYERS_DIR, &layers), (MASKS_DIR, &masks)] {
        for name in read_dir_names(&p.path(dir)) {
            let rel = format!("{dir}/{name}");
            if p.path(&rel).is_file() && !id_png(&name).is_some_and(|id| keep.contains(&id)) {
                orphans.push(rel);
            }
        }
    }
    for name in read_dir_names(&p.path(JOBS_DIR)) {
        let job_dir = format!("{JOBS_DIR}/{name}");
        if p.path(&format!("{job_dir}/{JOB_FILE}")).exists() {
            // A known job folder, or one whose file is still syncing: never swept.
            continue;
        }
        if !all_files_old(&p.path(&job_dir)) {
            return None;
        }
        for file in read_dir_names(&p.path(&job_dir)) {
            let rel = format!("{job_dir}/{file}");
            if p.path(&rel).is_file() {
                orphans.push(rel);
            }
        }
    }
    for name in read_dir_names(&p.path(PFORGE_DIR)) {
        let rel = format!("{PFORGE_DIR}/{name}");
        let known = rel == THUMB_FILE
            || naming::is_conflict_copy(&name, "thumb.jpg")
            || (name.starts_with("project.v") && name.ends_with(".json"));
        if !known && p.path(&rel).is_file() {
            orphans.push(rel);
        }
    }
    orphans.retain(|o| !in_trash.contains(o.as_str()));
    Some(orphans)
}

/// FR-PRJ-24: a manifest rebuilt from the newest revision, the revision files and the job files.
/// `None` if the folder has no revisions (then it isn't a project).
pub(super) fn rebuild_manifest(
    ctx: &Context,
    settings: &Settings,
    dir: &Path,
) -> CoreResult<Option<Manifest>> {
    let (revs, _) = load_revisions(dir);
    let Some(newest) = revs.last() else {
        return Ok(None);
    };
    let original = rebuild_original(ctx, dir, &revs)?;
    let (jobs, _) = load_jobs(dir);
    let accepted: HashSet<Ulid> = newest
        .layers
        .iter()
        .filter_map(|l| l.candidate_id)
        .collect();
    let candidates = candidates_from_jobs(dir, &jobs, &accepted);
    let masks = rebuild_masks(dir, newest, &jobs);
    let kind = library::kind_of_folder(dir).unwrap_or(Kind::Map);
    let first = &revs[0];
    Ok(Some(Manifest {
        schema_version: MANIFEST_SCHEMA_VERSION,
        project_id: ctx.new_id(),
        kind,
        created_at: first.created_at,
        commit: Commit {
            seq: 0,
            install_id: settings.install_id,
            at: ctx.now(),
        },
        original,
        layers: newest.layers.clone(),
        masks,
        draft: newest.draft.clone(),
        jobs: vec![],
        candidates,
        revisions: revs.iter().map(|r| r.entry()).collect(),
        head_revision: newest.id,
        trash: vec![],
        export: None,
        extra: Extra::new(),
    }))
}

/// Candidates listed in the jobs' `candidate_ids[]` whose files are in their iteration folder
/// (schema §4.7: a rebuild adds them as `new`, `invalid` if the file won't decode, `accepted`
/// if a layer uses it).
fn candidates_from_jobs(
    dir: &Path,
    jobs: &BTreeMap<Ulid, JobFile>,
    accepted: &HashSet<Ulid>,
) -> Vec<Candidate> {
    let mut candidates = vec![];
    for job in jobs.values() {
        let Some(it) = &job.iteration else { continue };
        let files = read_dir_names(&dir.join(&it.dir));
        for (index, id) in job.candidate_ids.iter().enumerate() {
            let prefix = format!("{:02}.", index + 1);
            let Some(name) = files.iter().find(|f| f.starts_with(&prefix)) else {
                continue;
            };
            let rel = format!("{}/{name}", it.dir);
            let probe = pf_imaging::probe_file(&dir.join(&rel)).ok();
            let accepted = accepted.contains(id);
            candidates.push(Candidate {
                id: *id,
                job_id: job.id,
                index: index as u32,
                file: rel,
                format: probe.map_or("unknown".into(), |i| i.format.as_str().into()),
                width: probe.map_or(0, |i| i.width),
                height: probe.map_or(0, |i| i.height),
                seed: None,
                provider_meta: serde_json::Value::Null,
                status: match (accepted, probe) {
                    (true, _) => CandidateStatus::Accepted,
                    (false, Some(_)) => CandidateStatus::New,
                    (false, None) => CandidateStatus::Invalid,
                },
                starred: false,
                trash_id: None,
                purged_at: None,
                extra: Extra::new(),
            });
        }
    }
    candidates
}

/// FR-PRJ-36: after a conflict resolve, candidates the kept manifest doesn't list but a job
/// file does are added (schema §4.7).
pub(super) fn add_missing_candidates(p: &mut OpenProject) {
    let accepted: HashSet<Ulid> = p
        .manifest
        .layers
        .iter()
        .filter_map(|l| l.candidate_id)
        .collect();
    let known: HashSet<Ulid> = p.manifest.candidates.iter().map(|c| c.id).collect();
    let add: Vec<Candidate> = candidates_from_jobs(&p.dir, &p.jobs, &accepted)
        .into_iter()
        .filter(|c| !known.contains(&c.id))
        .collect();
    p.manifest.candidates.extend(add);
}

/// The original for a rebuilt manifest: none for a project made by Generate new (its `r0` stack is
/// empty, FR-GEN-02); otherwise the first file in `working/` that no revision names as a base
/// image (FR-GEN-27).
fn rebuild_original(
    ctx: &Context,
    dir: &Path,
    revs: &[RevisionFile],
) -> CoreResult<Option<Original>> {
    if revs.first().is_some_and(|r0| r0.layers.is_empty()) {
        return Ok(None);
    }
    let bases: HashSet<String> = revs
        .iter()
        .flat_map(|r| &r.layers)
        .filter(|l| l.kind == LayerKind::Base)
        .filter_map(|l| l.file.clone())
        .collect();
    let working = dir.join(WORKING_DIR);
    let name = read_dir_names(&working)
        .into_iter()
        .find(|n| {
            !n.contains(fsx::TEMP_MARKER)
                && working.join(n).is_file()
                && !bases.contains(&format!("{WORKING_DIR}/{n}"))
        })
        .ok_or_else(|| {
            CoreError::new(
                ErrorCode::Corrupt,
                "project.json is missing and working/ holds no original to rebuild it from",
            )
        })?;
    let path = working.join(&name);
    library::hydrate_if_needed(ctx, &path)?;
    let info = pf_imaging::probe_file_complete(&path).map_err(super::probe_error)?;
    let meta = std::fs::metadata(&path).map_err(|e| CoreError::io("reading the original", &e))?;
    Ok(Some(Original {
        file: format!("{WORKING_DIR}/{name}"),
        content_hash: fsx::hash_file(&path)
            .map_err(|e| CoreError::io("hashing the original", &e))?,
        size: meta.len(),
        mtime: super::mtime_of(&meta),
        width: info.width,
        height: info.height,
        format: info.format.as_str().into(),
        extra: Extra::new(),
    }))
}

/// Masks whose rect is known: the draft's (its region) and each job's (its region).
fn rebuild_masks(dir: &Path, newest: &RevisionFile, jobs: &BTreeMap<Ulid, JobFile>) -> Vec<Mask> {
    let rect_of = |region: &serde_json::Value| {
        serde_json::from_value::<Rect>(region.get("inner")?.clone()).ok()
    };
    let mut known: BTreeMap<Ulid, Rect> = BTreeMap::new();
    if let Some(d) = &newest.draft
        && let (Some(id), Some(r)) = (d.mask_id, d.region.as_ref().and_then(rect_of))
    {
        known.insert(id, r);
    }
    for j in jobs.values() {
        if let (Some(id), Some(r)) = (j.mask_id, rect_of(&j.region)) {
            known.insert(id, r);
        }
    }
    known
        .into_iter()
        .filter(|(id, _)| dir.join(mask_file(*id)).is_file())
        .map(|(id, rect)| Mask {
            id,
            file: mask_file(id),
            rect,
            created_at: newest.created_at,
            extra: Extra::new(),
        })
        .collect()
}
