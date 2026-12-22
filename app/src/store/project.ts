// App-wide state shared by features: the open asset project and its save state.
// Holds no domain logic: every change is a core command, and the store keeps its result.
import { useSyncExternalStore } from 'react';

import {
  api,
  ApiError,
  hasCore,
  onEvent,
  type ConflictKeep,
  type ProjectSnapshot,
  type RevisionEntry,
} from '../api';

/** The PRJ status-bar segment's states (asset-project §7). */
export type SaveStatus =
  | { kind: 'saved'; at: string }
  | { kind: 'saving' }
  | { kind: 'unchanged'; at: string }
  | { kind: 'failed'; code: string; message: string; retrying: boolean }
  | { kind: 'conflict' };

export interface ProjectState {
  project: ProjectSnapshot | null;
  save: SaveStatus;
  /** Last command error worth showing in a banner. */
  error: { code: string; message: string } | null;
  busy: boolean;
  /** The project folder being opened, or the last one that failed to open (Retry). */
  opening: string | null;
  /** Bumped after every commit this UI knows of, so panels reload their lists. */
  revision: number;
  /** Walk owner-UX L3: the one discard / restore notice, shown next to where the user acted
   *  (Results, the tracker or Storage); a newer one replaces it wherever it was. */
  trashNotice: TrashNotice | null;
  /** Bumped per project folder when it may have changed (⟳, window focus, an Add), so every
   *  list of it reloads: the project panel's and New image's sketches (walk-gen L2). */
  folders: Record<string, number>;
}

export interface TrashNotice {
  at: 'results' | 'tracker' | 'storage';
  text: string;
  /** #61: Discard all's toast offers Undo (puts every result back as it was). */
  undo?: () => void;
}

const initial: ProjectState = {
  project: null,
  save: { kind: 'saved', at: '' },
  error: null,
  busy: false,
  opening: null,
  revision: 0,
  trashNotice: null,
  folders: {},
};

let state: ProjectState = initial;
const listeners = new Set<() => void>();
let listening = false;
/** Why the close guards are asked: the project closes, it is renamed and stays open
 *  (FR-PRJ-56), or it is deleted (FR-PRJ-57). A question is worded for each (R111, R112);
 *  apart from the wording a delete is a close. */
export type LeaveReason = 'close' | 'rename' | 'delete';
/** A feature's say before the open project closes, ahead of PRJ's own `unsaved` check (EXP's
 *  "Cancel the export and close?", EDT's last mask submit, R55). Returns true to allow it now;
 *  false to hold the close and later call `proceed` (once) or `cancel`. */
export type CloseGuard = (proceed: () => void, cancel: () => void, why: LeaveReason) => boolean;
const closeGuards = new Set<CloseGuard>();
/** Writes what a feature still holds back (a debounced draft, the last mask), without asking
 *  anything: null if nothing waits, else the write; it rejects with the error if it failed.
 *  A save runs these first (FR-PRJ-19, 23), and the feature's close guard uses the same one. */
export type Flush = () => Promise<void> | null;
const flushes = new Set<Flush>();
/** Bumped when the open project starts to close, switch or be deleted: what waited for a flush
 *  compares it, since `project` changes only once the core answered. */
let visit = 0;
/** Closes, switches and deletes the core hasn't answered yet: no save starts meanwhile, since the
 *  core could run it in the next project. */
let leaving = 0;
/** The save that runs, and the visit it belongs to: the next one waits for it. */
let savingNow: { visit: number; done: Promise<void> } | null = null;
/** Told the folder and the id of the open project that was just deleted, before home shows
 *  (FR-PRJ-57). The id is what identifies it: a path kept from before a rename is out of date. */
export type DeletedListener = (projectDir: string, projectId: string) => void;
const deletedListeners = new Set<DeletedListener>();
/** R110: the features whose close question is on screen (EXP's "Cancel the export and close?"). */
const closeQuestions = new Set<string>();

/** Called with the snapshot after a sync conflict is resolved (FR-PRJ-36). On Keep other,
 *  features that keep draft state (RGN, REF, EXP, EDT's mask) reload it from the kept version,
 *  so a later save can't write the version not kept back over it (walk 2 N1). On Keep this
 *  their state is this machine's version already, and saves again. */
export type ResolvedListener = (project: ProjectSnapshot, keep: ConflictKeep) => void;
const resolvedListeners = new Set<ResolvedListener>();

