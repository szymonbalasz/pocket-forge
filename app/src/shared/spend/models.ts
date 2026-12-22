// The model and its controls in a generate tab, once for Region edit (RGN) and New image (GEN):
// the provider's status, the model list, picking a model, the core's evaluation of the control
// values and the seed (FR-RGN-07–11, 33, FR-GEN-05, 06, 19), and the recovery once the provider
// answers again (§7 offline). As in `flow.ts`, the state stays in the feature's store
// and what differs is the host's.
import {
  evaluateInput,
  fromEvaluation,
  missingRequired,
  withRemembered,
  type Values,
} from './controls';
import { errorText, type UiError } from './errors';
import type { SpendState } from './flow';
import type { Latest } from './latest';
import type { EvaluatedControl, ModelControls } from './types';

/** The part of a store's state the model's functions own. */
export interface ModelState {
  projectId: string | null;
  provider: { configured: boolean; connectivity: string } | null;
  models: { id: string }[];
  modelsStale: boolean;
  modelsLoading: boolean;
  modelsError: UiError | null;
  modelId: string | null;
  caps: ModelControls | null;
  capsLoading: boolean;
  capsError: UiError | null;
  values: Values;
  /** The controls the DM set, by name. */
  touched: string[];
  evaluation: EvaluatedControl[] | null;
  notices: string[];
  prompt: string;
  seedMode: 'random' | 'pinned';
  seed: number | null;
}

/** Walk D5: while the provider is offline, or the model list or capabilities failed, a tab asks
 *  again this often (PRV's offline poll delay, FR-PRV-19), so it recovers on reconnect. */
export const PROVIDER_PROBE_MS = 10_000;

/** A remembered model (draft, restored job) that the list no longer offers (FR-RGN-11). */
export const MODEL_GONE = 'The saved model isn’t available; the first one is selected.';

/** Offline: PRV returned cached models (§7 *offline*), or the provider says so. */
export const isOffline = (s: Pick<ModelState, 'modelsStale' | 'provider'>): boolean =>
  s.modelsStale || s.provider?.connectivity === 'offline';

/** The tab can't work with the provider's current answers (walk D5). */
const needsProbe = (s: ModelState): boolean =>
  !!s.projectId &&
  s.provider?.configured !== false &&
  (isOffline(s) || !!s.modelsError || !!s.capsError || (!s.modelsLoading && !s.models.length));

/** The control values to keep as a model loads: saved ones, or read when its controls arrive. */
type Remembered = Values | null | (() => Values);

/** Required controls without a value, by name; the prompt is `prompt`. */
export const missing = (
  s: Pick<ModelState, 'caps' | 'evaluation' | 'values' | 'prompt'>,
): string[] => (s.caps ? missingRequired(s.caps, s.evaluation, s.values, s.prompt) : []);

/** The control values the DM set, to keep across a model change. */
export const touchedValues = (s: Pick<ModelState, 'values' | 'touched'>): Values =>
  Object.fromEntries(s.touched.map((n) => [n, s.values[n]]));

/** Why submit is disabled once the tab's own reasons are gone: a required control, then the
 *  estimate; null = enabled. */
export function estimateBlocker(s: ModelState & SpendState): string | null {
  const m = missing(s);
  if (m.length) return `Required: ${m.join(', ')}.`;
  if (s.estimate.status === 'error' && s.estimate.error)
    return errorText(s.estimate.error.code, s.estimate.error.message);
  if (s.estimate.status !== 'ready' || !s.estimate.result) return 'Waiting for the estimate…';
  if (s.submitting) return 'Submitting…';
  return null;
}

export interface ModelHost<S extends ModelState> {
  get(): S;
  set(patch: Partial<S>): void;
  latest: Latest;
  uiError(e: unknown): UiError;
  /** The spend flow's: a change may need a new estimate. */
  schedule(): void;
  /** A user edit is saved with the draft. */
  saveDraftSoon(): void;
  providerStatus(): Promise<NonNullable<S['provider']>>;
  /** A probe found the provider working again (the status chip follows). */
  recovered(): void;
  listModels(): Promise<{ models: S['models']; stale: boolean }>;
  getCapabilities(modelId: string): Promise<NonNullable<S['caps']>>;
  evaluateControls(
    modelId: string,
    values: Values,
  ): Promise<{ controls: NonNullable<S['evaluation']>; unknown: string[] }>;
  /** Fits the region or the size to the model; runs next to the first evaluation. */
  refit(): Promise<void>;
  /** What else goes when the model does (GEN: the size fit). */
  cleared?: Partial<S>;
  /** The wanted model is gone; the first one loads instead. */
  modelGone?(): void;
  /** What else changes, in the same step, as a model's controls arrive. May replace the
   *  `values` and `touched` in `restored`. */
  loaded(
    caps: NonNullable<S['caps']>,
    restored: Pick<ModelState, 'values' | 'touched'>,
    gone: boolean,
  ): Partial<S>;
}

export interface ModelFlow {
  refreshProvider(): Promise<void>;
  /** `provider:status-changed`: back online, a stale or missing list and a failed capability
   *  load reload at once. */
  providerChanged(): Promise<void>;
  /** The project was let go: no more probes. */
  stopProbe(): void;
  loadModels(remembered: Remembered): Promise<void>;
  selectModel(wanted: string, remembered: Remembered): Promise<void>;
  setValue(name: string, value: unknown): void;
  setSeedMode(mode: 'random' | 'pinned'): void;
  setSeed(seed: number | null): void;
}

