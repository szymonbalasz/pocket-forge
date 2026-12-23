// New image tab state and actions (new-asset-generation §6–7) for the open asset project. No
// domain logic: every change is a `gen_*` (or PRV/PRJ/REF) command and the store keeps the
// results. The job, once submitted, belongs to RGN's runner and tracker (FR-GEN-23/25).
import { useSyncExternalStore } from 'react';

import {
  api,
  ApiError,
  onEvent,
  type Capabilities,
  type Connectivity,
  type ControlState,
  type FolderFile,
  type GenDraft,
  type GenEstimate,
  type GenJobDraft,
  type GenSize,
  type GenSizeFit,
  type ModelSummary,
  type ProjectKind,
  type CandidateRecord,
  type ProjectSnapshot,
  type Preset,
  type PromptRetryBadges,
  type ProviderMode,
} from '../../api';
import {
  folderMoved,
  isFolderMovedError,
  projectStore,
  type CloseGuard,
  type Flush,
} from '../../store/project';
import { reportJobRequested } from '../../shared/jobsRequested';
import type { ConfirmPlan } from '../../shared/spend/confirm';
import { costSignature, sentValues, type Values } from '../../shared/spend/controls';
import {
  errorText,
  FOLDER_MOVED_BLOCKER,
  uiErrorFrom,
  type UiError,
} from '../../shared/spend/errors';
import {
  createSpendFlow,
  NO_ESTIMATE,
  type EstimateState,
  type SpendFlow,
  type SpendState,
} from '../../shared/spend/flow';
import { createLatest } from '../../shared/spend/latest';
import {
  createModelFlow,
  estimateBlocker,
  isOffline,
  missing,
  MODEL_GONE,
  remember,
  type ModelState,
} from '../../shared/spend/models';
import { onExportSettings } from '../export';
import type { PresetStart } from '../presets';
import { refreshProviderStatus } from '../provider';
import {
  referencesBlocker,
  referencesCostKey,
  referencesDraft,
  referencesForSend,
  refreshReferences,
  restoreReferences,
  settleReferences,
} from '../references';
import { refreshJobs } from '../region-edit';
import { createPresetFlow, NO_PRESET_STATE, type PresetState } from './presetFlow';
import { clampGrid, clampLongSide, longSideLimits, sizeFor, sizeKey, type GenResult } from './size';

export interface GenState extends SpendState, ModelState, PresetState {
  kind: ProjectKind;
  readOnly: string | null;
  /** The New image tab is shown (FR-GEN-36); estimates run only then. */
  visible: boolean;
  provider: { configured: boolean; connectivity: Connectivity; mode?: ProviderMode } | null;
  models: ModelSummary[];
  caps: Capabilities | null;
  evaluation: ControlState[] | null;
  /** PRM's helper ticks (`draft.generate.prompt_helpers`); null = the defaults (FR-PRM-05). */
  promptHelpers: string[] | null;
  /** FR-PRM-10 badges after a Retry (changed / missing helpers). */
  promptRetry: PromptRetryBadges | null;
  size: GenSize;
  fit: GenSizeFit | null;
  fitError: UiError | null;
  /** The chosen sketch in `structure/`, null = None (FR-GEN-14). */
  sketch: string | null;
  /** Retry's flag on the sketch (FR-GEN-32). */
  sketchFlag: { changed_since?: string | null; missing?: boolean } | null;
  /** `structure/` images, sorted by name; null until listed. */
  sketches: FolderFile[] | null;
  sketchError: UiError | null;
  estimate: EstimateState<GenEstimate>;
  /** One line under the tab's head (Retry filled it, a submit went through). */
  info: string | null;
  /** FR-GEN-09: the newest generate result on an aspect model (its ratio and real size). */
  lastResult: GenResult | null;
  /** §11: the project folder was moved or renamed (PRJ's signal): no estimates or Generate. */
  folderMoved: boolean;
}

/** FR-PRJ-19: the draft is saved ≥ 2 s after the last change. */
export const DRAFT_SAVE_MS = 2000;

