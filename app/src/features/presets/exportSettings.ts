// The one way into the export settings (token-item-presets brief): the Export panel owns them, so
// a preset never calls `export_set_settings` itself.
//
// STUB until `build/creature-size` lands: `features/export/index.ts` will export the same two
// functions, and this file then only passes them on. It changes nothing but tells its listeners.
import type { ExportFormat, ExportSettingsInput } from '../../api';

/** FR-PRE-19: squares a side. */
export type CreatureSize = 0.5 | 1 | 2 | 3 | 4;

export type ExportSettingsPatch = {
  creature_size?: CreatureSize | null;
  target_px_per_square?: number | null;
  format?: ExportFormat;
};

type Listener = (projectId: string, settings: ExportSettingsInput, by: 'user' | 'apply') => void;
const listeners = new Set<Listener>();

export async function applyExportSettings(
  projectId: string,
  patch: ExportSettingsPatch,
): Promise<void> {
  const settings = {
    grid: { mode: 'px' },
    target_px_per_square: null,
    format: 'png',
    ...patch,
  } as ExportSettingsInput;
  for (const l of listeners) l(projectId, settings, 'apply');
}

export function onExportSettings(listener: Listener): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
