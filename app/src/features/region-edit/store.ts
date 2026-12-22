// Region-edit UI state and actions for the open asset project. No domain logic: every change is
// an `rgn_*` (or PRV/PRJ) command and the store keeps the results. Shared by the Generate panel,
// the iteration tracker and the status-bar segment. Drives EDT's picker and compare through the
// editor bridge (R16, R19) and pushes accept / re-tune onto EDT's undo stack (FR-RGN-30).
import { useSyncExternalStore } from 'react';

import {
  api,
  ApiError,
  onEvent,
  type Capabilities,
  type CandidateRecord,
  type Connectivity,
  type CostValue,
  type JobState,
  type Layer,
  type ModelSummary,
  type ProviderMode,
  type ProjectSnapshot,
  type RectPx,
  type RegionFit,
  type RgnBlend,
  type ControlState,
  type JobDraft,
  type JobEstimate,
  type PromptRetryBadges,
  type RgnIteration,
  type RgnPreview,
  type Spend,
} from '../../api';
import { generateTab, NEW_IMAGE_TAB, REGION_TAB } from '../../shared/generateTabs';
import { reportJobRequested } from '../../shared/jobsRequested';
import {
  folderMoved,
  isFolderMovedError,
  projectStore,
  type CloseGuard,
  type Flush,
} from '../../store/project';
import { refreshProviderStatus } from '../provider';
import {
  editorBridge,
  flushMask,
  pushUndo,
  revisionUndoEntry,
  thumbnailUrl,
  type PickerCandidate,
  type UndoEntry,
} from '../editor';
import {
  referencesBlocker,
  referencesCostKey,
  referencesDraft,
  referencesForSend,
  refreshReferences,
  reloadReferences,
  restoreReferences,
  settleReferences,
} from '../references';
import { withinConfirmed, type ConfirmPlan } from './confirm';
import {
  costSignature,
  evaluateInput,
  missingRequired,
  fromEvaluation,
  withRemembered,
  sentValues,
  type Values,
} from './controls';
import { EstimateDebouncer } from './estimate';
import { errorText } from './format';
import { defaultSelection, isActive, iterationCandidates, orderRows } from './tracker';

export interface UiError {
  code: string;
  message: string;
  field?: string;
}

export interface LiveJob {
  state: JobState;
  progress: number | null;
  cost: CostValue | null;
  error: { code: string; hint?: string; message?: string } | null;
  longRunning: boolean;
  /** When this session first saw the job running (for the elapsed time). */
  startedAt: number;
}

export type EstimateStatus = 'idle' | 'waiting' | 'loading' | 'ready' | 'error';

export interface RgnState {
  projectId: string | null;
  readOnly: string | null;
  provider: { configured: boolean; connectivity: Connectivity; mode?: ProviderMode } | null;
  models: ModelSummary[];
  modelsStale: boolean;
  modelsLoading: boolean;
  modelsError: UiError | null;
  modelId: string | null;
  caps: Capabilities | null;
  capsLoading: boolean;
  capsError: UiError | null;
  values: Values;
  touched: string[];
  evaluation: ControlState[] | null;
  notices: string[];
  prompt: string;
  seedMode: 'random' | 'pinned';
  seed: number | null;
  margin: number;
  /** The region's inner rect: EDT's (R18), or a retried job's until the region changes. */
  inner: RectPx | null;
  maskId: string | null;
  /** EDT's live mask has a painted pixel (null = EDT has no live mask to ask). */
  maskPainted: boolean | null;
  /** #55: append the blend instruction at submit (per project, in the draft; on by default). */
  blendInstruction: boolean;
  /** #55: what this project appends (the Settings text + kind sentence); null until loaded. */
  blendText: string | null;
  /** PRM's helper ticks (FR-PRM-05, in the draft); null = the defaults. */
  promptHelpers: string[] | null;
  /** FR-PRM-10: the prompt block's badges after a Retry; null = none. */
  promptRetry: PromptRetryBadges | null;
  fit: RegionFit | null;
  fitError: UiError | null;
  estimate: {
    status: EstimateStatus;
    result: JobEstimate | null;
    error: UiError | null;
    signature: string | null;
  };
  spend: Spend | null;
  confirmOpen: boolean;
  confirmError: UiError | null;
  submitting: boolean;
  submitError: UiError | null;
  iterations: RgnIteration[];
  selectedJobId: string | null;
  live: Record<string, LiveJob>;
  candidates: CandidateRecord[];
  layers: Layer[];
  headRevision: string | null;
  selectedCandidateId: string | null;
  /** The selected candidate's preview; `alone` = a generate candidate of another size (or no
   *  working image), shown alone, fit to view (FR-GEN-26). */
  preview: (RgnPreview & { alone?: boolean }) | null;
  blend: RgnBlend;
  /** `undo`: FR-GEN-38's Undo after an agent's pick over patch layers (`gen-pick-undo`). */
  trackerNotice: { kind: 'info' | 'error'; text: string; undo?: () => void } | null;
  thumbs: Record<string, string>;
  /** §11: the project folder was moved or renamed (PRJ's signal): no estimates or submit. */
  folderMoved: boolean;
}

export const DEFAULT_MARGIN = 128;
export const DEFAULT_BLEND: RgnBlend = { feather_px: 48, colour_match: true };
/** Walk D5: while the provider is offline, or the model list or capabilities failed, the panel
 *  asks again this often (PRV's offline poll delay, FR-PRV-19), so it recovers on reconnect. */
export const PROVIDER_PROBE_MS = 10_000;
/** FR-PRJ-19: the draft is saved ≥ 2 s after the last change. */
export const DRAFT_SAVE_MS = 2000;
const PREVIEW_DEBOUNCE_MS = 150;
/** FR-RGN-24: the picker badge's text. */
export const ASPECT_WARNING =
  'Aspect differs from the sent region by more than 1 %; resized to fit the outer rect.';

const initial: RgnState = {
  projectId: null,
  readOnly: null,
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
  seedMode: 'random',
  seed: null,
  margin: DEFAULT_MARGIN,
  inner: null,
  maskId: null,
  maskPainted: null,
  blendInstruction: true,
  blendText: null,
  promptHelpers: null,
  promptRetry: null,
  fit: null,
  fitError: null,
  estimate: { status: 'idle', result: null, error: null, signature: null },
  spend: null,
  confirmOpen: false,
  confirmError: null,
  submitting: false,
  submitError: null,
  iterations: [],
  selectedJobId: null,
  live: {},
  candidates: [],
  layers: [],
  headRevision: null,
  selectedCandidateId: null,
  preview: null,
  blend: DEFAULT_BLEND,
  trackerNotice: null,
  thumbs: {},
  folderMoved: false,
};

let state: RgnState = initial;
const listeners = new Set<() => void>();

function set(patch: Partial<RgnState> | ((s: RgnState) => Partial<RgnState>)): void {
  const p = typeof patch === 'function' ? patch(state) : patch;
  state = { ...state, ...p };
  // FR-UPD-09: Install & restart waits while a job is mid-submit.
  reportJobRequested(
    'rgn',
    state.submitting || Object.values(state.live).some((j) => j.state === 'requested'),
  );
  for (const l of listeners) l();
}

const uiError = (e: unknown): UiError =>
  e instanceof ApiError
    ? {
        code: (e.detail as { provider?: { code?: string } } | undefined)?.provider?.code ?? e.code,
        message: e.message,
        ...(e.field ? { field: e.field } : {}),
      }
    : { code: 'ui', message: String(e) };

/** The last value of each async load wins: a token per kind drops stale answers. */
const tokens: Record<string, number> = {};
const nextToken = (k: string) => (tokens[k] = (tokens[k] ?? 0) + 1);
const isCurrent = (k: string, t: number) => tokens[k] === t;