const initial: GenState = {
  projectId: null,
  kind: 'map',
  readOnly: null,
  visible: false,
  provider: null,
  models: [],
  modelsStale: false,
  modelsLoading: false,
  modelsError: null,
  modelId: null,
  caps: null,
  capsLoading: false,
  capsError: null,
  values: {},
  touched: [],
  evaluation: null,
  notices: [],
  prompt: '',
  promptHelpers: null,
  promptRetry: null,
  seedMode: 'random',
  seed: null,
  size: sizeFor('map', null),
  fit: null,
  fitError: null,
  sketch: null,
  sketchFlag: null,
  sketches: null,
  sketchError: null,
  estimate: NO_ESTIMATE,
  spend: null,
  confirmOpen: false,
  confirmError: null,
  submitting: false,
  submitError: null,
  info: null,
  lastResult: null,
  folderMoved: false,
  ...NO_PRESET_STATE,
};

let state: GenState = initial;
const listeners = new Set<() => void>();

function set(patch: Partial<GenState> | ((s: GenState) => Partial<GenState>)): void {
  const p = typeof patch === 'function' ? patch(state) : patch;
  state = { ...state, ...p };
  // FR-UPD-09: Install & restart waits while a submit is under way.
  reportJobRequested('gen', state.submitting);
  for (const l of listeners) l();
}

const uiError = uiErrorFrom((e) => e instanceof ApiError);

/** The last value of each async load wins. */
const latest = createLatest();
const { next: nextToken, isCurrent } = latest;

const flow: SpendFlow = createSpendFlow<GenState, GenJobDraft>({
  get: () => state,
  set,
  latest,
  uiError,
  signature: () => signatureOf(state),
  draft: () => currentDraft(state),
  estimate: (draft) => api.gen.estimate(draft),
  noteFailure: noteFolderMoved,
  referenceUnavailable,
  getSpend: () => api.region.getSpend(),
  setSpend: (limits) => api.region.setSpend(limits),
  submit: (input) => api.gen.submit(input),
  submitted: () => ({
    sketchFlag: null,
    promptRetry: null, // FR-PRM-10: the badges were about the retried job
    // Walk-gen L4: earlier notices (Retry's, a dropped control's, a discard's) are done.
    info: null,
    notices: [],
  }),
  afterSubmit: () => {
    projectStore.setTrashNotice(null);
    settleReferences('gen');
    return Promise.all([refreshJobs(), loadSpend()]);
  },
  submitFailed: () => void refreshJobs(),
});
const { loadSpend } = flow;

/** After every change: a new cost signature estimates, a waiting preset goes ahead. */
function schedule(): void {
  flow.schedule();
  presetFlow.ready();
}

const models = createModelFlow<GenState>({
  get: () => state,
  set,
  latest,
  uiError,
  schedule,
  saveDraftSoon,
  providerStatus: async () => {
    const { configured, connectivity, mode } = await api.provider.status();
    return { configured, connectivity, mode };
  },
  recovered: () => void refreshProviderStatus(),
  listModels: () => api.provider.listModels('generate'),
  getCapabilities: (id) => api.provider.getCapabilities(id, 'generate'),
  evaluateControls: (id, values) => api.gen.evaluateControls(id, values),
  refit,
  cleared: { fit: null },
  // Notices add up here; `pickModel` clears them.
  modelGone: () => set({ notices: [...state.notices, MODEL_GONE] }),
  loaded: (caps, restored) => onModel(caps, state, presetFlow.withoutQuiet(caps, restored)),
});
const presetFlow = createPresetFlow({
  get: () => state,
  set,
  latest,
  uiError,
  onModel,
  schedule,
  saveDraftSoon,
});
const { loadModels, refreshProvider, selectModel } = models;
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let unsubscribe: (() => void) | null = null;

function noteFolderMoved(e: unknown): void {
  if (isFolderMovedError(e)) projectStore.noteFolderMoved();
}

/** A file to send is gone: a reference or the sketch. */
function referenceUnavailable(): void {
  refreshReferences('gen');
  void loadSketches();
}

// ── Derived ──────────────────────────────────────────────────────────────────────────────────

export { isOffline, missing };