/** Asks the guards in turn; a held guard's `proceed` asks the ones after it. Runs `go` once all
 *  allowed it, `cancel` if one cancels. */
function askGuards(go: () => void, cancel: () => void, why: LeaveReason = 'close'): void {
  const list = [...closeGuards];
  const from = (start: number): void => {
    for (const [i, guard] of list.entries()) {
      if (i >= start && !guard(() => from(i + 1), cancel, why)) return;
    }
    go();
  };
  from(0);
}

function set(patch: Partial<ProjectState>): void {
  state = { ...state, ...patch };
  for (const l of listeners) l();
}

export function errorOf(e: unknown): { code: string; message: string } {
  return e instanceof ApiError
    ? { code: e.code, message: e.message }
    : { code: 'ui', message: String(e) };
}

/** §11: the project folder was moved or renamed while open (`not_found` with
 *  `detail.reason = folder_moved`). */
export function isFolderMovedError(e: unknown): boolean {
  return (
    e instanceof ApiError && (e.detail as { reason?: unknown } | null)?.reason === 'folder_moved'
  );
}

/** §11: the folder-moved state features act on (the save segment failed with it, or the
 *  project's warnings carry it). It clears with the next commit. */
export function folderMoved(s: ProjectState): boolean {
  return (
    (s.save.kind === 'failed' && s.save.code === 'folder_moved') ||
    !!s.project?.warnings.some((w) => w.code === 'folder_moved')
  );
}

/** What a panel shows instead of its figures while the folder is moved (never OS text). */
export const FOLDER_MOVED_TEXT =
  'The project folder was moved or renamed outside Pocket Forge. Reopen it from home.';

/** The save-state code of a failed save: `folder_moved` (§11, `not_found` with that
 *  `detail.reason`), else the error code. */
function saveCode(e: unknown): string {
  return isFolderMovedError(e) ? 'folder_moved' : errorOf(e).code;
}

function savedAt(p: ProjectSnapshot): string {
  return p.committed_at ?? p.revisions.at(-1)?.created_at ?? '';
}

/** The save segment for a freshly read snapshot: Conflict while one is open (§7), else Saved. */
function settled(p: ProjectSnapshot): SaveStatus {
  return p.warnings.some((w) => w.code === 'conflict')
    ? { kind: 'conflict' }
    : { kind: 'saved', at: savedAt(p) };
}

/** The banner text for `project:spool-dropped`, from codes only (no paths). */
export function spoolDroppedMessage(op: string, code: string): string {
  const what = op === 'add_candidates' ? 'Results of a job' : 'A job status update';
  return `${what} waiting to be saved couldn’t be applied and was discarded (${code.replace(/_/g, ' ')}).`;
}

/** The save segment for a save that failed. */
function failedSave(e: unknown): SaveStatus {
  const err = errorOf(e);
  return err.code === 'conflict'
    ? { kind: 'conflict' }
    : { kind: 'failed', ...err, code: saveCode(e), retrying: false };
}

/** Runs every feature's flush: null if nothing waits. Rejects with the first error once all of
 *  them ended, and the save segment shows it (another flush's commit may have set it to Saved). */
function writeWaiting(): Promise<void> | null {
  const writes = [...flushes].map((f) => f()).filter((w) => w !== null);
  if (!writes.length) return null;
  const at = visit;
  return Promise.allSettled(writes).then((ended) => {
    const failed = ended.find((r) => r.status === 'rejected');
    if (!failed) return;
    if (state.project && visit === at) set({ save: failedSave(failed.reason) });
    throw failed.reason;
  });
}

function bump(): void {
  set({ revision: state.revision + 1 });
}

/** Open-time warnings a feature cleared (`clearWarning`): a later snapshot read keeps them out,
 *  since the core computes its list at open only. Reset per open project. */
const cleared = new Set<string>();

/** The snapshot as this window shows it: without the warnings it cleared. */
function shown(p: ProjectSnapshot): ProjectSnapshot {
  if (!p.warnings.some((w) => cleared.has(w.code))) return p;
  return { ...p, warnings: p.warnings.filter((w) => !cleared.has(w.code)) };
}

/** The window's own restores (History, undo / redo of an accept or a pick): running, and the
 *  revisions they made. Only these re-apply a revision's draft (FR-PRJ-60, FR-PRJ-23). */
let restoring = 0;
const ownRestores = new Set<string>();

/** Bumped per foreign-head reload, so only the newest snapshot lands. */
let headSeq = 0;

