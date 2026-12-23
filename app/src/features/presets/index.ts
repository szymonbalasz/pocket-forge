import type { Feature } from '../../shared/feature';

// PRE (token-item-presets §7): the preset row and the new-project fields, which GEN renders in its
// tab and its Generate new… dialog. GEN's store does the applying (FR-PRE-05, 06).
export { PresetRow, type PresetRowProps } from './PresetRow';
export { INITIAL_START, PresetStartFields, startOf, type PresetStart } from './StartFields';
export { loadPresets, presets } from './store';
export {
  presetError,
  presetKind,
  rowNotices,
  setsGroup,
  summaryText,
  type PresetGroup,
  type PresetSetup,
} from './logic';
export {
  applyExportSettings,
  onExportSettings,
  type CreatureSize,
  type ExportSettingsPatch,
} from './exportSettings';

export const presetsFeature: Feature = {
  id: 'presets',
  prefix: 'pre',
  slots: {},
};