/** FR-GEN-06: a model without `candidate_count` gives one result per job (R72). */
export const singleResult = (caps: Capabilities): boolean =>
  !caps.controls.some((c) => c.role === 'candidate_count');

/** The sketch is sent in a cost-affecting slot: its choice re-estimates (FR-GEN-20). */
function sketchCostly(s: GenState): boolean {
  const slot = s.caps?.structure?.slot;
  return !!slot && !!s.caps?.slots.find((x) => x.name === slot)?.cost_affecting;
}

/** The sketch block is shown (FR-GEN-14): the model takes one. */
export const takesSketch = (s: GenState): boolean => !!s.caps?.structure;

/** Why Generate is disabled (null = enabled). §7 states, FR-GEN-16/22/34. */
export function submitBlocker(s: GenState, activeJob: string | null): string | null {
  if (!s.projectId) return 'Open an asset project.';
  if (s.readOnly) return 'The project is read-only.';
  if (s.folderMoved) return FOLDER_MOVED_BLOCKER;
  if (s.provider && !s.provider.configured) return 'Set up the provider first.';
  if (isOffline(s)) return 'Offline: estimates and Generate need the provider.';
  if (activeJob) return 'A job is running.';
  if (!s.caps) return s.capsLoading || s.modelsLoading ? 'Loading the model…' : 'Pick a model.';
  if (s.presetPending) return 'Applying the preset…';
  if (!s.fit)
    return s.fitError ? errorText(s.fitError.code, s.fitError.message) : 'Fitting the size…';
  const refs = referencesBlocker('gen');
  if (refs) return refs;
  return estimateBlocker(s);
}

/** `draft.generate` as saved (FR-GEN-19): only the controls the DM set. */
function storedDraft(s: GenState): GenDraft {
  return {
    model_id: s.modelId,
    controls: Object.fromEntries(s.touched.map((n) => [n, s.values[n]])),
    seed: s.seedMode === 'pinned' ? s.seed : null,
    size: s.size,
    structure: s.sketch ? { file: s.sketch } : null,
    references: referencesDraft('gen').references ?? null,
    typed_prompt: s.prompt,
    ...(s.promptHelpers ? { prompt_helpers: s.promptHelpers } : {}),
    ...(s.preset ? { preset: s.preset } : {}),
  };
}

/** Walk-gen L3 (as RGN's walk D7): one unit for every amount in the tab: the estimate's, else
 *  the provider's (the fake reports "fake", Scenario "CU"), also with no estimate (read-only). */
export function costUnit(s: GenState): string {
  return s.estimate.result?.cost.unit ?? (s.provider?.mode === 'fake' ? 'fake' : 'CU');
}

/** The draft estimate and submit send (FR-GEN-22). The core composes the final prompt from the
 *  typed prompt and the ticks (FR-GEN-16, R80); `final_prompt` is informational. This is also
 *  what the tab publishes as its chat context input (FR-PRM-23). */
export function currentDraft(s: GenState): GenJobDraft | null {
  if (!s.caps || !s.modelId) return null;
  return {
    model_id: s.modelId,
    controls: sentValues(s.caps, s.evaluation, s.values, s.touched),
    seed: s.seedMode === 'pinned' ? s.seed : null,
    size: s.size,
    structure: s.sketch ? { file: s.sketch } : null,
    references: referencesForSend('gen'),
    typed_prompt: s.prompt,
    ...(s.promptHelpers ? { prompt_helpers: s.promptHelpers } : {}),
    final_prompt: s.prompt,
  };
}

/** FR-GEN-20: model, sent size or ratio, cost-affecting controls, cost-affecting slots (the
 *  sketch included). The prompt never re-estimates. */
function signatureOf(s: GenState): string | null {
  if (!s.projectId || !s.visible || s.readOnly || s.folderMoved || isOffline(s)) return null;
  if (!s.caps || !s.modelId) return null;
  const key = sizeKey(s.fit);
  if (!key) return null;
  if (missing(s).some((n) => n !== 'prompt')) return null;
  const controls = sentValues(s.caps, s.evaluation, s.values, s.touched);
  const cost = costSignature(s.modelId, key, s.caps, controls);
  const sketch = sketchCostly(s) ? (s.sketch ?? '') : '';
  return `${cost}|refs:${referencesCostKey('gen')}|sketch:${sketch}`;
}

