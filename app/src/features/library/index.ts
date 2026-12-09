import type { Feature } from '../../shared/feature';
import { registerSettingsSection } from '../../shared/settings';
import { DeleteProjectDialog } from './DeleteProjectDialog';
import { Home } from './Home';
import { LibrarySettings } from './LibrarySettings';
import { Rail } from './Rail';

// PRJ: the section rail and the home grid (asset-project §7, #45). The home grid fills the
// canvas slot while no project is open; the editor fills it while one is.
// The delete confirmation, shared with the left panel (FR-PRJ-57).
export { DeleteProjectDialog };

export const libraryFeature: Feature = {
  id: 'library',
  prefix: 'prj',
  slots: { rail: Rail, canvas: Home },
};

// FR-PRJ-66: Settings → Library folder (Change… after first run, not only when unavailable).
registerSettingsSection({
  id: 'library-folder',
  title: 'Library folder',
  Component: LibrarySettings,
});
