// Applying a preset to the New image tab (token-item-presets FR-PRE-05, 06, 11–16). The core works
// out the values (`pre_resolve`); this flow fits them to the tab on the side and then writes them,
// the label included, in one store update. Until then the tab is untouched, so a failure at any
// point applies nothing. The state stays in GEN's store, as with the spend and model flows.
import {
  api,
  ApiError,
  type Capabilities,
  type ExportSettingsInput,
  type Preset,
  type PresetLabel,
  type PresetNotice,
  type PresetResolved,
} from '../../api';
import {
  evaluateInput,
  fromEvaluation,
  stateOf,
  withRemembered,
  type Values,
} from '../../shared/spend/controls';
import { errorText, type UiError } from '../../shared/spend/errors';
import type { Latest } from '../../shared/spend/latest';
import { isOffline, touchedValues } from '../../shared/spend/models';
import {
  applyExportSettings,
  presets,
  rowNotices,
  setsGroup,
  type ExportSettingsPatch,
  type PresetGroup,
  type PresetSetup,
  type PresetStart,
} from '../presets';
import { referencesDraft, referencesForSend, reloadReferences } from '../references';
import type { GenState } from './store';

export interface PresetState {
  /** The last applied preset (FR-PRE-12); null = No preset. */
  preset: PresetLabel | null;
  /** The name of the preset being applied. */
  presetPending: string | null;
  /** What the last apply set, and the name of the model it picked. */
  presetValues: PresetResolved['values'] | null;
  presetModel: string | null;
  presetNotices: PresetNotice[];
  presetError: string | null;
}

export const NO_PRESET_STATE: PresetState = {
  preset: null,
  presetPending: null,
  presetValues: null,
  presetModel: null,
  presetNotices: [],
  presetError: null,
};

export interface PresetHost {
  get(): GenState;
  set(patch: Partial<GenState>): void;
  latest: Latest;
  uiError(e: unknown): UiError;
  /** What else changes as a model's controls arrive (the kind's defaults, the size limits). */
  onModel(
    caps: Capabilities,
    s: Pick<GenState, 'kind' | 'size'>,
    restored: { values: Values; touched: string[] },
  ): Pick<GenState, 'values' | 'touched' | 'size'>;
  /** The spend flow's: a change may need a new estimate. */
  schedule(): void;
  saveDraftSoon(): void;
}

/** What a model change resolves again (FR-PRE-13): shape, background and packs. */
const MODEL_NOTICES = [
  'ratio_changed',
  'background_unavailable',
  'pack_missing',
  'references_unavailable',
];

const backgroundOf = (caps: Capabilities | null) =>
  caps?.controls.find((c) => c.role === 'background');

const packIds = (packs: readonly { pack_id: string }[] | undefined): string =>
  (packs ?? []).map((p) => p.pack_id).join('\n');

/** Why no preset can be picked now (§7 states); null = one can. A running job is no reason. */
export function presetBlocker(s: GenState): string | null {
  if (s.readOnly) return 'The project is read-only.';
  if (s.capsLoading || s.modelsLoading) return 'Loading the model…';
  if (s.caps) return null;
  return isOffline(s) || s.modelsError || s.capsError
    ? 'A preset needs a model, and none could be loaded.'
    : 'Pick a model first.';
}

/** What the tab holds now, for Save as preset and Update (FR-PRE-17). */
export function presetSetup(s: GenState): PresetSetup {
  const bg = backgroundOf(s.caps);
  const value = bg && (stateOf(s.evaluation, bg.name)?.visible ?? true) ? s.values[bg.name] : null;
  return {
    helperIds: s.promptHelpers,
    shape: s.size.mode === 'ratio' ? { aspect: s.size.aspect, long_side: s.size.long_side } : null,
    background: value === 'transparent' || value === 'opaque' ? value : null,
    packs: referencesDraft('gen').references?.packs ?? [],
    model: s.modelId
      ? { id: s.modelId, name: s.models.find((m) => m.id === s.modelId)?.name ?? s.modelId }
      : null,
  };
}

