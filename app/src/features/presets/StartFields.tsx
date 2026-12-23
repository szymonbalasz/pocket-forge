// FR-PRE-15: the preset and, on Tokens, the creature size in the Generate new… dialog. GEN's
// dialog renders them and holds the choice; `startOf` turns it into what the project starts with.
import type { PresetKind } from '../../api';
import type { CreatureSize } from './exportSettings';
import { CREATURE_SIZES, firstChoice, presetError } from './logic';
import { NO_PRESET, PickList } from './PickList';
import { loadPresets, presets, usePresets } from './store';
import './presets.css';

export interface StartChoice {
  /** null = No preset; undefined = not picked: the last choice counts. */
  presetId?: string | null;
  /** Tokens only. */
  creatureSize: CreatureSize;
}

export const INITIAL_START: StartChoice = { creatureSize: 1 };

/** What a new project starts with. */
export interface PresetStart {
  preset: { id: string; name: string } | null;
  /** Null on Items. */
  creatureSize: CreatureSize | null;
  /** False when the presets couldn't be read: "No preset" is nobody's choice then. */
  chosen: boolean;
}

export async function startOf(kind: PresetKind, choice: StartChoice): Promise<PresetStart> {
  await loadPresets();
  const { list } = presets.get();
  const { presetId } = choice;
  const preset =
    presetId === undefined ? firstChoice(list, kind) : presetId ? presets.find(presetId) : null;
  return {
    preset: preset && { id: preset.id, name: preset.name },
    creatureSize: kind === 'token' ? choice.creatureSize : null,
    chosen: !!list,
  };
}

export function PresetStartFields(props: {
  kind: PresetKind;
  value: StartChoice;
  onChange(value: StartChoice): void;
}) {
  const { kind, value, onChange } = props;
  const { list, error } = usePresets();
  const mine = (list?.presets ?? []).filter((p) => p.kind === kind);
  const picked = value.presetId === undefined ? firstChoice(list, kind)?.id : value.presetId;
  return (
    <>
      <div className="gen-field">
        <label className="muted small" htmlFor="pre-new-select">
          Preset
        </label>
        <PickList
          id="pre-new-select"
          testId="pre-new-select"
          label="Preset"
          value={picked ?? NO_PRESET.value}
          options={[NO_PRESET, ...mine.map((p) => ({ value: p.id, label: p.name }))]}
          disabled={!list}
          onPick={(v) => onChange({ ...value, presetId: v === NO_PRESET.value ? null : v })}
        />
        {!list && error && (
          <p className="error small" data-testid="pre-new-error">
            The presets couldn&apos;t be read: {presetError(error)}
          </p>
        )}
      </div>
      {kind === 'token' && (
        <div className="gen-field">
          <label className="muted small" htmlFor="pre-new-size">
            Creature size (squares a side)
          </label>
          <PickList
            id="pre-new-size"
            testId="pre-new-size"
            label="Creature size"
            value={String(value.creatureSize)}
            options={CREATURE_SIZES.map((s) => ({ value: String(s.value), label: s.label }))}
            onPick={(v) => onChange({ ...value, creatureSize: Number(v) as CreatureSize })}
          />
        </div>
      )}
    </>
  );
}
