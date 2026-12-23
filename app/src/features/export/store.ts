// Export panel state (EXP §7, §9). No domain logic: settings, plan and the export itself are core
// commands; the store keeps their results and follows the `export:*` events.
import { useSyncExternalStore } from 'react';

import {
  api,
  ApiError,
  onEvent,
  type CreatureSize,
  type Events,
  type ExportFormat,
  type ExportPhase,
  type ExportPlan,
  type ExportSettingsInput,
} from '../../api';
import { projectHasImage } from '../../shared/generateTabs';
import { projectStore, type LeaveReason } from '../../store/project';
import {
  emptyForm,
  errorText,
  formHasSource,
  formOf,
  invalidSettingsError,
  ORIGINAL_FAILED,
  overallFraction,
  phaseWeights,
  settingsOf,
  type ExportForm,
  type FieldError,
  type OriginalState,
  type PhaseWeights,
} from './view';

/** What another feature may set at once ({@link applyExportSettings}). */
export type ExportSettingsPatch = {
  creature_size?: CreatureSize | null;
  target_px_per_square?: number | null;
  format?: ExportFormat;
};
export type ExportSettingsListener = (
  projectId: string,
  settings: ExportSettingsInput,
  by: 'user' | 'apply',
) => void;

export interface ExportRun {
  /** Null until `export_start` returns; events for this project's one export still apply. */
  exportId: string | null;
  phase: ExportPhase;
  /** The current phase's own fraction, as the event sent it. */
  fraction: number;
  /** The whole export's fraction (weighted phases, never goes back): the bar and the status. */
  overall: number;
  weights: PhaseWeights;
  canceling: boolean;
}

/** FR-EXP-34: an export another caller started (an agent through the MCP endpoint), shown as a
 *  non-blocking line; it changes none of the panel's settings. */
export interface AgentExport {
  exportId: string;
  phase: ExportPhase;
  fraction: number;
  /** Null while it runs. `file`: the exported file's name. */
  outcome:
    | null
    | { kind: 'done'; file: string }
    | { kind: 'failed'; code: string; text: string }
    | { kind: 'canceled' };
}

export interface ExportState {
  projectId: string | null;
  /** The project has no image yet (FR-GEN-03): its settings work, a plan and Start don't. */
  noImage: boolean;
  expanded: boolean;
  form: ExportForm;
  /** The settings the core last accepted (or loaded); null while they load. */
  settings: ExportSettingsInput | null;
  fieldError: FieldError | null;
  plan: ExportPlan | null;
  /** The settings `plan` was made for: Start waits until they are the accepted ones, or it would
   *  replace a file the button never named (FR-EXP-15). */
  planFor: ExportSettingsInput | null;
  planError: string | null;
  /** The project's base image has transparent pixels, by the last plan that knew (FR-EXP-37). */
  transparent: boolean;
  original: OriginalState;
  run: ExportRun | null;
  done: Events['export:done'] | null;
  error: { code: string; message: string } | null;
  /** Bumped by Ctrl+E so the panel moves focus into the section. */
  focusTick: number;
  /** The project is closing while an export runs: "Cancel the export and close?" (EXP §7). */
  closeAsk: boolean;
  /** What the question is asked for: a close, a rename of the open project ("Cancel the
   *  export and rename?", FR-PRJ-56, R111) or its delete ("… and delete?", FR-PRJ-57, R112). */
  closeWhy: LeaveReason;
  /** A menu export or Save as of this project runs (#63, FR-EXP-33): Start reads busy, and a
   *  close, rename or delete asks first as for the panel's own export. */
  menuBusy: boolean;
  /** FR-EXP-34: the last export another caller started, while it runs and after it ended. */
  agentRun: AgentExport | null;
}