export function createPresetFlow(host: PresetHost) {
  const { get, set, latest } = host;
  /** What the project just made starts with, until its model is loaded (FR-PRE-15). */
  let start: { projectId: string; with: PresetStart } | null = null;
  /** The apply under way. */
  let applying: { preset: { id: string; name: string }; size: PresetStart['creatureSize'] } | null =
    null;
  /** The user picked another model: resolve again once it is loaded (FR-PRE-13). */
  let follow = false;
  /** That change's background control: the row says what became of it, so the controls don't. */
  let quiet: string | null = null;
  /** The picked packs and export settings as last seen, to tell the user's edits of them. */
  let packsSeen = '';
  let exportSeen: { target: number | null; format: string | null } | null = null;

  const labelled = (): Preset | null => {
    const { preset } = get();
    return preset && presets.find(preset.id);
  };

  const why = (e: unknown): string => {
    const err = host.uiError(e);
    const text =
      err.code === 'not_found' ? 'It no longer exists' : errorText(err.code, err.message);
    return /[.!?]$/.test(text) ? text : `${text}.`;
  };

  /** The tab's own part of the values, worked out for the resolved model without touching the
   *  tab: controls, their evaluation, the size and its fit. */
  async function workOut(
    from: GenState,
    id: string,
    r: PresetResolved,
  ): Promise<Partial<GenState>> {
    const sameModel = r.model_id === from.modelId;
    const caps =
      sameModel && from.caps && !from.capsLoading
        ? from.caps
        : await api.provider.getCapabilities(r.model_id, 'generate');
    const keep = touchedValues(from);
    // The row says so when the new model has no background to set (FR-PRE-09).
    const bg = backgroundOf(from.caps);
    if (bg && presets.find(id)?.values.background && !caps.controls.some((c) => c.name === bg.name))
      delete keep[bg.name];
    const next = host.onModel(
      caps,
      { kind: from.kind, size: r.values.size ?? from.size },
      withRemembered(caps, { ...keep, ...r.values.controls }),
    );
    const [evaluation, fit] = await Promise.all([
      api.gen.evaluateControls(
        r.model_id,
        evaluateInput(
          caps,
          next.values,
          from.prompt,
          from.seedMode === 'pinned' ? from.seed : null,
        ),
      ),
      api.gen.sizeFit(r.model_id, from.kind, next.size),
    ]);
    const { values, touched, notices } = fromEvaluation(
      caps,
      next.values,
      next.touched,
      evaluation,
    );
    return {
      modelId: r.model_id,
      caps,
      capsLoading: false,
      capsError: null,
      evaluation: evaluation.controls,
      values,
      touched,
      size: next.size,
      fit,
      fitError: null,
      notices: sameModel ? [...from.notices, ...notices] : notices,
    };
  }

  /** The user (or a load) changed what `workOut` started from. */
  const moved = (from: GenState): boolean => {
    const s = get();
    return (
      s.modelId !== from.modelId ||
      s.values !== from.values ||
      s.touched !== from.touched ||
      s.size !== from.size
    );
  };

  /** The one store update. Loads still under way are about the values before. */
  function write(patch: Partial<GenState>): void {
    for (const k of ['caps', 'evaluate', 'fit']) latest.next(k);
    follow = false;
    quiet = null;
    set(patch);
  }

  /** FR-PRE-10: the preset's packs instead of the picked ones. The project's own references and
   *  the ticks of a pack that stays are kept; REF ticks the new images (FR-REF-17). */
  function setPacks(packs: { pack_id: string; name: string }[]): void {
    packsSeen = packIds(packs);
    const now = referencesForSend('gen');
    if (packIds(now?.packs) === packsSeen) return;
    const items = (now?.items ?? []).filter(
      (i) =>
        !i.key.startsWith('pack:') || packs.some((p) => i.key.startsWith(`pack:${p.pack_id}:`)),
    );
    reloadReferences({ packs, items }, 'gen');
  }

  /** `size`: the creature size chosen for a new project; it wins over FR-PRE-22's 1. */
  async function apply(
    preset: { id: string; name: string },
    size: PresetStart['creatureSize'] = null,
  ): Promise<void> {
    start = null;
    const { projectId, readOnly } = get();
    if (!projectId || readOnly) return;
    // The last pick wins; closing the project drops the token too (R85, R86).
    const t = latest.next('preset');
    const late = () => !latest.isCurrent('preset', t);
    applying = { preset, size };
    set({ presetPending: preset.name, presetError: null });
    try {
      for (;;) {
        const from = get();
        if (!from.modelId) throw new ApiError({ code: 'no_model', message: 'No model is picked.' });
        const r = await api.presets.resolve(preset.id, from.modelId, projectId);
        if (late()) return;
        const next = await workOut(from, preset.id, r);
        if (late()) return;
        if (moved(from)) continue;
        // Before the tab, so that a refusal applies nothing.
        const patch = { ...r.values.export, ...(size === null ? {} : { creature_size: size }) };
        if (Object.keys(patch).length)
          await applyExportSettings(projectId, patch as ExportSettingsPatch);
        if (late()) return;
        if (moved(from)) continue;
        applying = null;
        const own = presets.find(preset.id)?.values.model_id;
        write({
          ...next,
          ...(r.values.prompt_helpers
            ? { promptHelpers: r.values.prompt_helpers, promptRetry: null }
            : {}),
          info: null,
          preset: { ...preset, changed: false },
          presetPending: null,
          presetValues: r.values,
          presetModel:
            own === r.model_id ? (from.models.find((m) => m.id === own)?.name ?? own) : null,
          presetNotices: rowNotices(r.notices).filter(
            (n) => size === null || n.code !== 'creature_size_set',
          ),
        });
        if (r.values.packs) setPacks(r.values.packs);
        host.saveDraftSoon();
        host.schedule();
        return;
      }
    } catch (e) {
      if (!late()) notApplied(why(e));
    }
  }

  /** The apply under way ends with nothing applied. */
  function notApplied(reason: string): void {
    if (!applying) return;
    const { preset, size } = applying;
    applying = null;
    latest.next('preset');
    set({
      presetPending: null,
      presetError: `“${preset.name}” ${size === null ? 'wasn’t' : 'and the creature size weren’t'} applied. ${reason}`,
    });
  }

  /** FR-PRE-13: the unchanged preset's shape, background and notices for the model just picked. */
  async function followModel(): Promise<void> {
    const { preset: label, projectId, readOnly, presetPending } = get();
    if (!label || label.changed || !projectId || readOnly || presetPending) return;
    const t = latest.next('preset');
    const late = () => {
      const now = get().preset;
      return !latest.isCurrent('preset', t) || now?.id !== label.id || now.changed;
    };
    try {
      for (;;) {
        const from = get();
        const r = await api.presets.resolve(label.id, from.modelId!, projectId);
        if (late()) return;
        const { size, controls } = r.values;
        const only = { ...r, model_id: from.modelId!, values: { size, controls } };
        const next = await workOut(from, label.id, only);
        if (late()) return;
        if (moved(from)) continue;
        const s = get();
        write({
          ...next,
          presetError: null,
          presetValues: s.presetValues && { ...s.presetValues, size, controls },
          presetNotices: [
            ...s.presetNotices.filter((n) => !MODEL_NOTICES.includes(n.code)),
            ...r.notices.filter((n) => MODEL_NOTICES.includes(n.code)),
          ],
        });
        host.saveDraftSoon();
        host.schedule();
        return;
      }
    } catch (e) {
      // A deleted preset: the project keeps its values and its label (FR-PRE-18).
      if (late() || host.uiError(e).code === 'not_found') return;
      set({ presetError: `“${label.name}” wasn’t fitted to this model. ${why(e)}` });
    }
  }

  async function setCreatureSize(projectId: string, size: number): Promise<void> {
    try {
      await applyExportSettings(projectId, { creature_size: size } as ExportSettingsPatch);
      if (get().projectId === projectId) host.saveDraftSoon();
    } catch (e) {
      if (get().projectId === projectId)
        set({ presetError: `The creature size wasn’t set. ${why(e)}` });
    }
  }

  /** FR-PRE-12: the user edited something of this group. */
  function edited(group: PresetGroup): void {
    const { preset } = get();
    if (!preset || preset.changed || !setsGroup(presets.find(preset.id), group)) return;
    set({ preset: { ...preset, changed: true } });
  }

  return {
    apply,
    edited,

    /** FR-PRE-16: "No preset" clears the label and changes nothing else. */
    clear(): void {
      start = null;
      applying = null;
      latest.next('preset');
      set(NO_PRESET_STATE);
      host.saveDraftSoon();
    },

    /** FR-PRE-14: Retry fills the tab from the job: no preset is under way or labelled. */
    retried(): PresetState {
      start = null;
      follow = false;
      applying = null;
      latest.next('preset');
      return NO_PRESET_STATE;
    },

    /** FR-PRE-15: the project just opened starts with this once its model is loaded. */
    startWith(projectId: string, what: PresetStart): void {
      if (!what.preset && what.creatureSize === null) return;
      start = { projectId, with: what };
      if (get().projectId === projectId) set({ presetPending: what.preset?.name ?? null });
      this.ready();
    },

    /** The project opened: its label, and what the start or the user's edits compare with. */
    opened(projectId: string, label: PresetLabel | null, packs: { pack_id: string }[]) {
      packsSeen = packIds(packs);
      if (label && !label.changed)
        api.export.getSettings().then(
          (s) => {
            if (get().projectId === projectId)
              exportSeen ??= { target: s.target_px_per_square, format: s.format ?? null };
          },
          () => undefined,
        );
      return start?.projectId === projectId ? (start.with.preset?.name ?? null) : null;
    },

    closed(): void {
      applying = null;
      if (start?.projectId === get().projectId) start = null;
      follow = false;
      quiet = null;
      packsSeen = '';
      exportSeen = null;
    },

    /** Called whenever the tab settled: a waiting start or model change goes ahead once the
     *  model's controls are in. */
    ready(): void {
      const s = get();
      if (!s.projectId || !s.caps || s.capsLoading || !s.evaluation) return;
      if (start?.projectId === s.projectId) {
        const { preset, creatureSize } = start.with;
        start = null;
        if (preset) void apply(preset, creatureSize);
        else if (creatureSize !== null) void setCreatureSize(s.projectId, creatureSize);
      } else if (follow) {
        follow = false;
        void followModel();
      }
    },

    /** The user picks another model (FR-PRE-12, 13). */
    modelPicked(): void {
      const { preset, presetPending, caps } = get();
      follow = false;
      quiet = null;
      // The later choice wins; a preset without a model starts over with the picked one.
      if (applying && presets.find(applying.preset.id)?.values.model_id)
        return notApplied('You picked another model.');
      if (presetPending) return;
      if (!preset || preset.changed) return;
      const known = labelled();
      if (known?.values.model_id) return edited('model_id');
      follow = true;
      quiet = known?.values.background ? (backgroundOf(caps)?.name ?? null) : null;
    },

    /** The new model's controls arrive: a background it can't take goes without a word here. */
    withoutQuiet<T extends { values: Values; touched: string[] }>(caps: Capabilities, r: T): T {
      const name = quiet;
      quiet = null;
      if (!name || !r.touched.includes(name)) return r;
      const c = caps.controls.find((x) => x.name === name);
      if (c && (!c.allowed.length || c.allowed.includes(r.values[name]))) return r;
      const values = { ...r.values };
      if (c) values[name] = c.default ?? null;
      else delete values[name];
      return { ...r, values, touched: r.touched.filter((n) => n !== name) };
    },

    /** The References block changed; ticks and roles aren't a preset's (FR-PRE-02). */
    referencesChanged(byUser: boolean): void {
      const now = packIds(referencesDraft('gen').references?.packs);
      if (now === packsSeen) return;
      packsSeen = now;
      if (byUser) edited('packs');
    },

    /** The Export panel's settings changed (FR-PRE-12): only the target and the format are a
     *  preset's. */
    exportChanged(projectId: string, s: ExportSettingsInput, by: 'user' | 'apply'): void {
      if (projectId !== get().projectId) return;
      const now = { target: s.target_px_per_square ?? null, format: s.format };
      const known = labelled();
      const ex = known?.values.export;
      const before =
        exportSeen ?? (ex ? { target: ex.target_px_per_square ?? null, format: ex.format } : null);
      exportSeen = now;
      if (by !== 'user' || !before) return;
      // An item preset sets no target.
      const target =
        now.target !== before.target && (!known || ex?.target_px_per_square !== undefined);
      if (!target && now.format === before.format) return;
      const was = get().preset;
      edited('export');
      if (get().preset !== was) host.saveDraftSoon();
    },

    /** The labelled preset now holds this setup (Update), or has a new name (FR-PRE-18). */
    saved(preset: Preset, how: 'update' | 'rename'): void {
      const { preset: label, readOnly } = get();
      if (readOnly || label?.id !== preset.id) return;
      set({
        preset: { id: preset.id, name: preset.name, changed: how === 'rename' && label.changed },
        ...(how === 'update' ? { presetValues: null, presetNotices: [], presetError: null } : {}),
      });
      host.saveDraftSoon();
    },
  };
}
