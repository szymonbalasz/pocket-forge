// Pure rules of the presets in the window (FR-PRE-02, 05, 12, 15, 17).
import type {
  ExportFormat,
  Preset,
  PresetKind,
  PresetLabel,
  PresetList,
  PresetNotice,
  PresetResolved,
  PresetValues,
  PromptHelper,
} from '../../api';
import type { CreatureSize } from './exportSettings';

/** FR-PRE-19, in the Export panel's words. */
export const CREATURE_SIZES: readonly { value: CreatureSize; label: string }[] = [
  { value: 0.5, label: 'Tiny ½' },
  { value: 1, label: 'Small or Medium 1' },
  { value: 2, label: 'Large 2' },
  { value: 3, label: 'Huge 3' },
  { value: 4, label: 'Gargantuan 4' },
];

export const MAX_NAME_CHARS = 40;

/** The kind's presets; null = this section or project has none (Maps). */
export const presetKind = (kind: string): PresetKind | null =>
  kind === 'token' || kind === 'tokens'
    ? 'token'
    : kind === 'item' || kind === 'items'
      ? 'item'
      : null;

/** FR-PRE-15: the kind's last choice (null = No preset), or its first built-in. */
export function firstChoice(list: PresetList | null, kind: PresetKind): Preset | null {
  if (!list) return null;
  const last = list.last[kind];
  if (last === 'none') return null;
  const mine = list.presets.filter((p) => p.kind === kind);
  return mine.find((p) => p.id === last) ?? mine.find((p) => p.builtin) ?? null;
}

export type PresetGroup = keyof PresetValues;

/** FR-PRE-12: whether the labelled preset sets this group. A deleted preset's groups are no
 *  longer known, so any of them counts. */
export const setsGroup = (preset: Preset | null, group: PresetGroup): boolean =>
  !preset || preset.values[group] !== undefined;

/** The label as shown: a renamed preset's new name, a deleted one's stored name (FR-PRE-18). */
export const labelText = (label: PresetLabel, preset: Preset | null): string =>
  `${preset?.name ?? label.name}${label.changed ? ' · changed' : ''}`;

const count = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

function exportText(target: number | null | undefined, format: ExportFormat): string {
  const f = format.toUpperCase();
  if (target === undefined) return f;
  return target === null ? `full resolution ${f}` : `${target} px per square ${f}`;
}

/** What an apply set, in one line: "2 helpers · 1:1 · transparent · 140 px per square PNG". */
export function summaryText(values: PresetResolved['values'], model: string | null): string {
  const { prompt_helpers: helpers, size, controls, packs, export: ex } = values;
  return [
    model,
    helpers && count(helpers.length, 'helper'),
    size?.aspect,
    ...Object.values(controls ?? {}).map(String),
    packs?.length ? count(packs.length, 'pack') : null,
    ex?.format && exportText(ex.target_px_per_square, ex.format),
  ]
    .filter(Boolean)
    .join(' · ');
}

/** `gen_size_fit`'s own notices: the Size block shows them already (FR-GEN-08..10). */
const SIZE_NOTICES = ['model_limit', 'model_minimum', 'cells_not_square'];
export const rowNotices = (notices: readonly PresetNotice[]): PresetNotice[] =>
  notices.filter((n) => !SIZE_NOTICES.includes(n.code));

/** What the tab holds now, for Save as preset and Update (FR-PRE-17). */
export interface PresetSetup {
  /** The ticks; null = the defaults (FR-PRM-05). */
  helperIds: readonly string[] | null;
  shape: { aspect: string; long_side: number } | null;
  /** Null when the model has no such control, or it holds another value. */
  background: 'transparent' | 'opaque' | null;
  packs: readonly { pack_id: string; name: string }[];
  model: { id: string; name: string } | null;
}

/** The export settings a preset takes; null = they couldn't be read. */
export type SavedExport = { target_px_per_square: number | null; format: ExportFormat } | null;

/** FR-PRE-17: the setup as preset values. Ticks of a deleted, hidden or wrong-kind helper aren't
 *  sent, so they aren't saved either. */
export function valuesOf(
  kind: PresetKind,
  setup: PresetSetup,
  helpers: readonly PromptHelper[],
  ex: SavedExport,
  include: { packs: boolean; model: boolean },
): PresetValues {
  const ticked = helpers.filter(
    (h) =>
      !h.hidden &&
      h.kinds.includes(kind) &&
      (setup.helperIds ? setup.helperIds.includes(h.id) : h.default_on),
  );
  return {
    helpers: ticked.map(({ id, label }) => ({ id, label })),
    ...(setup.shape ? { shape: { ...setup.shape } } : {}),
    ...(setup.background ? { background: setup.background } : {}),
    ...(include.packs && setup.packs.length
      ? { packs: setup.packs.map((p) => ({ pack_id: p.pack_id, pack_name: p.name })) }
      : {}),
    ...(include.model && setup.model ? { model_id: setup.model.id } : {}),
    ...(ex
      ? {
          export: {
            ...(kind === 'token' ? { target_px_per_square: ex.target_px_per_square } : {}),
            format: ex.format,
          },
        }
      : {}),
  };
}

/** The save dialog's list of what will be saved. */
export function savedLines(v: PresetValues): { what: string; value: string }[] {
  return [
    { what: 'Helpers', value: v.helpers?.map((h) => h.label).join(', ') || 'none' },
    ...(v.shape
      ? [{ what: 'Shape', value: `${v.shape.aspect}, long side ${v.shape.long_side} px` }]
      : []),
    ...(v.background ? [{ what: 'Background', value: v.background }] : []),
    ...(v.export
      ? [{ what: 'Export', value: exportText(v.export.target_px_per_square, v.export.format) }]
      : []),
  ];
}

/** Texts for a failed `pre_*` command. */
export function presetError(e: unknown): string {
  const { code, message, field } = e as { code?: string; message?: string; field?: string };
  if (code === 'name_taken') return 'A preset with this name already exists.';
  if (code === 'too_many') return 'You have 40 presets of your own. Delete one first.';
  if (code === 'not_found') return 'This preset no longer exists.';
  if (code === 'invalid_input' && field === 'name')
    return `Enter a name of 1 to ${MAX_NAME_CHARS} characters.`;
  return message ?? String(e);
}