const initial: ExportState = {
  projectId: null,
  noImage: false,
  expanded: false,
  form: emptyForm,
  settings: null,
  fieldError: null,
  plan: null,
  planFor: null,
  planError: null,
  transparent: false,
  original: { kind: 'loading' },
  run: null,
  done: null,
  error: null,
  focusTick: 0,
  closeAsk: false,
  closeWhy: 'close',
  menuBusy: false,
  agentRun: null,
};

let state: ExportState = initial;
const listeners = new Set<() => void>();
let syncSeq = 0;
let prefetched: string | null = null;
let listening: Promise<void> | null = null;
/** The closes the export question holds (R109): a second close while it's asked (← Home after
 *  the window X) joins the first instead of replacing it, so no close is ever left waiting. */
let held: { proceed: () => void; cancel: () => void }[] = [];
let guarding = false;
/** Bumped per Start and whenever a run is abandoned (project change), so a late `export_start`
 *  answer never names the wrong run. */
let runSeq = 0;
/** Exports this panel no longer follows (a closed project's): their late events are ignored even
 *  while the next run doesn't know its own id yet. */
const retired = new Set<string>();
/** Menu exports whose `export_start` / `export_file` hasn't answered yet (#63): their early
 *  events are theirs, never another caller's. */
let menuStarting = 0;
/** Loads, edits and applies reach the core one at a time, in the order they were made: each
 *  sends a whole record, so an older one must never land on a newer one (#79). */
let turn: Promise<unknown> = Promise.resolve();
/** Bumped when a load or an apply replaces the form. */
let rebases = 0;
/** One list per load or apply on its way: the edits made meanwhile, put back on top of its form. */
const collecting = new Set<Partial<ExportForm>[]>();
/** `state.settings` came from the core; false when it couldn't be read. */
let known = false;
const settingsListeners = new Set<ExportSettingsListener>();
/** Cancels the running menu export (#63), set while one of this project's runs. */
let menuCancel: (() => Promise<void>) | null = null;

/** PRJ close guard: hold the close while an export runs and ask first (OQ-EXP-09). */
function closeGuard(proceed: () => void, cancel: () => void, why: LeaveReason): boolean {
  if (!state.run && !state.menuBusy) return true;
  // A close that joins a rename's question (or the other way round) is asked as a close.
  const closeWhy = held.length > 0 && state.closeWhy !== why ? 'close' : why;
  held.push({ proceed, cancel });
  set({ closeAsk: true, closeWhy, expanded: true });
  return false;
}

/** Takes every held close out (each is answered once). */
function takeHeld(): { proceed: () => void; cancel: () => void }[] {
  const all = held;
  held = [];
  return all;
}

/** The export ended (done, failed, canceled): a close it was holding no longer needs the
 *  question, so the banner goes and the close goes on (OQ-EXP-09). True if it let a close go
 *  on: the project is closing, so nothing re-plans (walk-night L4: no late `export_plan`). */
function runEnded(patch: Partial<ExportState>): boolean {
  // A menu export still runs: the question stays for it (FR-EXP-33).
  const waiting = state.menuBusy ? [] : takeHeld();
  set({ ...patch, run: null, ...(state.menuBusy ? {} : { closeAsk: false }) });
  for (const w of waiting) w.proceed();
  return waiting.length > 0;
}

function set(patch: Partial<ExportState>): void {
  state = { ...state, ...patch };
  // R110: the question is a close question on screen (the app's quit deadline waits for it).
  if ('closeAsk' in patch) projectStore.setCloseQuestion('export', state.closeAsk);
  for (const l of listeners) l();
}

function codeOf(e: unknown): { code: string; message: string; field?: string; detail?: unknown } {
  return e instanceof ApiError
    ? { code: e.code, message: e.message, field: e.field, detail: e.detail }
    : { code: 'ui', message: String(e) };
}

function limitOf(detail: unknown): unknown {
  return detail && typeof detail === 'object' ? (detail as { limit?: unknown }).limit : undefined;
}

/** Applies an event only to the current export. */
function isOurs(exportId: string): boolean {
  const run = state.run;
  if (!run) return false;
  return run.exportId === null ? !retired.has(exportId) : run.exportId === exportId;
}