const debouncer = new EstimateDebouncer((sig) => void runEstimate(sig));
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let previewTimer: ReturnType<typeof setTimeout> | null = null;
let probeTimer: ReturnType<typeof setTimeout> | null = null;
let unsubscribe: (() => void) | null = null;
/** Candidate ids whose thumbnail (FR-EDT-32) is being fetched. */
const thumbsInFlight = new Set<string>();
/** EDT's region inner as last seen, so a retried region is kept until EDT's changes. */
let editorInner: RectPx | null = null;
/** EDT's restored region was taken for this attach (`editorRegion`); later changes are edits. */
let regionTaken = false;

const sameRect = (a: RectPx | null, b: RectPx | null) =>
  a === b || (!!a && !!b && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h);

// ── Derived ──────────────────────────────────────────────────────────────────────────────────

/** Offline: PRV returned cached models (§7 *offline*), or the provider says so. */
export const isOffline = (s: RgnState): boolean =>
  s.modelsStale || s.provider?.connectivity === 'offline';

/** Walk D7: one unit label for every amount in the panel: the estimate's, else the newest job's,
 *  else the provider's (the fake reports "fake", Scenario "CU"). */
export function costUnit(s: RgnState): string {
  return (
    s.estimate.result?.cost.unit ??
    orderRows(s.iterations).find((r) => r.cost)?.cost?.unit ??
    (s.provider?.mode === 'fake' ? 'fake' : 'CU')
  );
}

export const activeJobId = (s: RgnState): string | null =>
  orderRows(s.iterations).find((r) => isActive(r.state))?.job_id ?? null;

export const missing = (s: RgnState): string[] =>
  s.caps ? missingRequired(s.caps, s.evaluation, s.values, s.prompt) : [];

/** Owner 2026-11-08: the hint while the region has no painted mask (`rgn-panel-mask-hint`). */
export const MASK_HINT = 'Paint a mask inside the region to choose what changes.';

/** No painted mask in the region: EDT says so, or no mask was handed off and EDT hasn't said it
 *  has paint. */
export const maskUnpainted = (s: RgnState): boolean =>
  s.maskPainted === false || (!s.maskId && s.maskPainted !== true);

/** #55 / FR-PRM-06: the blend instruction as the core appends it (the prompt block's preview
 *  input); null while the toggle is off or the text is blank or not loaded. */
export function blendForPreview(s: RgnState): string | null {
  const text = s.blendText?.trim() ?? '';
  return s.blendInstruction && text ? text : null;
}

/** Walk owner-UX L2: why Generate is disabled while the project folder is moved (§11). */
export const FOLDER_MOVED_BLOCKER =
  'The project folder was moved or renamed. Reopen it from home to generate.';

/** Why submit is disabled (null = enabled). FR-RGN-09/17/33/38, §7 states. */
export function submitBlocker(s: RgnState): string | null {
  if (!s.projectId) return 'Open an asset project.';
  if (s.readOnly) return 'The project is read-only.';
  if (s.folderMoved) return FOLDER_MOVED_BLOCKER;
  if (s.provider && !s.provider.configured) return 'Set up the provider first.';
  if (isOffline(s)) return 'Offline: estimates and submit need the provider.';
  if (activeJobId(s)) return 'A job is running.';
  if (!s.inner) return 'Drag a box to start a region edit.';
  if (!s.fit)
    return s.fitError ? errorText(s.fitError.code, s.fitError.message) : 'Fitting the region…';
  if (!s.caps) return 'Pick a model.';
  if (maskUnpainted(s)) return MASK_HINT;
  if (!s.maskId) return 'Saving the mask…';
  const refs = referencesBlocker(); // FR-REF-18: a slot under its min
  if (refs) return refs;
  const m = missing(s);
  if (m.length) return `Required: ${m.join(', ')}.`;
  if (s.estimate.status === 'error' && s.estimate.error)
    return errorText(s.estimate.error.code, s.estimate.error.message);
  if (s.estimate.status !== 'ready' || !s.estimate.result) return 'Waiting for the estimate…';
  if (s.submitting) return 'Submitting…';
  return null;
}

/** FR-PRM-23/24: what the Region edit tab publishes for the prompt chat: the estimate's draft,
 *  with the region, mask and model `null` until they are chosen (the turn then says "no region
 *  yet"). */
export function chatInput(s: RgnState): Record<string, unknown> | null {
  if (!s.projectId) return null;
  return {
    region: s.fit ? { inner: s.fit.inner, margin: s.margin } : null,
    mask_id: s.maskId,
    model_id: s.modelId,
    final_prompt: s.prompt,
    controls: s.caps ? sentValues(s.caps, s.evaluation, s.values, s.touched) : {},
    blend_instruction: s.blendInstruction,
    prompt_helpers: s.promptHelpers,
  };
}

export function currentDraft(s: RgnState): JobDraft | null {
  if (!s.fit || !s.caps || !s.modelId || !s.maskId) return null;
  return {
    region: { inner: s.fit.inner, margin: s.margin },
    mask_id: s.maskId,
    model_id: s.modelId,
    final_prompt: s.prompt,
    controls: sentValues(s.caps, s.evaluation, s.values, s.touched),
    seed: s.seedMode === 'pinned' ? s.seed : null,
    references: referencesForSend(), // REF's selection (FR-RGN-41)
    blend_instruction: s.blendInstruction, // #55
    prompt_helpers: s.promptHelpers, // FR-PRM-05
  };
}

function signatureOf(s: RgnState): string | null {
  if (!s.projectId || s.readOnly || s.folderMoved || isOffline(s)) return null;
  if (!s.fit || !s.caps || !s.modelId || !s.maskId) return null;
  // An empty mask can't be estimated (`mask_invalid`); the hint says what to do.
  if (s.maskPainted === false) return null;
  // Required controls (not the prompt) must be filled before an estimate makes sense.
  if (missing(s).some((n) => n !== 'prompt')) return null;
  const controls = sentValues(s.caps, s.evaluation, s.values, s.touched);
  const sig = costSignature(s.modelId, { w: s.fit.sent_w, h: s.fit.sent_h }, s.caps, controls);
  // FR-RGN-42: ticks in cost-affecting reference slots re-estimate too.
  return `${sig}|refs:${referencesCostKey()}`;
}

/** FR-RGN-12: re-checks the cost signature; a change re-estimates after 500 ms. */
function schedule(): void {
  const sig = signatureOf(state);
  if (sig === debouncer.signature && sig !== null) return;
  debouncer.update(sig);
  set((s) => ({
    estimate:
      sig === null
        ? { status: 'idle', result: null, error: null, signature: null }
        : { status: 'waiting', result: null, error: null, signature: sig },
    // FR-RGN-14: the confirm showed the estimate that is gone now (offline, a reference
    // changed…); it closes rather than coming back by itself with another cost.
    ...(s.confirmOpen && !s.submitting ? { confirmOpen: false, confirmError: null } : {}),
  }));
}

async function runEstimate(sig: string): Promise<void> {
  const draft = currentDraft(state);
  if (!draft) return;
  const t = nextToken('estimate');
  set({ estimate: { status: 'loading', result: null, error: null, signature: sig } });
  try {
    const result = await api.region.estimate(state.projectId!, draft);
    if (!isCurrent('estimate', t) || debouncer.signature !== sig) return;
    set({
      estimate: { status: 'ready', result, error: null, signature: sig },
      spend: { spend: result.spend, cap: result.cap, threshold: result.threshold },
    });
  } catch (e) {
    if (!isCurrent('estimate', t)) return;
    if (isFolderMovedError(e)) projectStore.noteFolderMoved(); // blocks Generate (L2)
    const error = uiError(e);
    set({ estimate: { status: 'error', result: null, error, signature: sig } });
    if (error.code === 'reference_unavailable') refreshReferences(); // FR-REF-21
  }
}

/** Writes the panel's draft now. `mask_id` absent keeps the draft's mask (EDT owns it, R55);
 *  without a region it is cleared. */