function putDraft(): Promise<void> {
  const s = state;
  if (!s.projectId || s.readOnly) return Promise.resolve();
  const send = async () => {
    // It may have waited for an older write: not sent once the project is let go.
    if (state.projectId !== s.projectId || projectStore.get().project?.project_id !== s.projectId)
      return;
    await api.project.putDraft(s.projectId!, { generate: storedDraft(s) });
  };
  // The core runs commands side by side, so an older write lands first.
  const write = (draftWrite ? draftWrite.catch(() => undefined).then(send) : send())
    .catch((e) => {
      if (draftWrite === write && state.projectId === s.projectId) draftFailed = true;
      projectStore.draftSaveFailed(e, s.projectId!);
      throw e;
    })
    .finally(() => {
      if (draftWrite === write) draftWrite = null;
    });
  draftWrite = write;
  draftFailed = false;
  return write;
}
/** The newest draft write, until it lands. */
let draftWrite: Promise<void> | null = null;
/** It failed, and nothing was typed since: the next save writes the draft again. */
let draftFailed = false;

/** FR-PRJ-19: writes the draft now if an edit waits or its last write failed, else joins the
 *  write that runs; null if there is neither. */
const flushDraft: Flush = () => {
  if (!draftTimer && !draftFailed) return draftWrite;
  if (draftTimer) clearTimeout(draftTimer);
  draftTimer = null;
  return putDraft();
};

/** FR-PRJ-19 "…and on close" (R97): a save still waiting is written before the project closes
 *  or another one opens (PRJ's close guard); a failed write still lets it close. A second close
 *  while it runs (R109: ← Home after the window X) waits for it too. */
const flushOnClose: CloseGuard = (proceed) => {
  if (!draftTimer && !draftWrite) return true;
  void flushDraft()
    ?.catch(() => undefined)
    .then(proceed);
  return false;
};

function saveDraftSoon(): void {
  if (draftTimer) clearTimeout(draftTimer);
  draftTimer = setTimeout(() => {
    draftTimer = null;
    void putDraft().catch(() => undefined); // shown in the save segment
  }, DRAFT_SAVE_MS);
}

// ── Loads ────────────────────────────────────────────────────────────────────────────────────

/** FR-GEN-14: `structure/` images (FR-REF-01 rules), sorted by name. */
async function loadSketches(): Promise<void> {
  const pid = state.projectId;
  if (!pid) return;
  const t = nextToken('sketches');
  try {
    const files = await api.project.folderList('structure');
    if (!isCurrent('sketches', t) || state.projectId !== pid) return;
    const sketches = files.filter((f) => f.image).sort((a, b) => a.name.localeCompare(b.name));
    set({ sketches, sketchError: null });
  } catch (e) {
    if (!isCurrent('sketches', t)) return;
    set({ sketches: [], sketchError: uiError(e) });
  }
}

/** OQ-GEN-07 / OQ-GEN-11: Tokens default to a transparent background where the model allows
 *  it, unless the DM chose a background. */
function withKindDefaults(
  caps: Capabilities,
  kind: ProjectKind,
  r: { values: Values; touched: string[] },
): { values: Values; touched: string[] } {
  const bg = caps.controls.find((c) => c.role === 'background');
  if (kind !== 'token' || !bg || r.touched.includes(bg.name)) return r;
  if (!bg.allowed.includes('transparent')) return r;
  return { values: { ...r.values, [bg.name]: 'transparent' }, touched: [...r.touched, bg.name] };
}

/** What else changes as a model's controls arrive. */
function onModel(
  caps: Capabilities,
  { kind, size }: Pick<GenState, 'kind' | 'size'>,
  restored: { values: Values; touched: string[] },
): Pick<GenState, 'values' | 'touched' | 'size'> {
  // A wh model keeps the long side within its limits (FR-GEN-10).
  const lim = longSideLimits(caps);
  return {
    ...withKindDefaults(caps, kind, restored),
    size:
      size.mode === 'ratio' && lim
        ? { ...size, long_side: clampLongSide(size.long_side, lim) }
        : size,
  };
}