/** FR-EXP-34: an event of an export this window didn't start (not the panel's, not a menu
 *  export's, not one it stopped following). */
function isForeign(exportId: string): boolean {
  return !isOurs(exportId) && !retired.has(exportId) && menuStarting === 0 && !!state.projectId;
}

/** FR-EXP-34: follows another caller's export; returns false if the event isn't one. */
function agentEvent(exportId: string, patch: Partial<AgentExport>): boolean {
  const cur = state.agentRun?.exportId === exportId ? state.agentRun : null;
  if (!cur && !isForeign(exportId)) return false;
  const base: AgentExport = cur ?? { exportId, phase: 'compose', fraction: 0, outcome: null };
  // FR-MCP-20: it shows without a click, so a new agent run opens the section (as the close
  // question does).
  set({ agentRun: { ...base, ...patch }, ...(cur ? {} : { expanded: true }) });
  return true;
}

/** Keeps a plan. FR-EXP-39: it knows whether the image is transparent only once that is decoded,
 *  so a base image that changed since the last decode is asked for again. */
function setPlan(plan: ExportPlan, planFor: ExportSettingsInput): void {
  set({ plan, planFor, ...(plan.transparent === null ? {} : { transparent: plan.transparent }) });
  const { original, projectId, expanded } = state;
  if (!projectId || plan.transparent !== null || original.kind !== 'ready') return;
  prefetched = null;
  set({ original: { kind: 'loading' } });
  if (expanded) void prefetch(projectId);
}

/** The image is decoded: Start is enabled, and a plan that waited for it is made again. */
function originalReady(): void {
  set({ original: { kind: 'ready' } });
  if (state.plan?.transparent === null) void exportStore.refreshPlan();
}

const fileName = (path: string): string => path.split(/[\\/]/).pop() ?? path;

async function prefetch(projectId: string): Promise<void> {
  if (prefetched === projectId || state.noImage) return;
  prefetched = projectId;
  try {
    const r = await api.export.prefetchOriginal();
    if (state.projectId === projectId && r && r.ready === true) originalReady();
  } catch (e) {
    if (state.projectId !== projectId) return;
    // Not for good: the next expand or Start asks again (FR-EXP-28).
    prefetched = null;
    const { code, message } = codeOf(e);
    set({ original: { kind: 'failed', message: errorText(code, message) } });
  }
}

function inTurn<T>(run: () => Promise<T>): Promise<T> {
  const mine = turn.then(run);
  turn = mine.catch(() => undefined);
  return mine;
}

/** The core's settings as the form sends them, so the two compare. */
function normal(s: Partial<ExportSettingsInput>): ExportSettingsInput {
  const r = settingsOf(formOf(s));
  // Numbers from the core always parse.
  return 'settings' in r ? r.settings : (s as ExportSettingsInput);
}

const same = (a: ExportSettingsInput | null, b: ExportSettingsInput) =>
  JSON.stringify(a) === JSON.stringify(b);

/** The form is what the core has: nothing half typed, refused or on its way. */
function formAccepted(): boolean {
  const r = settingsOf(state.form);
  return 'settings' in r && same(state.settings, r.settings);
}

/** The core accepted `settings`: whoever listens hears of a change (never of a load). */
function accepted(settings: ExportSettingsInput, by: 'user' | 'apply'): void {
  const changed = !same(state.settings, settings);
  known = true;
  if (!changed || !state.projectId) return;
  set({ settings });
  for (const l of [...settingsListeners]) l(state.projectId, settings, by);
}

/** The form becomes `settings`, with the edits made meanwhile on top. */
function rebase(settings: ExportSettingsInput, late: Partial<ExportForm>[]): void {
  rebases++;
  const form: ExportForm = Object.assign(formOf(settings), ...late);
  const r = settingsOf(form);
  set({ form, ...('error' in r ? { fieldError: r.error, plan: null } : { fieldError: null }) });
}