/** FR-PRJ-60: a commit moved the head away from the one this window holds (another caller's
 *  pick or accept through the MCP endpoint, or a commit whose result the window hasn't read yet).
 *  The snapshot is read again: base image, layers, read-only state and warnings. Nothing here
 *  touches a draft: the panels keep what the owner typed. */
async function reloadForeignHead(projectId: string): Promise<void> {
  const seq = ++headSeq;
  try {
    const project = await api.project.get();
    if (seq !== headSeq || !project || project.project_id !== projectId) return;
    if (state.project?.project_id !== projectId) return;
    set({ project: shown(project) });
    bump();
  } catch {
    // Keep the last snapshot; the next commit tries again.
  }
}

/** Same folder, whichever slashes or case the path uses (Windows). */
function samePath(a: string, b: string): boolean {
  const norm = (x: string) => x.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
  return norm(a) === norm(b);
}

/** FR-PRJ-62: how a show request ended in this window. */
export type ShowResult = 'opened' | 'unsaved' | 'cancelled' | 'failed';

/** Core events that change the save state (asset-project §9). */
function listen(): void {
  if (listening || !hasCore()) return;
  listening = true;
  const on = (p: Promise<unknown>) => p.catch(() => undefined);
  on(
    onEvent('project:committed', ({ head_revision }) => {
      const p = state.project;
      if (!p) return;
      // FR-PRJ-60: a head this window doesn't hold: read the snapshot again.
      if (head_revision && head_revision !== p.head_revision) void reloadForeignHead(p.project_id);
      // A commit means the folder is back: the core drops its folder_moved warning too.
      const warnings = p.warnings.filter((w) => w.code !== 'folder_moved');
      set({
        save: { kind: 'saved', at: new Date().toISOString() },
        ...(warnings.length !== p.warnings.length ? { project: { ...p, warnings } } : {}),
      });
      bump();
    }),
  );
  on(
    // FR-PRJ-61: another caller (an agent) added files to a folder: its lists reload.
    onEvent('project:folder-changed', ({ project_id, folder }) => {
      if (state.project?.project_id === project_id) projectStore.folderChanged(folder);
    }),
  );
  on(
    onEvent('project:save-failed', ({ reason, retrying }) => {
      if (!state.project) return;
      set({
        save: { kind: 'failed', code: reason, message: reason.replace(/_/g, ' '), retrying },
      });
    }),
  );
  on(
    onEvent('project:spool-dropped', ({ project_id, op, code }) => {
      // BL-25: a write that waited in the spool was refused for good; say so, don't drop silently.
      if (state.project?.project_id !== project_id) return;
      set({ error: { code: 'spool_dropped', message: spoolDroppedMessage(op, code) } });
      bump();
    }),
  );
  on(
    onEvent('project:conflict', () => {
      // FR-PRJ-35: found mid-session; the snapshot's warnings now carry `conflict` too.
      if (state.project) set({ save: { kind: 'conflict' } });
      void projectStore.reload().then(() => {
        if (state.project) set({ save: { kind: 'conflict' } });
      });
    }),
  );
}

/** Runs what ends the open project's visit (close, switch, delete). */
async function leave<T>(run: () => Promise<T>): Promise<T> {
  visit++;
  leaving++;
  try {
    return await run();
  } finally {
    leaving--;
  }
}

/** `open` once the guards allowed it. */
const openNow = (path: string): Promise<boolean> => leave(() => openPath(path));

async function openPath(path: string): Promise<boolean> {
  set({ busy: true, error: null, opening: path });
  try {
    if (state.project) {
      // `unsaved` (FR-PRJ-21): a save is still waiting; opening would drop it, so stay and say
      // why (the core's `project_open` doesn't ask). Other refusals don't block the open.
      const refused = await api.project.close().then(
        () => null,
        (e: unknown) => errorOf(e),
      );
      if (refused?.code === 'unsaved') {
        set({ error: refused, busy: false, opening: null });
        return false;
      }
    }
    const project = await api.project.open(path);
    cleared.clear();
    // A conflict found at open shows as Conflict, not Saved (walk 2 N3).
    set({ project, save: settled(project), busy: false, opening: null, trashNotice: null });
    bump();
    return true;
  } catch (e) {
    set({ project: null, error: errorOf(e), busy: false });
    return false;
  }
}

