import type { Feature } from '../../shared/feature';
import { registerSettingsSection } from '../../shared/settings';
import { UpdateSettings } from './UpdateSettings';
import { UpdateStatus } from './UpdateStatus';

// App updates (app-updates spec, ADR 0006): the Settings section App, the status-bar segment
// and the progress modal. Updates run only in release builds on macOS (FR-UPD-02).
export const appUpdateFeature: Feature = {
  id: 'app-update',
  prefix: 'upd',
  slots: {},
  // §7: low priority, and the first segment to drop when the bar is too narrow.
  status: [{ id: 'available', priority: 80, drop: 0, Component: UpdateStatus }],
};

registerSettingsSection({ id: 'upd-app', title: 'App', Component: UpdateSettings });
