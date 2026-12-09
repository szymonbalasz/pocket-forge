// Settings → Library folder (FR-PRJ-66): the current root and Change…, which leaves Settings,
// closes an open project and shows the "Choose your library folder" screen (FR-PRJ-01).
import { libraryStore, useLibraryState } from './store';

export function LibrarySettings() {
  const { config } = useLibraryState();
  const root = config?.roots[0]?.path ?? null;
  const overridden = config?.overridden ?? false;
  return (
    <div className="rgn-settings prj-settings-library">
      <p className="prv-meta" data-testid="prj-settings-library-path">
        {root ?? 'No library folder chosen yet.'}
      </p>
      {overridden ? (
        <p className="prv-meta" data-testid="prj-settings-library-overridden">
          Set by PF_LIBRARY_DIR for this run, so it can’t be changed here.
        </p>
      ) : (
        <p className="prv-meta">Projects in the old folder stay there; nothing is moved.</p>
      )}
      <div className="prv-actions">
        <button
          type="button"
          data-testid="prj-settings-library-change"
          disabled={!config || overridden}
          onClick={() => void libraryStore.changeRoot()}
        >
          Change…
        </button>
      </div>
    </div>
  );
}