export function createModelFlow<S extends ModelState>(host: ModelHost<S>): ModelFlow {
  const { latest } = host;
  // `Partial<S>` can't be checked against a literal while S is open; the fields are ModelState's.
  const set = (patch: Partial<ModelState>, more?: Partial<S>) =>
    host.set({ ...patch, ...more } as Partial<S>);

  let probeTimer: ReturnType<typeof setTimeout> | null = null;

  async function refreshProvider(): Promise<void> {
    try {
      set({ provider: await host.providerStatus() });
    } catch {
      // Unknown status: the estimate's errors say what is wrong.
    }
    host.schedule();
    probeSoon();
  }

  function probeSoon(): void {
    if (probeTimer || !needsProbe(host.get())) return;
    probeTimer = setTimeout(() => {
      probeTimer = null;
      void probe();
    }, PROVIDER_PROBE_MS);
  }

  /** Asks the provider again: models (then capabilities), and the status. A call that succeeds
   *  after offline makes the core emit `provider:status-changed`; the chip's balance is
   *  refreshed as well, since a cleared balance error changes no connectivity. */
  async function probe(): Promise<void> {
    const s = host.get();
    if (!needsProbe(s)) return;
    // A slow load still runs, maybe the first one with the draft's controls: never over it.
    if (s.modelsLoading || s.capsLoading) return probeSoon();
    await reloadModels();
    if (host.get().projectId !== s.projectId) return;
    await refreshProvider();
    if (!needsProbe(host.get())) host.recovered();
  }

  /** The controls the DM set stay, also one set while the reload runs. */
  const reloadModels = () => loadModels(() => touchedValues(host.get()));

  async function loadModels(remembered: Remembered): Promise<void> {
    // A late answer belongs to the project (and load) that asked: never into another one's tab,
    // where it would select a model with the wrong remembered controls (FR-GEN-19).
    const pid = host.get().projectId;
    const t = latest.next('models');
    const late = () => !latest.isCurrent('models', t) || host.get().projectId !== pid;
    set({ modelsLoading: true, modelsError: null });
    try {
      const { models, stale } = await host.listModels();
      if (late()) return;
      set({ models, modelsStale: stale, modelsLoading: false });
      // A saved model the list no longer offers falls back in `selectModel`.
      const id = (models.length ? host.get().modelId : null) ?? models[0]?.id ?? null;
      if (id) await selectModel(id, remembered);
      else set({ modelId: null, caps: null, evaluation: null }, host.cleared);
    } catch (e) {
      if (late()) return;
      set({ modelsLoading: false, modelsError: host.uiError(e) });
    }
    host.schedule();
    probeSoon();
  }

  async function selectModel(wanted: string, remembered: Remembered): Promise<void> {
    // A remembered model the list no longer offers (e.g. removed from the overlay) falls back to
    // the first offered model, with a notice (FR-RGN-11, FR-GEN-19).
    const { models } = host.get();
    const gone = models.length > 0 && !models.some((m) => m.id === wanted);
    const id = gone ? models[0]!.id : wanted;
    if (gone) host.modelGone?.();
    const t = latest.next('caps');
    set({ modelId: id, capsLoading: true, capsError: null, evaluation: null }, host.cleared);
    try {
      const caps = await host.getCapabilities(id);
      if (!latest.isCurrent('caps', t)) return;
      // The gone model's remembered values don't carry over to another model.
      const kept = typeof remembered === 'function' ? remembered() : remembered;
      const { values, touched } = withRemembered(caps, gone ? null : kept);
      const more = host.loaded(caps, { values, touched }, gone);
      set({ caps, capsLoading: false, values, touched }, more);
      await Promise.all([evaluate(), host.refit()]);
    } catch (e) {
      if (!latest.isCurrent('caps', t)) return;
      set({ caps: null, capsLoading: false, capsError: host.uiError(e) });
      host.schedule();
      probeSoon();
    }
  }

  async function evaluate(): Promise<void> {
    const s = host.get();
    if (!s.caps || !s.modelId) return;
    const t = latest.next('evaluate');
    try {
      const r = await host.evaluateControls(
        s.modelId,
        evaluateInput(s.caps, s.values, s.prompt, s.seedMode === 'pinned' ? s.seed : null),
      );
      const now = host.get();
      if (!latest.isCurrent('evaluate', t) || now.modelId !== s.modelId) return;
      // A rejected value resets to its default with a notice (FR-RGN-11, FR-GEN-19). The core
      // resets and evaluates again itself (FR-RGN-33); one call is enough.
      const { values, touched, notices } = fromEvaluation(s.caps, now.values, now.touched, r);
      set({
        evaluation: r.controls,
        values,
        touched,
        notices: notices.length ? [...now.notices, ...notices] : now.notices,
      });
    } catch (e) {
      if (!latest.isCurrent('evaluate', t)) return;
      set({ capsError: host.uiError(e) });
    }
    host.schedule();
  }

  return {
    refreshProvider,
    async providerChanged() {
      await refreshProvider();
      const s = host.get();
      if (s.provider?.connectivity !== 'offline' && needsProbe(s)) void reloadModels();
    },
    stopProbe() {
      if (probeTimer) clearTimeout(probeTimer);
      probeTimer = null;
    },
    loadModels,
    selectModel,

    setValue(name, value) {
      const s = host.get();
      set({
        values: { ...s.values, [name]: value },
        touched: s.touched.includes(name) ? s.touched : [...s.touched, name],
      });
      host.saveDraftSoon();
      host.schedule();
      void evaluate();
    },

    setSeedMode(mode) {
      const { seed } = host.get();
      set({ seedMode: mode, seed: mode === 'pinned' ? (seed ?? 0) : seed });
      host.saveDraftSoon();
    },

    setSeed(seed) {
      set({ seed });
      host.saveDraftSoon();
    },
  };
}
