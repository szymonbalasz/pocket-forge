// The model and its controls in a generate tab, once for Region edit (RGN) and New image (GEN):
// the model list, picking a model, the core's evaluation of the control values and the seed
// (FR-RGN-07–11, 33, FR-GEN-05, 06, 19). As in `flow.ts`, the state stays in the feature's store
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

/** A remembered model (draft, restored job) that the list no longer offers (FR-RGN-11). */
export const MODEL_GONE = 'The saved model isn’t available; the first one is selected.';

/** Offline: PRV returned cached models (§7 *offline*), or the provider says so. */
export const isOffline = (s: Pick<ModelState, 'modelsStale' | 'provider'>): boolean =>
  s.modelsStale || s.provider?.connectivity === 'offline';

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
  listModels(): Promise<{ models: S['models']; stale: boolean }>;
  getCapabilities(modelId: string): Promise<NonNullable<S['caps']>>;
  evaluateControls(
    modelId: string,
    values: Values,
  ): Promise<{ controls: NonNullable<S['evaluation']>; unknown: string[] }>;
  /** Fits the region or the size to the model; runs next to the first evaluation. */
  refit(): Promise<void>;
  /** The list was loaded, or failed. */
  listSettled(): void;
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
  /** The capabilities couldn't be read. */
  capsFailed?(): void;
}

export interface ModelFlow {
  loadModels(remembered: Values | null): Promise<void>;
  selectModel(wanted: string, remembered: Values | null): Promise<void>;
  setValue(name: string, value: unknown): void;
  setSeedMode(mode: 'random' | 'pinned'): void;
  setSeed(seed: number | null): void;
}

export function createModelFlow<S extends ModelState>(host: ModelHost<S>): ModelFlow {
  const { latest } = host;
  // `Partial<S>` can't be checked against a literal while S is open; the fields are ModelState's.
  const set = (patch: Partial<ModelState>, more?: Partial<S>) =>
    host.set({ ...patch, ...more } as Partial<S>);

  async function loadModels(remembered: Values | null): Promise<void> {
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
    host.listSettled();
  }

  async function selectModel(wanted: string, remembered: Values | null): Promise<void> {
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
      const { values, touched } = withRemembered(caps, gone ? null : remembered);
      const more = host.loaded(caps, { values, touched }, gone);
      set({ caps, capsLoading: false, values, touched }, more);
      await Promise.all([evaluate(), host.refit()]);
    } catch (e) {
      if (!latest.isCurrent('caps', t)) return;
      set({ caps: null, capsLoading: false, capsError: host.uiError(e) });
      host.schedule();
      host.capsFailed?.();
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