/** FR-GEN-08/09: the core fits the asked size to the model. */
async function refit(): Promise<void> {
  const s = state;
  if (!s.modelId || !s.caps) {
    set({ fit: null, fitError: null });
    schedule();
    return;
  }
  const t = nextToken('fit');
  try {
    const fit = await api.gen.sizeFit(s.modelId, s.kind, s.size);
    if (!isCurrent('fit', t)) return;
    set({ fit, fitError: null });
  } catch (e) {
    if (!isCurrent('fit', t)) return;
    set({ fit: null, fitError: uiError(e) });
  }
  schedule();
}

async function onEventSafe<E extends Parameters<typeof onEvent>[0]>(
  name: E,
  handler: Parameters<typeof onEvent<E>>[1],
): Promise<() => void> {
  try {
    return await onEvent(name, handler);
  } catch {
    return () => undefined;
  }
}

/** FR-GEN-09: the newest aspect-model generate iteration and its first valid candidate's size. */
async function loadLastResult(): Promise<void> {
  const pid = state.projectId;
  if (!pid) return;
  try {
    const rows = await api.region.iterations();
    const row = rows
      .filter((r) => r.operation === 'generate' && r.n !== null && r.output?.mode === 'aspect')
      .sort((a, b) => (b.n ?? 0) - (a.n ?? 0))[0];
    let result: GenResult | null = null;
    if (row?.output?.aspect) {
      const p = (await api.project.get()) as
        (ProjectSnapshot & { candidates?: CandidateRecord[] }) | null;
      const c = p?.candidates?.find(
        (x) => x.job_id === row.job_id && x.status !== 'invalid' && (x.width ?? 0) > 0,
      );
      if (c?.width && c.height) result = { aspect: row.output.aspect, w: c.width, h: c.height };
    }
    if (state.projectId === pid) set({ lastResult: result });
  } catch {
    // Keep the last one; the next commit retries.
  }
}

function subscribe(): void {
  if (unsubscribe) return;
  const subs = [
    // Candidates are stored by a commit (FR-RGN-24): the result size may be in.
    onEventSafe('project:committed', () => void loadLastResult()),
    onEventSafe('provider:status-changed', () => void models.providerChanged()),
    onEventSafe('rgn:spend', (p) =>
      set((cur) => ({
        spend: { spend: p.spend, cap: p.cap, threshold: cur.spend?.threshold ?? null },
      })),
    ),
  ];
  // As RGN: PRJ's folder-moved signal blocks estimates and Generate.
  const syncMoved = () => {
    const moved = folderMoved(projectStore.get());
    if (moved === state.folderMoved) return;
    set({ folderMoved: moved });
    schedule();
  };
  syncMoved();
  // The project closed or another one opened, maybe while this tab was hidden: let it go.
  // `structure/` changed (⟳, focus, an Add in the project panel): the sketch list follows.
  // A new head (a pick, an accept, an undo): Retry's "filled from the job" note is done
  // (walk-p4r L6).
  let structureSeq = projectStore.get().folders.structure ?? 0;
  let head = projectStore.get().project?.head_revision ?? null;
  const offExport = onExportSettings((pid, settings, by) =>
    presetFlow.exportChanged(pid, settings, by),
  );
  const offGuard = projectStore.addCloseGuard(flushOnClose);
  const offFlush = projectStore.addFlush(flushDraft);
  const offProject = projectStore.subscribe(() => {
    const ps = projectStore.get();
    if (state.projectId && ps.project?.project_id !== state.projectId) return gen.detach();
    syncMoved();
    const seq = ps.folders.structure ?? 0;
    if (seq !== structureSeq) {
      structureSeq = seq;
      void loadSketches();
    }
    const nextHead = ps.project?.head_revision ?? null;
    if (nextHead !== head) {
      head = nextHead;
      if (state.info) set({ info: null });
    }
  });
  unsubscribe = () => {
    offGuard();
    offFlush();
    offProject();
    offExport();
    subs.forEach((p) => void p.then((u) => u()).catch(() => undefined));
  };
}

