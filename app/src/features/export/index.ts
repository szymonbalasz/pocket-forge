import type { Feature } from '../../shared/feature';
import { ExportPanel, ExportStatus } from './ExportPanel';

export const exportFeature: Feature = {
  id: 'export',
  prefix: 'exp',
  // Right panel, under Generate (RGN registers first, ui-guidelines § Layout).
  slots: { right: ExportPanel },
  // After the project's save state (50), before the provider chip (90).
  status: [{ id: 'progress', priority: 60, drop: 1, Component: ExportStatus }],
};

// #63: the image menus other features place, and the menu exports' store (tests).
export { CanvasMenu, FileMenu, PackImageMenu, revealEntry } from './Menus';
export { menuExport } from './menu';
// #79: the one way in for other features that set export settings (presets).
export {
  applyExportSettings,
  onExportSettings,
  type ExportSettingsListener,
  type ExportSettingsPatch,
} from './store';