/** Why the core refused the settings or the plan. */
function showRefusal(e: unknown): void {
  const err = codeOf(e);
  if (err.code === 'invalid_settings' || err.code === 'invalid_input')
    set({
      fieldError: invalidSettingsError(err.field, limitOf(err.detail)),
      plan: null,
      planError: null,
    });
  else if (err.code === 'no_image') set({ plan: null, fieldError: null, planError: null });
  else set({ plan: null, fieldError: null, planError: errorText(err.code, err.message) });
}

/** Plans the accepted settings; the answer counts only while `seq` is the latest. */
async function planNow(projectId: string, seq: number): Promise<void> {
  const { settings, noImage } = state;
  if (!settings) return;
  if (noImage) {
    set({ plan: null, planError: null, fieldError: null });
    return;
  }
  const stale = () => seq !== syncSeq || state.projectId !== projectId;
  try {
    const plan = await api.export.plan(settings);
    if (stale()) return;
    set({ planError: null, fieldError: null });
    setPlan(plan, settings);
  } catch (e) {
    if (!stale()) showRefusal(e);
  }
}

/** Reads the project's settings into the form and plans them. Not an edit: nothing is sent back
 *  (R101, FR-EXP-25: opening never commits). */
async function load(projectId: string): Promise<void> {
  const late: Partial<ExportForm>[] = [];
  collecting.add(late);
  try {
    await inTurn(async () => {
      if (state.projectId !== projectId) return;
      const s = await api.export.getSettings().catch(() => null);
      if (state.projectId !== projectId) return;
      known = s !== null;
      const settings = normal(s ?? {});
      set({ settings });
      rebase(settings, late);
    });
  } finally {
    collecting.delete(late);
  }
  // An edit made meanwhile plans itself.
  if (state.projectId === projectId && !late.length) await planNow(projectId, ++syncSeq);
}

/** The project got its first image, or an undo took it away (FR-GEN-03, 29). */
function imageChanged(hasImage: boolean): void {
  if (state.noImage === !hasImage) return;
  prefetched = null;
  set({
    noImage: !hasImage,
    plan: null,
    planError: null,
    transparent: false,
    original: { kind: 'loading' },
  });
  if (!hasImage || !state.projectId) return;
  if (state.expanded) void prefetch(state.projectId);
  void exportStore.refreshPlan();
}

/** `base` with `patch` on top. As "Use the grid" in the panel, a cleared creature size takes the
 *  target with it when no grid gives a source (FR-PRE-20). */
function patched(base: ExportSettingsInput, patch: ExportSettingsPatch): ExportSettingsInput {
  const out = { ...base };
  if (patch.creature_size !== undefined) out.creature_size = patch.creature_size;
  if (patch.format !== undefined) out.format = patch.format;
  if (patch.target_px_per_square !== undefined)
    out.target_px_per_square = patch.target_px_per_square;
  else if (patch.creature_size === null && !formHasSource(formOf(out)))
    out.target_px_per_square = null;
  return out;
}

/** Puts `patch` on top of the settings the core last accepted, for this project only (#79). The
 *  panel's form, its plan and the display size follow; something half typed in the form goes.
 *  Resolves once the core has them; rejects with its error, and then nothing has changed. A
 *  project that isn't the open one (any more) is refused with `unknown_id`. */
export async function applyExportSettings(
  projectId: string,
  patch: ExportSettingsPatch,
): Promise<void> {
  const open = () => {
    const { project, opening } = projectStore.get();
    // While another project opens, the core may have it already.
    if (opening !== null || project?.project_id !== projectId)
      throw new ApiError({
        code: 'unknown_id',
        message: 'the project is not open any more',
        field: 'project_id',
      });
    return project;
  };
  // Right after an open the panel may not have rendered yet.
  void exportStore.bind(projectId, projectHasImage(open()));
  const late: Partial<ExportForm>[] = [];
  collecting.add(late);
  try {
    await inTurn(async () => {
      open();
      const base =
        known && state.settings ? state.settings : normal(await api.export.getSettings());
      open();
      const next = patched(base, patch);
      await api.export.setSettings(next);
      if (state.projectId !== projectId) return;
      const settings = normal(next);
      rebase(settings, late);
      accepted(settings, 'apply');
    });
  } finally {
    collecting.delete(late);
  }
  if (state.projectId === projectId && !late.length) void planNow(projectId, ++syncSeq);
}