function putDraft(mask?: { mask_id: string | null }): Promise<void> {
  const s = state;
  if (!s.projectId || s.readOnly) return Promise.resolve();
  // A failed write shows in the save segment (walk D3); the next change or save writes again.
  const since = draftReplaced;
  const send = async () => {
    if (draftReplaced !== since) return; // a restore replaced this draft while it waited
    // It may have waited for an older write, and the command names no project: never into another.
    if (state.projectId !== s.projectId || projectStore.get().project?.project_id !== s.projectId)
      return;
    await api.project.putDraft({
      final_prompt: s.prompt,
      model_id: s.modelId,
      controls: Object.fromEntries(s.touched.map((n) => [n, s.values[n]])),
      seed: s.seedMode === 'pinned' ? s.seed : null,
      region: s.inner ? { inner: s.inner, margin: s.margin } : null,
      ...referencesDraft(), // REF's selection (FR-REF-20)
      blend_instruction: s.blendInstruction, // #55
      prompt_helpers: s.promptHelpers, // FR-PRM-05
      // No region, no mask (FR-EDT-20): the draft must not keep the removed region's mask.
      ...(mask ?? (s.inner ? {} : { mask_id: null })),
    });
  };
  // The core runs commands side by side, so an older write lands first.
  const write = (draftWrite ? draftWrite.catch(() => undefined).then(send) : send())
    .catch((e) => {
      if (draftWrite === write && state.projectId === s.projectId) draftFailed = true;
      projectStore.draftSaveFailed(e);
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
/** Bumped when a restore or Keep other replaces the draft: a write still queued is dropped. */
let draftReplaced = 0;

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

async function refreshProvider(): Promise<void> {
  try {
    const st = await api.provider.status();
    set({ provider: { configured: st.configured, connectivity: st.connectivity, mode: st.mode } });
  } catch {
    // Unknown provider status: leave submit to the estimate's errors.
  }
  schedule();
  probeSoon();
}

/** The panel can't work with the provider's current answers (walk D5). */
const needsProbe = (s: RgnState): boolean =>
  !!s.projectId &&
  s.provider?.configured !== false &&
  (isOffline(s) || !!s.modelsError || !!s.capsError || (!s.modelsLoading && !s.models.length));

function probeSoon(): void {
  if (probeTimer || !needsProbe(state)) return;
  probeTimer = setTimeout(() => {
    probeTimer = null;
    void probe();
  }, PROVIDER_PROBE_MS);
}

/** Asks the provider again: models (then capabilities), and the status. A call that succeeds
 *  after offline makes the core emit `provider:status-changed`; the chip's balance is refreshed
 *  as well, since a cleared balance error changes no connectivity. */
async function probe(): Promise<void> {
  if (!needsProbe(state)) return;
  const pid = state.projectId;
  await reloadModels();
  if (state.projectId !== pid) return;
  await refreshProvider();
  if (!needsProbe(state)) void refreshProviderStatus();
}

const reloadModels = () =>
  loadModels(Object.fromEntries(state.touched.map((n) => [n, state.values[n]])));

/** #55: the instruction this project appends (shown in the final-prompt preview). */
async function loadBlendText(): Promise<void> {
  const pid = state.projectId;
  try {
    const b = await api.region.getBlendInstruction();
    if (state.projectId === pid) set({ blendText: b.for_project });
  } catch {
    // The preview shows the typed prompt only; the core still appends at submit.
  }
}

async function loadSpend(): Promise<void> {
  try {
    set({ spend: await api.region.getSpend() });
  } catch {
    // The confirm dialog asks again (FR-RGN-16).
  }
}

/** The window's own base-image writes (a pick, a drop on Working): running, and the revisions
 *  they made. Any other new base image is another caller's (FR-GEN-38). */
let baseWriting = 0;
const ownBaseRevisions = new Set<string>();

async function ownBaseWrite<T extends { revision_id: string }>(run: () => Promise<T>): Promise<T> {
  baseWriting++;
  try {
    const r = await run();
    ownBaseRevisions.add(r.revision_id);
    return r;
  } finally {
    baseWriting--;
  }
}

/** FR-GEN-38: an agent's pick, read on a foreign head (FR-PRJ-60), replaced a stack that had
 *  patch layers: FR-GEN-28's notice, with Undo restoring the revision held before (its parent).
 *  Agent picks aren't on the window's undo stack (FR-MCP-26). */
function agentPickNotice(prevHead: string | null, prevLayers: Layer[], p: ProjectSnapshot): void {
  if (!prevHead || p.head_revision === prevHead || !p.head_revision) return;
  if (baseWriting > 0 || ownBaseRevisions.has(p.head_revision)) return;
  if (p.revisions.find((r) => r.id === p.head_revision)?.reason !== 'accept') return;
  const base = (ls: Layer[]) => (ls[0] && ls[0].kind !== 'patch' ? ls[0].id : null);
  if (!base(p.layers) || base(p.layers) === base(prevLayers)) return;
  const kept = prevLayers.filter((l) => l.kind === 'patch').length;
  if (kept === 0) return;
  const pid = state.projectId;
  set({
    trackerNotice: {
      kind: 'info',
      text: `An agent picked a new image. ${kept === 1 ? '1 patch layer' : `${kept} patch layers`} kept in history.`,
      undo: () => {
        set({ trackerNotice: null });
        void projectStore.restore(prevHead).then(() => {
          if (state.projectId === pid) return Promise.all([refreshProject(), refreshIterations()]);
        });
      },
    },
  });
}

async function refreshProject(): Promise<void> {
  const pid = state.projectId;
  if (!pid) return;
  try {
    const p = await api.project.get();
    if (!p || p.project_id !== state.projectId) return;
    agentPickNotice(state.headRevision, state.layers, p);
    const extra = p as ProjectSnapshot & { candidates?: CandidateRecord[] };
    // The window's own restore (History, or undo of an accept) brings back that revision's
    // draft (FR-PRJ-23). Another caller's new head never does, whatever its reason (FR-PRJ-60).
    const restored =
      p.head_revision !== state.headRevision &&
      p.revisions.find((r) => r.id === p.head_revision)?.reason === 'restore' &&
      projectStore.isOwnRestore(p.head_revision);
    set({
      candidates: extra.candidates ?? [],
      layers: p.layers,
      headRevision: p.head_revision,
      readOnly: p.read_only,
    });
    // A restore keeps EDT's live mask (OQ-EDT-14 A), not the restored draft's.
    if (!restored && !(state.inner && !sameRect(state.inner, editorInner)))
      takeMask(p.draft?.mask_id ?? state.maskId);
    if (restored) applyRestoredDraft(p.draft, 'restore');
    syncPicker();
  } catch {
    // Keep the last snapshot; the next commit event retries.
  }
}

type DraftRegion = { inner?: RectPx; margin?: number } | null | undefined;

/** Shows a restored revision's draft (walk D4), or the kept version's after a conflict is
 *  resolved (walk 2 N1). A save still waiting would write the replaced draft back, so it is
 *  dropped.
 *  - `restore` (History, undo/redo of an accept or re-tune): EDT's live region and mask stay
 *    (OQ-EDT-14 A) and nothing goes onto EDT's undo stack, so Redo stays available (FR-RGN-30,
 *    walk D1). The draft is pointed back at them when the restored one differs.
 *  - `kept` (Keep other, R60): the kept region goes back to EDT, validated (`refit` →
 *    `editorBridge.setRegion`, BL-26); EDT keeps the overlapping mask and hands it off again. */
function applyRestoredDraft(d: ProjectSnapshot['draft'], why: 'restore' | 'kept'): void {
  if (draftTimer) clearTimeout(draftTimer);
  draftTimer = null;
  draftFailed = false;
  draftReplaced++;
  const t = nextToken('restore');
  reloadReferences(d?.references ?? null);
  const region = d?.region as DraftRegion;
  if (why === 'kept') {
    const inner = region?.inner ?? null;
    const margin = region?.margin ?? state.margin;
    if (!sameRect(inner, state.inner) || margin !== state.margin) {
      // EDT's echo of this region is not an edit (no draft save, no prompt reset).
      editorInner = inner;
      set({ inner, margin });
      if (!inner) editorBridge.setRegion(null);
      void refit();
    }
  }
  set({
    prompt: d?.final_prompt ?? '',
    seedMode: d?.seed !== null && d?.seed !== undefined ? 'pinned' : 'random',
    seed: d?.seed ?? null,
    blendInstruction: d?.blend_instruction !== false,
    promptHelpers: d?.prompt_helpers ?? null,
    promptRetry: null,
  });
  const model = d?.model_id ?? state.modelId;
  let loaded = Promise.resolve();
  if (model) loaded = selectModel(model, d?.controls ?? null);
  else schedule();
  if (why === 'restore')
    void loaded.then(() => (isCurrent('restore', t) ? keepLiveRegion(d, t) : undefined));
}

/** OQ-EDT-14 A after a restore: the draft points at EDT's live region and stored mask again
 *  (one save, after the restored model and controls loaded), so a reopen shows what the DM
 *  sees. Nothing is written when the restored draft already matches. */
async function keepLiveRegion(d: ProjectSnapshot['draft'], t: number): Promise<void> {
  let mask: { mask_id: string | null } | undefined;
  try {
    // Submits the live mask first if it changed; null = no region (or nothing painted).
    mask = { mask_id: (await flushMask())?.mask_id ?? null };
  } catch {
    mask = undefined; // EDT keeps it unsaved and retries; its own submit re-points the draft.
  }
  if (!isCurrent('restore', t) || draftTimer) return; // an edit since then saves it all
  const region = d?.region as DraftRegion;
  const sameRegion =
    sameRect(region?.inner ?? null, state.inner) &&
    (!state.inner || (region?.margin ?? DEFAULT_MARGIN) === state.margin);
  const sameMask = !mask || (d?.mask_id ?? null) === mask.mask_id;
  if (sameRegion && sameMask) return;
  if (mask?.mask_id) takeMask(mask.mask_id);
  void putDraft(mask).catch(() => undefined); // shown in the save segment
}

/** The draft's mask changed (EDT submitted the live mask, R7). The mask isn't cost-affecting
 *  (FR-RGN-12), but an estimate that failed (`mask_invalid` for the previous region's mask)
 *  runs again for the new one (walk D2). */
function takeMask(maskId: string | null): void {
  if (maskId === state.maskId) return;
  const failed = state.estimate.status === 'error';
  set({ maskId });
  if (failed) debouncer.reset();
  schedule();
}

async function refreshIterations(): Promise<void> {
  if (!state.projectId) return;
  const t = nextToken('iterations');
  try {
    const rows = await api.region.iterations();
    if (!isCurrent('iterations', t)) return;
    const before = orderRows(state.iterations)[0]?.job_id ?? null;
    const newest = orderRows(rows)[0]?.job_id ?? null;
    // A new job selects itself; otherwise keep the user's pick (FR-RGN-40).
    const selected = newest !== before ? newest : defaultSelection(rows, state.selectedJobId);
    const changed = selected !== state.selectedJobId;
    const live = { ...state.live };
    for (const r of rows)
      if (!live[r.job_id] && isActive(r.state))
        live[r.job_id] = {
          state: r.state,
          progress: null,
          cost: r.cost,
          // R108: the row keeps a fetch error across a reopen (the strip's hint, Fetch again).
          error: r.error ?? null,
          longRunning: false,
          startedAt: Date.now(),
        };
    set({
      iterations: rows,
      selectedJobId: selected,
      live,
      ...(changed ? { selectedCandidateId: null, preview: null } : {}),
      // A new job (a Region edit or New image submit): earlier notices are done (walk-p4r L6).
      ...(newest !== before ? { trackerNotice: null } : {}),
    });
    if (changed) editorBridge.setCompare(null);
    // The open-time "N job(s) can resume" banner ends with the last running job (walk D7).
    if (!activeJobId(state)) projectStore.clearWarning('resumable');
    syncPicker();
    schedule();
  } catch {
    // `no_project` or a transient error: the next event retries.
  }
}

async function loadModels(remembered: Values | null): Promise<void> {
  // A late list of the previous project (or an older load) must not select a model with its
  // remembered controls in this one (the RGN twin of GEN's FR-GEN-19 guard).
  const pid = state.projectId;
  const t = nextToken('models');
  const stale = () => !isCurrent('models', t) || state.projectId !== pid;
  set({ modelsLoading: true, modelsError: null });
  try {
    const { models, stale: cached } = await api.provider.listModels('edit_masked');
    if (stale()) return;
    set({ models, modelsStale: cached, modelsLoading: false });
    // A saved model the list no longer offers falls back in `selectModel` (FR-RGN-11).
    const id = (models.length ? state.modelId : null) ?? models[0]?.id ?? null;
    if (id) await selectModel(id, remembered);
    else set({ modelId: null, caps: null, evaluation: null });
  } catch (e) {
    if (stale()) return;
    set({ modelsLoading: false, modelsError: uiError(e) });
  }
  probeSoon();
}

async function evaluate(): Promise<void> {
  const s = state;
  if (!s.caps || !s.modelId) return;
  const t = nextToken('evaluate');
  try {
    const r = await api.region.evaluateControls(
      s.modelId,
      evaluateInput(s.caps, s.values, s.prompt, s.seedMode === 'pinned' ? s.seed : null),
    );
    // The core resets and re-evaluates itself (FR-RGN-33); one call is enough.
    const { values, touched, notices } = fromEvaluation(s.caps, s.values, s.touched, r);
    const evaluation = r.controls;
    if (!isCurrent('evaluate', t) || state.modelId !== s.modelId) return;
    set((cur) => ({
      evaluation,
      values,
      touched,
      notices: notices.length ? [...cur.notices, ...notices] : cur.notices,
    }));
  } catch (e) {
    if (!isCurrent('evaluate', t)) return;
    set({ capsError: uiError(e) });
  }
  schedule();
}

async function refit(): Promise<void> {
  const s = state;
  if (!s.projectId || !s.inner) {
    set({ fit: null, fitError: null });
    schedule();
    return;
  }
  const t = nextToken('fit');
  try {
    const fit = await api.region.fit(s.projectId, s.inner, s.margin, s.modelId ?? undefined);
    if (!isCurrent('fit', t)) return;
    set({ fit, fitError: null });
    // BL-14: EDT draws the region RGN validated (margin, model, Retry's region).
    editorBridge.setRegion({ inner: fit.inner, outer: fit.outer });
  } catch (e) {
    if (!isCurrent('fit', t)) return;
    set({ fit: null, fitError: uiError(e) });
  }
  schedule();
}

/** #56: what a discard says; the trash keeps it 30 days (Storage → Restore). */
const TRASH_NOTICE = (n: number): string =>
  n === 0
    ? 'Nothing to discard.'
    : `${n === 1 ? 'Discarded' : `${n} candidates discarded`}: in the trash for 30 days (Storage → Restore).`;

/** #61: Discard all's toast. */
export const DISCARD_ALL_NOTICE = (n: number): string =>
  n === 0
    ? 'Nothing to discard.'
    : `${n} ${n === 1 ? 'result' : 'results'} in the trash for 30 days`;

// ── Picker (R19) ─────────────────────────────────────────────────────────────────────────────

const pickerHandlers = {
  onSelect: (id: string) => void rgn.selectCandidate(id),
  onAccept: (id: string) => void rgn.accept(id),
  onStar: (id: string, starred: boolean) => void rgn.star(id, starred),
  onDiscard: (id: string) => void rgn.discard(id),
};

/** #56: "Discard the rest" is offered once the iteration has an accepted candidate and others
 *  that aren't starred. */
const withDiscardRest = { ...pickerHandlers, onDiscardRest: () => void rgn.discardRest() };

/** A candidate's file, absolute, for the picker item's menu (#63). */
function candidateFile(all: CandidateRecord[], id: string): string | null {
  const dir = projectStore.get().project?.project_dir;
  const file = all.find((c) => c.id === id)?.file;
  return dir && file ? `${dir}/${file}` : null;
}

function syncPicker(): void {
  const s = state;
  const jobId = s.selectedJobId;
  const list = jobId ? iterationCandidates(s.candidates, jobId) : [];
  if (!s.projectId || list.length === 0) {
    editorBridge.setCandidates(null);
    return;
  }
  const candidates: PickerCandidate[] = list.map((c) => ({
    id: c.id,
    index: c.index,
    status: c.status,
    starred: c.starred,
    accepted: c.accepted,
    thumbUrl: s.thumbs[c.id] ?? null,
    preview:
      c.id === s.selectedCandidateId && s.preview
        ? { url: s.preview.url, rect: s.preview.rect, alone: s.preview.alone }
        : null,
    warning: c.aspectWarning ? ASPECT_WARNING : null,
    file: candidateFile(s.candidates, c.id),
  }));
  const selected = list.some((c) => c.id === s.selectedCandidateId) ? s.selectedCandidateId : null;
  const rest = list.some((c) => c.accepted) && list.some((c) => !c.accepted && !c.starred);
  editorBridge.setCandidates(candidates, rest ? withDiscardRest : pickerHandlers, selected);
  const missingThumbs = list.filter(
    (c) => c.status === 'ready' && !s.thumbs[c.id] && !thumbsInFlight.has(c.id),
  );
  const pid = s.projectId;
  for (const c of missingThumbs) {
    thumbsInFlight.add(c.id);
    thumbnailUrl(pid, c.id)
      .then(
        (url) => {
          if (state.projectId !== pid) return;
          set((cur) => ({ thumbs: { ...cur.thumbs, [c.id]: url } }));
          syncPicker();
        },
        () => undefined,
      )
      .finally(() => thumbsInFlight.delete(c.id));
  }
}

/** FR-GEN-25: a New image iteration (its candidates are previewed whole and picked, never
 *  baked; any of them can be picked, OQ-GEN-08). */
const isGenerateJob = (s: RgnState, jobId: string | null): boolean =>
  !!jobId && s.iterations.some((r) => r.job_id === jobId && r.operation === 'generate');

/** FR-GEN-26: the whole candidate; compared when it has the working image's size, else alone. */
async function previewGenerate(jobId: string, candId: string): Promise<void> {
  const t = nextToken('preview');
  try {
    const p = await api.gen.preview(jobId, candId);
    if (!isCurrent('preview', t) || state.selectedCandidateId !== candId) return;
    const alone = !p.same_size;
    set({ preview: { key: p.key, url: p.url, rect: p.rect, alone } });
    editorBridge.setCompare({ url: p.url, rect: p.rect, alone });
  } catch (e) {
    if (!isCurrent('preview', t)) return;
    const err = uiError(e);
    set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
  }
}

/** FR-GEN-29: undo = restore the parent revision, redo = the pick's; then PRJ's snapshot is read
 *  again so the canvas follows the bottom image (or goes back to "No image yet"). */
function pickUndoEntry(parent: string, later: string, label = 'Pick new image'): UndoEntry {
  const e = revisionUndoEntry(label, parent, later);
  return {
    ...e,
    undo: async () => {
      await e.undo();
      await projectStore.reload();
    },
    redo: async () => {
      await e.redo();
      await projectStore.reload();
    },
  };
}

/** FR-GEN-28's pick notice (walk-gen L4: "1 patch layer … restores it"). */
export const PATCHES_KEPT = (n: number): string =>
  n === 1
    ? '1 patch layer kept in history (undo restores it).'
    : `${n} patch layers kept in history (undo restores them).`;

/** Picks run one at a time (FR-GEN-29): each takes its undo parent after the one before it
 *  refreshed the head, so a quick second pick never skips the first in the undo stack. */
let picking: Promise<void> = Promise.resolve();

/** FR-GEN-27/28/30: picks a generate candidate as the new bottom image (one revision, undoable),
 *  from any generate iteration (no spend). */
function pickNewImage(jobId: string, candidateId: string): Promise<void> {
  const pid = state.projectId;
  const run = picking.then(() => pickNow(pid, jobId, candidateId));
  picking = run.catch(() => undefined);
  return run;
}

async function pickNow(pid: string | null, jobId: string, candidateId: string): Promise<void> {
  if (!pid || state.projectId !== pid) return;
  // Enter twice on one candidate: it is the base image already (no second revision).
  const layers = state.layers as (Layer & { candidate_id?: string })[];
  if (layers.length === 1 && layers[0]?.kind === 'base' && layers[0].candidate_id === candidateId)
    return;
  const parent = state.headRevision;
  try {
    const r = await ownBaseWrite(() => api.gen.pick(jobId, candidateId));
    if (parent) pushUndo(pickUndoEntry(parent, r.revision_id));
    const kept = r.patches_dropped ?? 0;
    set({
      trackerNotice: {
        kind: 'info',
        text: kept ? `New image picked. ${PATCHES_KEPT(kept)}` : 'New image picked.',
      },
      preview: null,
    });
    editorBridge.setCompare(null);
  } catch (e) {
    const err = uiError(e);
    set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
  }
  // The snapshot isn't refetched on commit: the canvas and the tab strip follow PRJ's.
  await projectStore.reload();
  await Promise.all([refreshProject(), refreshIterations()]);
}

/** What a drop on Working did (FR-PRJ-55): the panel words the notice. */
export type DropResult =
  { ok: true; file: string; patchesDropped: number } | { ok: false; code: string; message: string };

/** FR-PRJ-55 (#61): one image file dropped on the project panel's Working section becomes the
 *  bottom image as one undoable revision, exactly as a pick does: queued with picks (FR-GEN-29),
 *  refused while a job runs (R97) or the project is read-only, undo = restore the parent. */
export function dropNewImage(path: string): Promise<DropResult> {
  const run = picking.then(() => dropNow(path));
  picking = run.then(
    () => undefined,
    () => undefined,
  );
  return run;
}

async function dropNow(path: string): Promise<DropResult> {
  let out: DropResult;
  try {
    const r = await ownBaseWrite(() => api.project.baseFromFile(path));
    // The core names the parent: something else may have been committed during the copy.
    pushUndo(pickUndoEntry(r.parent_revision, r.revision_id, 'Drop new image'));
    out = { ok: true, file: r.file, patchesDropped: r.patches_dropped ?? 0 };
    if (state.preview) set({ preview: null });
    editorBridge.setCompare(null);
  } catch (e) {
    const err = uiError(e);
    out = {
      ok: false,
      code: isFolderMovedError(e) ? 'folder_moved' : err.code,
      message: err.message,
    };
  }
  // The canvas and the tab strip follow PRJ's snapshot, as after a pick.
  await projectStore.reload();
  await Promise.all([refreshProject(), refreshIterations()]);
  return out;
}

/** The accept in flight (FR-RGN-30): a second one of the same candidate while it runs joins
 *  it; one of another candidate is refused with a notice (night review 12b). */
let accepting: Promise<void> | null = null;
let acceptingKey: string | null = null;
/** A refused accept stays said after the running one ends (its notice would hide it). */
let acceptRefused = false;
export const ACCEPT_BUSY_TEXT = 'Another patch is still being accepted. Accept this one after it.';
const ACCEPTED_REFUSED_TEXT =
  'Patch accepted. The other candidate wasn’t accepted: accept it again.';
/** Re-tunes run one after another (FR-RGN-30). */
let retuning: Promise<void> = Promise.resolve();

async function acceptNow(jobId: string, candidateId: string): Promise<void> {
  const s = state;
  const parent = s.headRevision;
  try {
    if (!(await projectStore.flush())) return; // FR-PRJ-19: the revision holds the draft
    const r = await api.region.accept({
      job_id: jobId,
      candidate_id: candidateId,
      blend: s.blend,
    });
    if (parent) pushUndo(revisionUndoEntry('Accept patch', parent, r.revision_id));
    const text = acceptRefused ? ACCEPTED_REFUSED_TEXT : 'Patch accepted.';
    set({ prompt: '', trackerNotice: { kind: 'info', text }, preview: null });
    editorBridge.setCompare(null);
    saveDraftSoon();
  } catch (e) {
    const err = uiError(e);
    set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
  }
  await Promise.all([refreshProject(), refreshIterations()]);
}

async function retuneNow(): Promise<void> {
  const s = state;
  const layer = s.selectedCandidateId ? layerOf(s, s.selectedCandidateId) : undefined;
  if (!layer) return;
  const parent = s.headRevision;
  try {
    if (!(await projectStore.flush())) return; // FR-PRJ-19: the revision holds the draft
    const r = await api.region.retune(layer.id, s.blend);
    if (parent) pushUndo(revisionUndoEntry('Re-tune patch', parent, r.revision_id));
    set({ trackerNotice: { kind: 'info', text: 'Patch re-tuned.' } });
  } catch (e) {
    const err = uiError(e);
    set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
  }
  await refreshProject();
}

async function previewSelected(): Promise<void> {
  const s = state;
  const jobId = s.selectedJobId;
  const candId = s.selectedCandidateId;
  if (!jobId || !candId) return;
  if (isGenerateJob(s, jobId)) return previewGenerate(jobId, candId);
  const t = nextToken('preview');
  try {
    const p = await api.region.preview({ job_id: jobId, candidate_id: candId, blend: s.blend });
    if (!isCurrent('preview', t) || state.selectedCandidateId !== candId) return;
    set({ preview: p });
    if (p.notices?.includes('colour_match_skipped')) {
      set({
        trackerNotice: {
          kind: 'info',
          text: 'Colour match skipped: less than 1 % of the region is unmasked.',
        },
      });
    }
    editorBridge.setCompare({ url: p.url, rect: p.rect });
  } catch (e) {
    if (!isCurrent('preview', t)) return;
    const err = uiError(e);
    set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
  }
}

const layerOf = (s: RgnState, candidateId: string) =>
  (s.layers as (Layer & { candidate_id?: string })[]).find(
    (l) => l.kind === 'patch' && l.candidate_id === candidateId,
  );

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

function subscribe(): void {
  if (unsubscribe) return;
  const subs = [
    onEventSafe('rgn:job-state', (p) => {
      const prev = state.live[p.job_id];
      set((cur) => ({
        live: {
          ...cur.live,
          [p.job_id]: {
            state: p.state,
            progress: p.progress,
            cost: p.cost,
            error: p.error ?? null,
            longRunning: p.long_running ?? prev?.longRunning ?? false,
            startedAt: prev?.startedAt ?? Date.now(),
          },
        },
      }));
      if (!prev || prev.state !== p.state) void refreshIterations();
      if (p.state === 'fetched' || p.state === 'closed') void refreshProject();
    }),
    onEventSafe('rgn:candidate-ready', () => void refreshProject()),
    // R104: the original can't be decoded, so Generate can't run; say why instead of "loading".
    onEventSafe('project:original-failed', (p) => {
      if (p.project_id === state.projectId)
        set({ submitError: { code: p.code, message: 'The original can’t be read.' } });
    }),
    onEventSafe('rgn:spend', (p) =>
      set((cur) => ({
        spend: { spend: p.spend, cap: p.cap, threshold: cur.spend?.threshold ?? null },
      })),
    ),
    onEventSafe('project:committed', () => {
      void refreshProject();
      void refreshIterations();
    }),
    // #55: the Settings text changed.
    onEventSafe('rgn:blend-instruction', (p) => set({ blendText: p.for_project })),
    onEventSafe('provider:status-changed', () =>
      // Back online: the stale or missing list and a failed capability load reload at once.
      refreshProvider().then(() => {
        if (state.provider?.connectivity !== 'offline' && needsProbe(state)) void reloadModels();
      }),
    ),
    Promise.resolve(
      // Keep other (walk 2 N1): the kept draft. Keep this: the panel is this version already
      // (the core saved the refused draft; a save still waiting now succeeds).
      projectStore.onResolved((p, keep) => {
        if (p.project_id !== state.projectId || keep !== 'other') return;
        set({ headRevision: p.head_revision, maskId: p.draft?.mask_id ?? null });
        applyRestoredDraft(p.draft, 'kept');
      }),
    ),
  ];
  // §11 (walk owner-UX L2): PRJ's folder-moved signal blocks estimates and Generate.
  const syncMoved = () => {
    const moved = folderMoved(projectStore.get());
    if (moved === state.folderMoved) return;
    set({ folderMoved: moved });
    schedule();
  };
  syncMoved();
  const offProject = projectStore.subscribe(syncMoved);
  const offGuard = projectStore.addCloseGuard(flushOnClose);
  const offFlush = projectStore.addFlush(flushDraft);
  unsubscribe = () => {
    offGuard();
    offFlush();
    offProject();
    subs.forEach(
      (p) =>
        void p
          .then((u) => u())
          // The core went away first (app close, test teardown).
          .catch(() => undefined),
    );
  };
}

/** FR-RGN-11: a remembered model (draft, restored job) that the loaded list no longer offers. */
const MODEL_GONE = 'The saved model isn’t available; the first one is selected.';

async function selectModel(wanted: string, remembered: Values | null): Promise<void> {
  // A remembered model the list no longer offers (e.g. removed from the overlay) falls back
  // to the first offered model, with a notice (FR-RGN-11).
  const gone = state.models.length > 0 && !state.models.some((m) => m.id === wanted);
  const id = gone ? state.models[0]!.id : wanted;
  const t = nextToken('caps');
  set({ modelId: id, capsLoading: true, capsError: null, evaluation: null });
  try {
    const caps = await api.provider.getCapabilities(id);
    if (!isCurrent('caps', t)) return;
    // The gone model's remembered values don't carry over to another model.
    const r = withRemembered(caps, gone ? null : remembered);
    const notices = gone ? [MODEL_GONE, ...r.notices] : r.notices;
    set({ caps, capsLoading: false, values: r.values, touched: r.touched, notices });
    await Promise.all([evaluate(), refit()]);
  } catch (e) {
    if (!isCurrent('caps', t)) return;
    set({ caps: null, capsLoading: false, capsError: uiError(e) });
    schedule();
    probeSoon();
  }
}

// ── Actions ──────────────────────────────────────────────────────────────────────────────────

export const rgn = {
  get: (): RgnState => state,
  /** Reads the spend settings again (after the Agent job dialog wrote them, FR-RGN-48). */
  reloadSpend: (): Promise<void> => loadSpend(),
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
    rgn.detach();
    const d = project.draft;
    const region = d?.region as { inner?: RectPx; margin?: number } | null | undefined;
    set({
      projectId: project.project_id,
      readOnly: project.read_only,
      // Opening never writes the draft (walk D2): the saved region stands until EDT restores it.
      inner: region?.inner ?? null,
      prompt: d?.final_prompt ?? '',
      seedMode: d?.seed !== null && d?.seed !== undefined ? 'pinned' : 'random',
      seed: d?.seed ?? null,
      blendInstruction: d?.blend_instruction !== false,
      promptHelpers: d?.prompt_helpers ?? null,
      promptRetry: null,
      margin: region?.margin ?? DEFAULT_MARGIN,
      maskId: d?.mask_id ?? null,
      modelId: d?.model_id ?? null,
      layers: project.layers,
      headRevision: project.head_revision,
    });
    subscribe();
    await Promise.all([
      refreshProvider(),
      loadSpend(),
      refreshIterations(),
      refreshProject(),
      loadModels(d?.controls ?? null),
      loadBlendText(),
    ]);
  },

  /** The References block changed (REF, FR-REF-20): re-render submit; save a user edit. */
  referencesChanged(save: boolean): void {
    set({});
    schedule();
    if (save) saveDraftSoon();
  },

  detach(): void {
    unsubscribe?.();
    unsubscribe = null;
    debouncer.reset();
    if (draftTimer) clearTimeout(draftTimer);
    if (previewTimer) clearTimeout(previewTimer);
    if (probeTimer) clearTimeout(probeTimer);
    draftTimer = previewTimer = probeTimer = null;
    draftFailed = false;
    editorInner = null;
    regionTaken = false;
    thumbsInFlight.clear();
    accepting = acceptingKey = null; // another project's accept doesn't hold this one's
    acceptRefused = false;
    retuning = Promise.resolve();
    for (const k of Object.keys(tokens)) nextToken(k);
    if (state.projectId) editorBridge.setCandidates(null);
    state = { ...initial, maskPainted: state.maskPainted }; // EDT's, not the project's
    reportJobRequested('rgn', false);
    for (const l of listeners) l();
  },

  /** EDT's region for the attached project, once EDT has restored it (FR-EDT-19). The first value
   *  is the reopened region: taken without a draft save or a prompt reset (walk D2); every later
   *  one is an edit (`setRegion`). */
  editorRegion(inner: RectPx | null): void {
    if (regionTaken) return rgn.setRegion(inner);
    regionTaken = true;
    editorInner = inner;
    set({ inner });
    void refit();
  },

  /** EDT's validated region changed (R18). Null = the region was removed. */
  setRegion(inner: RectPx | null): void {
    if (sameRect(inner, editorInner)) return;
    editorInner = inner;
    // A new region starts with an empty prompt (FR-RGN-11): removing it clears the prompt, and
    // its mask goes with it (FR-EDT-20); the next region's mask arrives when EDT submits it.
    set(inner ? { inner } : { inner: null, prompt: '', maskId: null });
    saveDraftSoon();
    void refit();
  },

  pickModel(id: string): Promise<void> {
    const keep = Object.fromEntries(state.touched.map((n) => [n, state.values[n]]));
    saveDraftSoon();
    return selectModel(id, keep);
  },

  setValue(name: string, value: unknown): void {
    set((s) => ({
      values: { ...s.values, [name]: value },
      touched: s.touched.includes(name) ? s.touched : [...s.touched, name],
    }));
    saveDraftSoon();
    schedule();
    void evaluate();
  },

  /** #55: the "Blend with surroundings" toggle (saved in the draft). */
  setBlendInstruction(on: boolean): void {
    set({ blendInstruction: on });
    saveDraftSoon();
  },

  /** EDT's live mask has paint (true), is empty (false), or EDT has none (null). */
  setMaskPainted(painted: boolean | null): void {
    if (painted !== state.maskPainted) {
      set({ maskPainted: painted });
      schedule();
    }
  },

  /** FR-PRM-05: a helper tick change (always the explicit list); saved with the draft, not on
   *  the undo stack, never re-estimates (FR-PRM-08). */
  setPromptHelpers(ids: string[]): void {
    set({ promptHelpers: ids });
    saveDraftSoon();
  },

  setPrompt(prompt: string): void {
    set({ prompt });
    saveDraftSoon();
    // FR-RGN-12: the prompt never re-estimates; schedule() only re-checks "required".
    schedule();
  },

  setSeedMode(mode: 'random' | 'pinned'): void {
    set((s) => ({ seedMode: mode, seed: mode === 'pinned' ? (s.seed ?? 0) : s.seed }));
    saveDraftSoon();
  },

  setSeed(seed: number | null): void {
    set({ seed });
    saveDraftSoon();
  },

  setMargin(margin: number): void {
    set({ margin: Math.max(0, Math.min(512, Math.round(margin))) });
    saveDraftSoon();
    void refit();
  },

  /** FR-RGN-12: a failed estimate (rate limit, 5xx, io…) is asked again for the same inputs;
   *  without this the error stays until a cost-affecting input changes. */
  retryEstimate(): void {
    if (state.estimate.status !== 'error') return;
    debouncer.reset();
    schedule();
  },

  dismissNotices(): void {
    set({ notices: [] });
  },

  async openConfirm(): Promise<void> {
    if (submitBlocker(state)) return;
    await loadSpend();
    set({ confirmOpen: true, confirmError: null, submitError: null });
  },

  closeConfirm(): void {
    set({ confirmOpen: false, confirmError: null });
  },

  /** Confirm-dialog OK: store the spend settings if asked, then submit (FR-RGN-13..17). */
  async confirm(plan: ConfirmPlan): Promise<void> {
    const s = state;
    const draft = currentDraft(s);
    const est = s.estimate.result;
    if (!draft || !est || !plan.canConfirm) return;
    set({ submitting: true, confirmError: null });
    try {
      if (plan.saveSpend) {
        const spend = await api.region.setSpend(plan.saveSpend);
        set({ spend });
      }
      // R7: EDT submits the live mask first, so the job sends exactly what the DM sees.
      const ref = await flushMask();
      if (ref) set({ maskId: ref.mask_id });
      const sent = ref ? { ...draft, mask_id: ref.mask_id } : draft;
      const submit = (estimateId: string) =>
        api.region.submit({
          draft: sent,
          estimate_id: estimateId,
          confirmations: plan.confirmations,
        });
      let job_id: string;
      try {
        ({ job_id } = await submit(est.estimate_id));
      } catch (e) {
        // BL-36: the estimate expired while the dialog was open. Estimate again; submit only
        // when the new one stays within what was confirmed, else show the confirm again.
        if (uiError(e).code !== 'estimate_stale') throw e;
        const fresh = await api.region.estimate(state.projectId!, sent);
        set({
          estimate: { status: 'ready', result: fresh, error: null, signature: debouncer.signature },
          spend: { spend: fresh.spend, cap: fresh.cap, threshold: fresh.threshold },
        });
        if (!withinConfirmed(fresh, plan)) {
          set({
            submitting: false,
            confirmError: {
              code: 'estimate_changed',
              message:
                'The estimate changed while this dialog was open. Check it and confirm again.',
            },
          });
          return;
        }
        ({ job_id } = await submit(fresh.estimate_id));
      }
      set((cur) => ({
        submitting: false,
        confirmOpen: false,
        selectedJobId: job_id,
        selectedCandidateId: null,
        preview: null,
        promptRetry: null, // FR-PRM-10: the badges were about the retried job
        live: {
          ...cur.live,
          [job_id]: cur.live[job_id] ?? {
            state: 'submitted',
            progress: 0,
            cost: est.cost,
            error: null,
            longRunning: false,
            startedAt: Date.now(),
          },
        },
      }));
      editorBridge.setCompare(null);
      settleReferences(); // the Retry flags are history now (FR-REF-26)
      await Promise.all([refreshIterations(), loadSpend(), refreshProject()]);
    } catch (e) {
      const err = uiError(e);
      if (err.code === 'over_spend_cap' || err.code === 'confirmation_missing') {
        await loadSpend();
        set({ submitting: false, confirmError: err });
        return;
      }
      set({ submitting: false, confirmOpen: false, submitError: err });
      if (isFolderMovedError(e)) projectStore.noteFolderMoved(); // blocks Generate (L2)
      if (err.code === 'estimate_stale') debouncer.force();
      // FR-REF-21: a ticked reference is gone; the block shows which, and the next edit or
      // resolve re-estimates.
      if (err.code === 'reference_unavailable') refreshReferences();
      void refreshIterations();
    }
  },

  async cancelJob(jobId: string): Promise<void> {
    try {
      const { result } = await api.region.cancel(jobId);
      set({
        trackerNotice:
          result === 'canceled'
            ? { kind: 'info', text: 'Job canceled.' }
            : { kind: 'info', text: 'This job can’t be canceled at this point; it continues.' },
      });
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
    void refreshIterations();
  },

  /** R102: download a succeeded job's results again. Never a submit, never a new charge. */
  async fetchAgain(jobId: string): Promise<void> {
    try {
      await api.region.fetchAgain(jobId);
      set({ trackerNotice: null });
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
  },

  /** FR-RGN-21: pre-fill the panel from the job, then estimate → confirm again. A generate
   *  job's Retry goes to the New image tab (FR-GEN-32). */
  async retry(jobId: string): Promise<void> {
    const row = state.iterations.find((r) => r.job_id === jobId);
    if (row?.operation === 'generate') {
      if (!generateTab.retry(NEW_IMAGE_TAB, jobId))
        set({ trackerNotice: { kind: 'error', text: 'This job can’t be retried here.' } });
      return;
    }
    generateTab.select(REGION_TAB);
    const pid = state.projectId;
    try {
      const d = await api.region.retryDraft(jobId);
      // Another project opened meanwhile: this job's draft is not its draft (FR-GEN-19).
      if (state.projectId !== pid) return;
      set({
        prompt: d.final_prompt,
        seedMode: d.seed === null ? 'random' : 'pinned',
        seed: d.seed,
        blendInstruction: d.blend_instruction !== false,
        // FR-PRM-10: the job's helpers ticked again, changed / missing ones badged.
        promptHelpers: d.prompt_helpers ?? null,
        promptRetry: d.prompt_retry ?? null,
        margin: d.region.margin,
        inner: d.region.inner,
        maskId: d.mask_id,
        submitError: null,
        trackerNotice: {
          kind: 'info',
          text: 'The panel is filled from the job. Check it, then submit.',
        },
      });
      debouncer.reset();
      // FR-RGN-44: the job's references, with changed / missing flags (REF resets its block).
      restoreReferences(d.references ?? null);
      await selectModel(d.model_id, d.controls);
      if (state.projectId === pid) saveDraftSoon();
    } catch (e) {
      if (state.projectId !== pid) return;
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
  },

  async dismiss(jobId: string): Promise<void> {
    try {
      const { trashed } = await api.region.dismiss(jobId);
      set({
        trackerNotice: {
          kind: 'info',
          // #56: a dismiss keeps the candidates; only an explicit discard trashes.
          text: trashed
            ? `Dismissed; ${trashed} candidate${trashed === 1 ? '' : 's'} moved to the trash.`
            : 'Dismissed. Its candidates are kept; discard the ones you don’t want.',
        },
      });
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
    await Promise.all([refreshIterations(), refreshProject()]);
  },

  selectIteration(jobId: string): void {
    if (state.selectedJobId === jobId) return;
    set({ selectedJobId: jobId, selectedCandidateId: null, preview: null, trackerNotice: null });
    editorBridge.setCompare(null);
    syncPicker();
  },

  async selectCandidate(id: string): Promise<void> {
    set({ selectedCandidateId: id, preview: null });
    await previewSelected();
    syncPicker();
  },

  setBlend(patch: Partial<RgnBlend>): void {
    set((s) => ({ blend: { ...s.blend, ...patch } }));
    if (isGenerateJob(state, state.selectedJobId)) return; // a whole image has no blend
    if (previewTimer) clearTimeout(previewTimer);
    previewTimer = setTimeout(() => {
      previewTimer = null;
      void previewSelected();
    }, PREVIEW_DEBOUNCE_MS);
  },

  accept(candidateId: string): Promise<void> {
    const s = state;
    const jobId = s.selectedJobId;
    if (!jobId) return Promise.resolve();
    if (isGenerateJob(s, jobId)) return pickNewImage(jobId, candidateId);
    // FR-RGN-30: a second Enter while the accept runs is the same accept, not a refused one.
    const key = `${jobId}/${candidateId}`;
    if (accepting && acceptingKey === key) return accepting;
    if (accepting) {
      acceptRefused = true;
      set({ trackerNotice: { kind: 'error', text: ACCEPT_BUSY_TEXT } });
      return Promise.resolve();
    }
    acceptRefused = false;
    const run = acceptNow(jobId, candidateId).finally(() => {
      if (accepting === run) accepting = acceptingKey = null;
    });
    accepting = run;
    acceptingKey = key;
    return run;
  },

  /** FR-RGN-29: re-bake the accepted patch of the selected candidate with the current blend.
   *  Re-tunes run one at a time, so each takes its layer and undo parent after the one before
   *  it refreshed the head (FR-RGN-30). */
  retune(): Promise<void> {
    const run = retuning.then(retuneNow);
    retuning = run.catch(() => undefined);
    return run;
  },

  async star(candidateId: string, starred: boolean): Promise<void> {
    const jobId = state.selectedJobId;
    if (!jobId) return;
    try {
      await api.region.star(jobId, candidateId, starred);
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
    await refreshProject();
  },

  async discard(candidateId: string): Promise<void> {
    const jobId = state.selectedJobId;
    if (!jobId) return;
    try {
      await api.region.discard(jobId, candidateId);
      if (state.selectedCandidateId === candidateId) {
        set({ selectedCandidateId: null, preview: null });
        editorBridge.setCompare(null);
      }
      // Walk owner-UX L3: one notice, shown here (Results' and Storage's go).
      set({ trackerNotice: null });
      projectStore.setTrashNotice({ at: 'tracker', text: TRASH_NOTICE(1) });
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
    await Promise.all([refreshProject(), refreshIterations()]);
  },

  /** #56: "Discard the rest" of the selected iteration: one commit, restored from the trash. */
  async discardRest(): Promise<void> {
    const jobId = state.selectedJobId;
    if (!jobId) return;
    try {
      const { trashed } = await api.region.discardRest(jobId);
      const sel = state.candidates.find((c) => c.id === state.selectedCandidateId);
      if (sel && sel.status !== 'accepted' && !sel.starred) {
        set({ selectedCandidateId: null, preview: null });
        editorBridge.setCompare(null);
      }
      set({ trackerNotice: null });
      projectStore.setTrashNotice({ at: 'tracker', text: TRASH_NOTICE(trashed) });
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
    await Promise.all([refreshProject(), refreshIterations()]);
  },

  /** #61: "Discard all" of a result set (never the accepted one): one commit, no confirm, a
   *  toast with Undo. */
  async discardAll(jobId: string): Promise<void> {
    try {
      const { trashed, undo_id } = await api.region.discardAll(jobId);
      const sel = state.candidates.find((c) => c.id === state.selectedCandidateId);
      if (sel && sel.job_id === jobId && sel.status !== 'accepted') {
        set({ selectedCandidateId: null, preview: null });
        editorBridge.setCompare(null);
      }
      set({ trackerNotice: null });
      projectStore.setTrashNotice({
        at: 'tracker',
        text: DISCARD_ALL_NOTICE(trashed),
        ...(undo_id ? { undo: () => void rgn.undoDiscardAll(undo_id) } : {}),
      });
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
    await Promise.all([refreshProject(), refreshIterations()]);
  },

  /** #61: the toast's Undo: every result of that Discard all back as it was, star included.
   *  walk-61 L2: "N results restored." is the one trash notice too, so a later discard anywhere
   *  replaces it instead of showing next to it. */
  async undoDiscardAll(undoId: string): Promise<void> {
    projectStore.setTrashNotice(null);
    try {
      const { restored } = await api.region.undoDiscardAll(undoId);
      set({ trackerNotice: null });
      projectStore.setTrashNotice({
        at: 'tracker',
        text: `${restored} ${restored === 1 ? 'result' : 'results'} restored.`,
      });
    } catch (e) {
      const err = uiError(e);
      set({ trackerNotice: { kind: 'error', text: errorText(err.code, err.message) } });
    }
    await Promise.all([refreshProject(), refreshIterations()]);
  },

  clearTrackerNotice(): void {
    set({ trackerNotice: null });
  },
};

export const selectedLayer = (s: RgnState) =>
  s.selectedCandidateId ? layerOf(s, s.selectedCandidateId) : undefined;

export function useRgn<T>(select: (s: RgnState) => T): T {
  return useSyncExternalStore(
    rgn.subscribe,
    () => select(state),
    () => select(state),
  );
}

/** GEN (FR-GEN-22): the project's active job, shared by both tabs (one per project). */
export function useActiveJobId(): string | null {
  return useRgn(activeJobId);
}

/** GEN after its submit or a tracker action: the tracker, the spend and the candidates again. */
export async function refreshJobs(): Promise<void> {
  await Promise.all([refreshIterations(), loadSpend(), refreshProject()]);
}
