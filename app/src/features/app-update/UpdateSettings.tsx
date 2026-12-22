// Settings → App (FR-UPD-03, 04, 06, 07, 09): the version, Check for updates, Install & restart
// (disabled while a job is mid-submit) and errors with Retry. Builds that don't update show the
// version only. Below the row, in every build: the diagnostics (FR-UPD-30, 31).
import { useEffect, useSyncExternalStore } from 'react';

import { jobRequested, subscribeJobRequested } from '../../shared/jobsRequested';
import { Diagnostics } from './Diagnostics';
import { errorText, updateStore, useUpdateState, versionLabel } from './store';
import './upd.css';

/** FR-UPD-09: why Install & restart waits. */
export const WAIT_FOR_SUBMIT = 'Wait until the job is submitted.';

export function UpdateSettings() {
  useEffect(() => updateStore.start(), []);
  const s = useUpdateState();
  const requested = useSyncExternalStore(subscribeJobRequested, jobRequested, jobRequested);

  return (
    <>
      <div className="upd-row" data-testid="upd-row" data-phase={s.phase}>
        <p className="prv-meta" data-testid="upd-row-version">
          {versionLabel(s.info)}
        </p>
        {s.phase === 'idle' && (
          <div className="prv-actions">
            <button
              type="button"
              data-testid="upd-row-check"
              onClick={() => void updateStore.check()}
            >
              Check for updates
            </button>
          </div>
        )}
        {s.phase === 'checking' && (
          <p className="prv-meta" data-testid="upd-row-checking">
            Checking…
          </p>
        )}
        {s.phase === 'up_to_date' && (
          <div className="prv-actions upd-line">
            <span className="prv-meta" data-testid="upd-row-up-to-date">
              Up to date
            </span>
            <button
              type="button"
              data-testid="upd-row-check"
              onClick={() => void updateStore.check()}
            >
              Check again
            </button>
          </div>
        )}
        {(s.phase === 'available' || s.phase === 'updating') && s.found && (
          <>
            <p className="prv-meta" data-testid="upd-row-available">
              Update available {s.found.current} → {s.found.version}
            </p>
            <div className="prv-actions">
              <button
                type="button"
                className="primary"
                data-testid="upd-row-install"
                disabled={requested || s.phase === 'updating'}
                title={requested ? WAIT_FOR_SUBMIT : undefined}
                aria-description={requested ? WAIT_FOR_SUBMIT : undefined}
                onClick={() => void updateStore.install()}
              >
                Install &amp; restart
              </button>
            </div>
            <p className="prv-meta small" data-testid="upd-row-hint">
              Running jobs pause and resume when you open their project again.
            </p>
          </>
        )}
        {s.phase === 'error' && s.error && (
          <div className="upd-error" role="alert">
            <p className="error small" data-testid="upd-row-error" data-code={s.error.code}>
              {errorText(s.error)}
            </p>
            <div className="prv-actions">
              <button
                type="button"
                data-testid="upd-row-retry"
                onClick={() => void updateStore.retry()}
              >
                Retry
              </button>
            </div>
          </div>
        )}
      </div>
      <Diagnostics />
    </>
  );
}