// ── Actions ──────────────────────────────────────────────────────────────────────────────────

/** BL-40: the project just made by Generate new… opens with the focus on the next step. */
let focusOnOpen = false;

export const gen = {
  get: (): GenState => state,

  /** BL-40 (GEN §12 click budget): the next attach puts the focus where the DM acts next. */
  focusOnOpen(): void {
    focusOnOpen = true;
  },

  /** True once per request (the tab takes it when it can place the focus). */
  takeFocusRequest(): boolean {
    const want = focusOnOpen;
    focusOnOpen = false;
    return want;
  },

  /** Whether a focus request is waiting (read without taking it). */
  focusRequested: (): boolean => focusOnOpen,
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => listeners.delete(l);
  },

  /** Binds to the open project (idempotent per project id). */
  async attach(project: ProjectSnapshot): Promise<void> {
    if (state.projectId === project.project_id) {
      if (state.readOnly !== project.read_only) {
        set({ readOnly: project.read_only });
        schedule();
      }
      return;
    }
    gen.detach();
    const d = project.draft?.generate ?? null;
    const preset = d?.preset ?? null;
    const pending = presetFlow.opened(project.project_id, preset, d?.references?.packs ?? []);
    set({
      projectId: project.project_id,
      kind: project.kind,
      readOnly: project.read_only,
      modelId: d?.model_id ?? null,
      ...remember(d?.controls),
      prompt: d?.typed_prompt ?? '',
      promptHelpers: d?.prompt_helpers ?? null,
      promptRetry: null,
      seedMode: d?.seed !== null && d?.seed !== undefined ? 'pinned' : 'random',
      seed: d?.seed ?? null,
      size: sizeFor(project.kind, d?.size),
      sketch: d?.structure?.file ?? null,
      preset,
      presetPending: pending,
    });
    subscribe();
    await Promise.all([
      refreshProvider(),
      loadSpend(),
      loadSketches(),
      loadModels(),
      loadLastResult(),
    ]);
  },

  detach(): void {
    unsubscribe?.();
    unsubscribe = null;
    flow.resetEstimate();
    // As RGN: an edit still waiting for its save goes with the project (never into another).
    if (draftTimer) clearTimeout(draftTimer);
    draftTimer = null;
    draftFailed = false;
    models.stopProbe();
    presetFlow.closed();
    latest.dropAll();
    state = initial;
    reportJobRequested('gen', false);
    for (const l of listeners) l();
  },

  /** The tab was shown or hidden (FR-GEN-36). */
  setVisible(visible: boolean): void {
    if (visible === state.visible) return;
    set({ visible });
    if (!visible) flow.resetEstimate();
    schedule();
  },

  /** The References block changed (FR-GEN-13): re-render submit; save a user edit. */
  referencesChanged(save: boolean): void {
    presetFlow.referencesChanged(save);
    set({});
    schedule();
    if (save) saveDraftSoon();
  },

  pickModel(id: string): Promise<void> {
    presetFlow.modelPicked();
    // Walk-gen L4: notices were about the previous model; this one's come with its evaluation.
    set({ notices: [] });
    saveDraftSoon();
    return selectModel(id);
  },

  setValue(name: string, value: unknown): void {
    if (state.caps?.controls.find((c) => c.name === name)?.role === 'background')
      presetFlow.edited('background');
    models.setValue(name, value);
  },

  /** FR-PRE-05: applies a preset; null = No preset (FR-PRE-16). */
  pickPreset(preset: { id: string; name: string } | null): Promise<void> {
    if (preset) return presetFlow.apply(preset);
    presetFlow.clear();
    return Promise.resolve();
  },

  /** FR-PRE-15: what the project just made by Generate new… starts with. */
  startWith: (projectId: string, start: PresetStart): void =>
    presetFlow.startWith(projectId, start),

  /** FR-PRE-18: the labelled preset was updated or renamed. */
  presetSaved: (preset: Preset, how: 'update' | 'rename'): void => presetFlow.saved(preset, how),

  /** FR-PRM-05: a helper tick change (the explicit list): saved with the draft, never
   *  re-estimates (FR-PRM-08). */
  setPromptHelpers(ids: string[]): void {
    presetFlow.edited('helpers');
    set({ promptHelpers: ids });
    saveDraftSoon();
  },

  setPrompt(prompt: string): void {
    set({ prompt });
    saveDraftSoon();
    schedule();
  },

  setSeedMode: models.setSeedMode,
  setSeed: models.setSeed,

  /** FR-GEN-07: cols, rows, px per square (Maps). */
  setGrid(patch: Partial<{ cols: number; rows: number; pps: number }>): void {
    const s = state.size;
    if (s.mode !== 'grid') return;
    set({ size: { mode: 'grid', ...clampGrid({ ...s, ...patch }) } });
    saveDraftSoon();
    void refit();
  },

  /** FR-GEN-10: ratio and long side (Tokens, Items). */
  setRatio(patch: Partial<{ aspect: string; long_side: number }>): void {
    const s = state.size;
    if (s.mode !== 'ratio') return;
    const lim = longSideLimits(state.caps);
    const next = { ...s, ...patch };
    if (lim) next.long_side = clampLongSide(next.long_side, lim);
    presetFlow.edited('shape');
    set({ size: next });
    saveDraftSoon();
    void refit();
  },

  /** FR-GEN-14: one sketch or None. Changing it clears a Retry flag. */
  setSketch(file: string | null): void {
    set({ sketch: file, sketchFlag: null });
    saveDraftSoon();
    schedule();
  },

  /** FR-GEN-14 Add…: copies files into `structure/` (`project_folder_add`, #53). */
  async addSketches(paths: string[]): Promise<void> {
    if (!paths.length) return;
    try {
      await api.project.folderAdd('structure', paths);
      set({ sketchError: null });
      projectStore.folderChanged('structure'); // the project panel's list too (walk-gen L2)
    } catch (e) {
      set({ sketchError: uiError(e) });
    }
    await loadSketches();
  },

  dismissNotices(): void {
    set({ notices: [], info: null });
  },

  retryEstimate: (): void => flow.retryEstimate(),

  openConfirm: (activeJob: string | null): Promise<void> =>
    flow.openConfirm(submitBlocker(state, activeJob)),
  closeConfirm: (): void => flow.closeConfirm(),
  /** Confirm OK (FR-GEN-21/22). */
  confirm: (plan: ConfirmPlan): Promise<void> => flow.confirm(plan),

  /** FR-GEN-32: pre-fill the tab from a generate job, then estimate → confirm again. */
  async retry(jobId: string): Promise<void> {
    const project = projectStore.get().project;
    if (project) await gen.attach(project);
    const pid = state.projectId;
    try {
      const d = await api.gen.retryDraft(jobId);
      if (state.projectId !== pid) return; // another project opened meanwhile (FR-GEN-19)
      const flag = d.structure?.changed_since || d.structure?.missing ? d.structure : null;
      set({
        ...presetFlow.retried(),
        notices: [],
        prompt: d.typed_prompt,
        promptHelpers: d.prompt_helpers ?? [],
        promptRetry: d.prompt_retry ?? null,
        seedMode: d.seed === null ? 'random' : 'pinned',
        seed: d.seed,
        size: d.size ? sizeFor(state.kind, d.size) : state.size,
        sketch: d.structure?.file ?? null,
        sketchFlag: flag ? { changed_since: flag.changed_since, missing: flag.missing } : null,
        ...(d.model_id ? remember(d.controls, state.values) : {}),
        submitError: null,
        info: 'The tab is filled from the job. Check it, then generate.',
      });
      flow.resetEstimate();
      restoreReferences(d.references, 'gen'); // FR-REF-26 flags (REF resolves them)
      if (d.model_id) await selectModel(d.model_id);
      if (state.projectId === pid) saveDraftSoon();
    } catch (e) {
      if (state.projectId !== pid) return;
      const err = uiError(e);
      set({ info: null, submitError: err });
    }
  },
};

export function useGen<T>(select: (s: GenState) => T): T {
  return useSyncExternalStore(
    gen.subscribe,
    () => select(state),
    () => select(state),
  );
}