/** Asks the close guards before the open project is renamed or deleted (FR-PRJ-56, 57): the
 *  debounced drafts and the last mask are flushed, and a running export asks first. Resolves
 *  false if a guard cancelled. */
function guardsAllow(why: LeaveReason): Promise<boolean> {
  return new Promise((resolve) =>
    askGuards(
      () => resolve(true),
      () => resolve(false),
      why,
    ),
  );
}

/** Takes the core's snapshot after a rename or a refused delete (FR-PRJ-56, 57). The project is
 *  the same one, so features keep their state (mask, prompt, view). If nothing is open any more
 *  (the reopen failed), home shows. */
async function resync(): Promise<void> {
  try {
    const project = await api.project.get();
    if (project) set({ project });
    else set({ project: null, save: initial.save, trashNotice: null });
  } catch (e) {
    set({ error: errorOf(e) });
  }
  bump();
}

/** `close` once the guards allowed it. */
const closeNow = (force: boolean): Promise<void> => leave(() => closeOpen(force));

async function closeOpen(force: boolean): Promise<void> {
  try {
    await api.project.close(force);
  } catch (e) {
    // `unsaved` (FR-PRJ-21): stay open and say why.
    const err = errorOf(e);
    if (err.code === 'unsaved') {
      set({ error: err });
      return;
    }
  }
  set({ project: null, save: initial.save, error: null, trashNotice: null });
  bump();
}

/** `save` once the save before it ended; `at` is the visit it was asked in. */
async function saveNow(label: string | undefined, at: number): Promise<void> {
  if (!state.project || visit !== at) return;
  const before = state.save;
  const saving: SaveStatus = { kind: 'saving' };
  // The project is closing or another one is open: no revision, and nothing to show. If that
  // close was refused, the segment doesn't stay on Saving….
  const left = (): boolean => {
    if (visit === at) return false;
    if (state.save === saving) set({ save: before });
    return true;
  };
  set({ save: saving });
  try {
    const writing = writeWaiting();
    if (writing) {
      await writing;
      if (left()) return;
      set({ save: saving }); // the flush's own commit said Saved
    }
    const rev = await api.project.saveRevision(label);
    const project = await api.project.get();
    if (left()) return;
    set({ project: project ?? state.project, save: { kind: 'saved', at: rev.created_at } });
  } catch (e) {
    if (left() || !state.project) return; // closed meanwhile: nothing to show it on
    set({
      save:
        errorOf(e).code === 'unchanged'
          ? { kind: 'unchanged', at: savedAt(state.project) }
          : failedSave(e),
    });
  }
  bump();
}