/** Told after every change of the settings the core accepted, never after a load. `by` says who
 *  made it. Returns the unsubscribe. */
export function onExportSettings(listener: ExportSettingsListener): () => void {
  settingsListeners.add(listener);
  return () => void settingsListeners.delete(listener);
}

export const exportStore = {
  get: (): ExportState => state,
  subscribe(listener: () => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  /** Test helper: back to the initial state. */
  reset(): void {
    syncSeq = 0;
    runSeq++;
    retired.clear();
    menuStarting = 0;
    prefetched = null;
    held = [];
    menuCancel = null;
    turn = Promise.resolve();
    collecting.clear();
    known = false;
    set(initial);
  },

  /** Subscribes to the export events once (EXP §9) and guards project close. */
  listen(): Promise<void> {
    if (!guarding) {
      guarding = true;
      projectStore.addCloseGuard(closeGuard);
      // Walk 2 N1, Keep other: the kept version's settings, so the form can't send ours back.
      projectStore.onResolved((p, keep) => {
        if (keep === 'other' && p.project_id === state.projectId) void exportStore.reloadSettings();
      });
    }
    listening ??= (async () => {
      await onEvent('project:original-ready', () => {
        if (state.projectId) originalReady();
      });
      // R104: the decode failed, so original-ready won't come.
      await onEvent('project:original-failed', (p) => {
        if (state.projectId === p.project_id)
          set({ original: { kind: 'failed', message: errorText(p.code, ORIGINAL_FAILED) } });
      });
      await onEvent('export:progress', (p) => {
        const run = state.run;
        if (!isOurs(p.export_id) || !run) {
          agentEvent(p.export_id, { phase: p.phase, fraction: p.fraction });
          return;
        }
        const overall = Math.max(run.overall, overallFraction(run.weights, p.phase, p.fraction));
        set({ run: { ...run, phase: p.phase, fraction: p.fraction, overall } });
      });
      await onEvent('export:done', (p) => {
        if (!isOurs(p.export_id)) {
          // The file exists now: the plan says Replace.
          if (
            agentEvent(p.export_id, {
              fraction: 1,
              outcome: { kind: 'done', file: fileName(p.path) },
            })
          )
            void exportStore.refreshPlan();
          return;
        }
        if (!runEnded({ done: p, error: null })) void exportStore.refreshPlan();
      });
      await onEvent('export:failed', (p) => {
        if (!isOurs(p.export_id)) {
          agentEvent(p.export_id, {
            outcome: { kind: 'failed', code: p.code, text: errorText(p.code) },
          });
          return;
        }
        if (!runEnded({ error: { code: p.code, message: errorText(p.code) } }))
          void exportStore.refreshPlan();
      });
      await onEvent('export:canceled', (p) => {
        if (isOurs(p.export_id)) runEnded({});
        else agentEvent(p.export_id, { outcome: { kind: 'canceled' } });
      });
    })().catch(() => {
      listening = null;
    });
    return listening;
  },

  /** Follows the open project: loads its settings (FR-EXP-25) and the plan. With no image yet
   *  there is nothing to plan or decode (FR-GEN-03), but the settings count (#79). */
  async bind(projectId: string | null, hasImage = true): Promise<void> {
    if (state.projectId === projectId) {
      if (projectId) imageChanged(hasImage);
      return;
    }
    syncSeq++;
    prefetched = null;
    // What the old project still had on its way stops by itself.
    turn = Promise.resolve();
    known = false;
    // The old project's export (canceled by the close) is no longer ours.
    runSeq++;
    if (state.run?.exportId) retired.add(state.run.exportId);
    set({
      ...initial,
      expanded: state.expanded,
      focusTick: state.focusTick,
      projectId,
      noImage: !hasImage,
    });
    menuCancel = null;
    if (!projectId) return;
    if (state.expanded) void prefetch(projectId);
    await load(projectId);
  },

  /** Re-reads the settings in effect (after a resolved conflict) and re-plans. */
  async reloadSettings(): Promise<void> {
    if (state.projectId) await load(state.projectId);
  },

  setExpanded(expanded: boolean): void {
    set({ expanded });
    if (expanded && state.projectId) void prefetch(state.projectId);
  },

  /** Ctrl+E: expands the section and asks the panel to focus it (EXP §7). */
  focus(): void {
    exportStore.setExpanded(true);
    set({ focusTick: state.focusTick + 1 });
  },

  /** A field changed: session settings, then the plan (FR-EXP-25: no commit per keystroke). */
  edit(patch: Partial<ExportForm>): Promise<void> {
    // "Use the grid" with no grid: a target needs a source, so it goes too (FR-PRE-20).
    const all =
      patch.creatureSize === null && !formHasSource({ ...state.form, ...patch })
        ? { ...patch, target: '' }
        : patch;
    for (const late of collecting) late.push(all);
    set({ form: { ...state.form, ...all } });
    return exportStore.sync();
  },

  /** Sends the form to the core and refreshes the plan; the latest call's plan wins. */
  async sync(): Promise<void> {
    const projectId = state.projectId;
    if (!projectId) return;
    const seq = ++syncSeq;
    const parsed = settingsOf(state.form);
    if ('error' in parsed) {
      set({ fieldError: parsed.error, plan: null, planError: null });
      return;
    }
    const before = rebases;
    const stale = () => seq !== syncSeq || state.projectId !== projectId;
    try {
      const sent = await inTurn(async () => {
        if (state.projectId !== projectId) return false;
        // A load or an apply landed first: this edit is on top of its form now.
        const now = before === rebases ? parsed : settingsOf(state.form);
        if ('error' in now) return false;
        await api.export.setSettings(now.settings);
        if (state.projectId === projectId) accepted(now.settings, 'user');
        return true;
      });
      if (sent && !stale()) await planNow(projectId, seq);
    } catch (e) {
      if (!stale()) showRefusal(e);
    }
  },

  /** Re-plans the accepted settings (after an export, the file exists; after the layer stack
   *  changed, FR-EXP-38, or the image did). An edit on its way or refused plans itself. */
  async refreshPlan(): Promise<void> {
    const { settings, projectId, noImage } = state;
    if (!settings || !projectId || noImage || !formAccepted()) return;
    const stale = () => state.projectId !== projectId || state.settings !== settings;
    try {
      const plan = await api.export.plan(settings);
      if (stale() || !formAccepted()) return;
      set({ fieldError: null, planError: null });
      setPlan(plan, settings);
    } catch (e) {
      // A new image the size doesn't fit (FR-EXP-08): the plan says so. Anything else: the next
      // edit re-plans.
      if (!stale() && formAccepted() && codeOf(e).code === 'invalid_settings') showRefusal(e);
    }
  },

  /** Start or Replace (FR-EXP-15, FR-EXP-21). */
  async start(): Promise<void> {
    const { settings, plan, planFor, run } = state;
    if (!settings || !plan || planFor !== settings || run || exportStore.agentBusy()) return;
    const mine = ++runSeq;
    set({
      run: {
        exportId: null,
        phase: 'compose',
        fraction: 0,
        overall: 0,
        weights: phaseWeights(plan.scale !== 1, settings.format),
        canceling: false,
      },
      done: null,
      error: null,
    });
    try {
      const { export_id } = await api.export.start(settings, plan.exists !== null);
      // Abandoned meanwhile (project change): not this panel's export any more.
      if (mine !== runSeq) {
        retired.add(export_id);
        return;
      }
      // Done or failed may already have arrived for this export.
      if (state.run && state.run.exportId === null)
        set({ run: { ...state.run, exportId: export_id } });
    } catch (e) {
      if (mine !== runSeq) return;
      const err = codeOf(e);
      set({ run: null });
      if (err.code === 'invalid_settings') {
        set({ fieldError: invalidSettingsError(err.field, limitOf(err.detail)) });
        return;
      }
      if (err.code === 'original_unavailable') {
        // Start waits for the original again: ask for it, else Loading would never end.
        set({ original: { kind: 'loading' } });
        if (state.projectId) {
          prefetched = null;
          void prefetch(state.projectId);
        }
      }
      set({ error: { code: err.code, message: errorText(err.code, err.message) } });
      if (err.code === 'exists') await exportStore.refreshPlan();
    }
  },

  /** Cancel (FR-EXP-20). `unknown_id` means it already finished; the events say how. */
  async cancel(): Promise<void> {
    const run = state.run;
    if (!run?.exportId || run.canceling) return;
    set({ run: { ...run, canceling: true } });
    try {
      await api.export.cancel(run.exportId);
    } catch {
      // unknown_id: already finished.
    }
  },

  /** Retry after an error (EXP §7). */
  retry(): Promise<void> {
    set({ error: null });
    return exportStore.start();
  },

  dismissDone(): void {
    set({ done: null });
  },

  /** #63: a menu export or Save as of the open project started (`cancel` stops it) or ended.
   *  Ending lets a close the question held go on, as the panel's export ending does. */
  setMenuRun(cancel: (() => Promise<void>) | null): void {
    menuCancel = cancel;
    if (cancel) {
      set({ menuBusy: true });
      return;
    }
    if (!state.menuBusy) return;
    if (state.run) {
      set({ menuBusy: false });
      return;
    }
    const waiting = takeHeld();
    set({ menuBusy: false, closeAsk: false });
    for (const w of waiting) w.proceed();
  },

  /** #63: events of this export are a menu export's, never the panel's (nor an agent's). */
  ignore(exportId: string): void {
    retired.add(exportId);
    if (state.agentRun?.exportId === exportId) set({ agentRun: null });
  },

  /** #63: a menu export's start is in flight (true) or answered (false): events meanwhile are
   *  its own, not another caller's (FR-EXP-34). */
  menuStarting(starting: boolean): void {
    menuStarting = Math.max(0, menuStarting + (starting ? 1 : -1));
  },

  /** FR-EXP-34: an agent's export of this project runs (Start reads busy). */
  agentBusy(): boolean {
    return !!state.agentRun && state.agentRun.outcome === null;
  },

  /** FR-EXP-34: the agent export line's ×. */
  dismissAgentRun(): void {
    if (state.agentRun?.outcome) set({ agentRun: null });
  },

  /** #63: asks for the decoded original now (the canvas menu opened, FR-EXP-30). */
  prefetchOriginal(): void {
    if (state.projectId) void prefetch(state.projectId);
  },

  /** "Cancel the export and close": cancels, then lets the held close go on (the core's
   *  close hook cancels too, so this never waits for `export:canceled`). */
  async confirmClose(): Promise<void> {
    const waiting = takeHeld();
    set({ closeAsk: false });
    await Promise.all([exportStore.cancel(), menuCancel?.()]);
    for (const w of waiting) w.proceed();
  },

  /** "Keep exporting": the close is dropped. */
  keepExporting(): void {
    const waiting = takeHeld();
    set({ closeAsk: false });
    for (const w of waiting) w.cancel();
  },
};

export function useExportState(): ExportState {
  return useSyncExternalStore(exportStore.subscribe, exportStore.get, exportStore.get);
}
