// FR-UPD-05: the status-bar segment `upd-status-available` ("Update available", opens Settings),
// and FR-UPD-07: the progress modal `upd-progress` that covers the window while the update
// downloads and installs. The modal has no Cancel: quitting abandons the download (FR-UPD-09).
import { useEffect } from 'react';
import { Dialog } from 'radix-ui';

import { requestSettings } from '../../shared/settings';
import { progressText, updateStore, useUpdateState } from './store';
import './upd.css';

export function UpdateStatus() {
  useEffect(() => updateStore.start(), []);
  const s = useUpdateState();
  return (
    <>
      {s.phase === 'available' && (
        <button
          type="button"
          className="link small upd-status-available"
          data-testid="upd-status-available"
          onClick={requestSettings}
        >
          Update available
        </button>
      )}
      <Dialog.Root open={s.phase === 'updating'}>
        <Dialog.Portal>
          <Dialog.Overlay className="upd-overlay" />
          <Dialog.Content
            className="upd-progress"
            data-testid="upd-progress"
            aria-describedby={undefined}
            onEscapeKeyDown={(e) => e.preventDefault()}
            onPointerDownOutside={(e) => e.preventDefault()}
            onInteractOutside={(e) => e.preventDefault()}
          >
            <Dialog.Title className="prv-title" data-testid="upd-progress-text">
              {progressText(s)}
            </Dialog.Title>
            <progress
              className="upd-progress-bar"
              max={s.progress?.total ?? undefined}
              value={s.progress?.total ? s.progress.downloaded : undefined}
            />
            <p className="prv-meta small">The app restarts when the update is installed.</p>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </>
  );
}