export const projectStore = {
  get: (): ProjectState => state,
  subscribe(listener: () => void): () => void {
    listen();
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  /** Test helper: back to the initial state. */
  reset(): void {
    set(initial);
  },

  /** R110: a feature's close question shows or went (`owner` names it). */
  setCloseQuestion(owner: string, shown: boolean): void {
    if (closeQuestions.has(owner) === shown) return;
    if (shown) closeQuestions.add(owner);
    else closeQuestions.delete(owner);
    for (const l of listeners) l();
  },

  /** R110: a close question is on screen: a feature's, or PRJ's "Close anyway?" (`unsaved`). */
  closeAsking(): boolean {
    return closeQuestions.size > 0 || (!!state.project && state.error?.code === 'unsaved');
  },

  /** Registers a close guard (see `CloseGuard`); returns its removal. */
  addCloseGuard(guard: CloseGuard): () => void {
    closeGuards.add(guard);
    return () => closeGuards.delete(guard);
  },

  /** Registers a feature's flush (see `Flush`); returns its removal. */
  addFlush(flush: Flush): () => void {
    flushes.add(flush);
    return () => flushes.delete(flush);
  },

  /** Writes what is waiting before an action that makes a revision (accept, re-tune). Rejects if
   *  a write failed; false if the project closed or switched meanwhile. Either way: no revision. */
  async flush(): Promise<boolean> {
    const at = visit;
    if (leaving) return false;
    try {
      await writeWaiting();
    } catch (e) {
      if (visit === at) throw e; // else it isn't the open project's failure
    }
    return visit === at;
  },

  /** Opens a project folder (FR-PRJ-14). Closing the open one asks the close guards first. */
  async open(path: string): Promise<boolean> {
    if (!state.project) return openNow(path);
    return new Promise((resolve) =>
      askGuards(
        () => void openNow(path).then(resolve),
        () => resolve(false),
      ),
    );
  },

  /** Back to the home grid. The close guards are asked first; `force` closes although a save is
   *  still pending (FR-PRJ-21). Resolves once closed, refused or cancelled (callers check
   *  whether a project is still open). */
  async close(force = false): Promise<void> {
    return new Promise((resolve) => askGuards(() => void closeNow(force).then(resolve), resolve));
  },

  /** FR-PRJ-56: renames the open project from the left panel. The project stays open under
   *  its new name with its history; no folder-moved banner, and the mask, prompt and view stay.
   *  Returns the error to show under the name, or null (also when nothing changed). */
  async rename(name: string): Promise<{ code: string; message: string } | null> {
    const p = state.project;
    const wanted = name.trim();
    if (!p || wanted === p.name) return null;
    if (!(await guardsAllow('rename')) || state.project?.project_id !== p.project_id) return null;
    try {
      await api.project.rename(p.project_dir, wanted);
    } catch (e) {
      // All or nothing: it is still open under its old name (or, if that failed too, closed).
      await resync();
      return errorOf(e);
    }
    await resync();
    return null;
  },

  /** Registers a `DeletedListener`; returns its removal. */
  onDeleted(listener: DeletedListener): () => void {
    deletedListeners.add(listener);
    return () => deletedListeners.delete(listener);
  },

  /** FR-PRJ-57: deletes the open project. The UI asked first ("Delete <name>?"), and only now,
   *  after the user confirmed, the close guards run (the drafts are flushed, a running export
   *  asks), so cancelling the confirmation changes nothing (R111). It moves to Recently deleted
   *  and the home grid shows. Returns the error to show, or null (also when a guard cancelled:
   *  the project stays open). */
  async remove(): Promise<{ code: string; message: string } | null> {
    const p = state.project;
    if (!p) return null;
    if (!(await guardsAllow('delete')) || state.project?.project_id !== p.project_id) return null;
    try {
      await leave(() => api.project.delete(p.project_dir));
    } catch (e) {
      await resync();
      return errorOf(e);
    }
    // Before home shows: nothing asks for an image of the deleted project again.
    for (const l of deletedListeners) l(p.project_dir, p.project_id);
    set({ project: null, save: initial.save, error: null, trashNotice: null });
    bump();
    return null;
  },

  /** Re-reads the open project (after a restore, relink, …). */
  async reload(): Promise<void> {
    if (!state.project) return;
    try {
      const project = await api.project.get();
      set({ project: project && shown(project) });
    } catch (e) {
      set({ error: errorOf(e) });
    }
    bump();
  },

  /** The window's own `project_restore_revision` (History, undo / redo): marked as the
   *  window's before it runs, since `project:committed` arrives before its result. */
  async ownRestore(revId: string): Promise<RevisionEntry> {
    restoring++;
    try {
      const rev = await api.project.restoreRevision(revId);
      ownRestores.add(rev.id);
      return rev;
    } finally {
      restoring--;
    }
  },

  /** FR-PRJ-60: whether the head `revId` comes from the window's own restore (or one is running).
   *  Only then does a feature re-apply the revision's draft. */
  isOwnRestore(revId: string | null): boolean {
    return restoring > 0 || (!!revId && ownRestores.has(revId));
  },

  /** FR-PRJ-62, FR-MCP-21: an agent's show request opens `path` through the close guards, as
   *  switching projects does: pending saves are flushed, the export question is asked, and a close
   *  PRJ refuses with `unsaved` stays open with its "Close anyway?" question. `live` false once
   *  the request expired: a guard answered after that doesn't open it. */
  async show(path: string, live: () => boolean = () => true): Promise<ShowResult> {
    const p = state.project;
    if (p && samePath(p.project_dir, path)) return 'opened';
    const outcome = (ok: boolean): ShowResult =>
      ok ? 'opened' : state.project && state.error?.code === 'unsaved' ? 'unsaved' : 'failed';
    if (!p) return outcome(await openNow(path));
    return new Promise((resolve) =>
      askGuards(
        () => {
          // The request expired while a guard question waited (the agent got `timeout`): the
          // owner's late answer doesn't switch projects any more.
          if (!live()) return resolve('cancelled');
          void openNow(path).then((ok) => resolve(outcome(ok)));
        },
        () => resolve('cancelled'),
      ),
    );
  },

  /** Ctrl+S and History's Save: a `save` revision if anything changed since the head
   *  (FR-PRJ-23). What the panels still hold back is written first (FR-PRJ-19); if that fails
   *  there is no revision. A second save waits for the first, so an edit typed in between is
   *  saved too. */
  save(label?: string): Promise<void> {
    if (leaving) return Promise.resolve();
    const at = visit;
    const done =
      savingNow?.visit === at ? savingNow.done.then(() => saveNow(label, at)) : saveNow(label, at);
    const mine = { visit: at, done };
    savingNow = mine;
    return done.finally(() => {
      if (savingNow === mine) savingNow = null;
    });
  },

  /** Restores a revision as a new `restore` revision (FR-PRJ-23, 43). */
  async restore(revId: string): Promise<void> {
    if (!state.project) return;
    const before = state.save;
    set({ save: { kind: 'saving' } });
    try {
      const rev = await projectStore.ownRestore(revId);
      const project = await api.project.get();
      set({
        project: project ? shown(project) : state.project,
        save: { kind: 'saved', at: rev.created_at },
      });
    } catch (e) {
      if (!state.project) return; // closed meanwhile: nothing to show it on
      const err = errorOf(e);
      const code = saveCode(e);
      // A refusal that writes nothing (unknown or missing revision) leaves the segment as it
      // was; one that couldn't write never says Saved (FR-PRJ-21, §7).
      set({
        error: err,
        save:
          code === 'folder_moved'
            ? { kind: 'failed', code, message: '', retrying: false }
            : code === 'conflict'
              ? { kind: 'conflict' }
              : code === 'locked' || code === 'io'
                ? { kind: 'failed', ...err, retrying: false }
                : before.kind === 'saving'
                  ? settled(state.project)
                  : before,
      });
    }
    bump();
  },

  /** Registers a `ResolvedListener`; returns its removal. */
  onResolved(listener: ResolvedListener): () => void {
    resolvedListeners.add(listener);
    return () => resolvedListeners.delete(listener);
  },

  /** After `project_resolve_conflict` (FR-PRJ-36): re-reads the project and has the features
   *  reload their draft state from the kept version. */
  async resolved(keep: ConflictKeep): Promise<void> {
    if (!state.project) return;
    try {
      const project = await api.project.get();
      if (project) {
        set({ project, save: settled(project) });
        for (const l of resolvedListeners) l(project, keep);
      }
    } catch (e) {
      set({ error: errorOf(e) });
    }
    bump();
  },

  /** A write of `projectId`'s draft failed (`project_put_draft`): the save segment must not say
   *  Saved. The next commit sets it back (FR-PRJ-21; PRJ's own retry is separate). Nothing shows
   *  once another project is open, here or already in the core (it refused the id). */
  draftSaveFailed(e: unknown, projectId: string): void {
    if (state.project?.project_id !== projectId) return;
    if (e instanceof ApiError && e.code === 'unknown_id' && e.field === 'project_id') return;
    set({ save: { kind: 'failed', ...errorOf(e), code: saveCode(e), retrying: false } });
  },

  /** A feature's call failed with `folder_moved` (§11): the save segment and banner say so,
   *  and every feature sees `folderMoved` (Storage clears, Generate is blocked). */
  noteFolderMoved(): void {
    if (!state.project || folderMoved(state)) return;
    set({ save: { kind: 'failed', code: 'folder_moved', message: '', retrying: false } });
  },

  /** A project folder may have changed (⟳, focus, an Add, Explorer): its lists reload. */
  folderChanged(folder: string): void {
    set({ folders: { ...state.folders, [folder]: (state.folders[folder] ?? 0) + 1 } });
  },

  /** Shows the discard / restore notice where the user acted (replacing any other). */
  setTrashNotice(notice: TrashNotice | null): void {
    set({ trashNotice: notice });
  },

  /** Drops an open-time warning that no longer applies (RGN: `resumable` once no job is left
   *  running, walk D7). The core's list is computed at open only. */
  clearWarning(code: string): void {
    cleared.add(code);
    const p = state.project;
    if (!p || !p.warnings.some((w) => w.code === code)) return;
    set({ project: { ...p, warnings: p.warnings.filter((w) => w.code !== code) } });
  },

  setError(error: { code: string; message: string } | null): void {
    set({ error });
  },

  clearError(): void {
    set({ error: null });
  },
};

export function useProjectState(): ProjectState {
  return useSyncExternalStore(projectStore.subscribe, projectStore.get, projectStore.get);
}
