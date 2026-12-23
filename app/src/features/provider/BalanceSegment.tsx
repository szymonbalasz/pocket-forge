// The balance, at the left end of the status bar (FR-PRV-42, provider spec §7). It follows the
// account while the window is visible. Clicking it opens the provider settings (the team id).
import { useEffect } from 'react';

import { balanceViewOf } from './chip';
import { providerStore, useProviderState } from './store';
import './provider.css';

export function BalanceSegment() {
  const { status, balance, lastBalance } = useProviderState();

  useEffect(() => providerStore.watchBalance(), []);

  const view = balanceViewOf(status, balance, lastBalance);
  if (!view) return null;
  return (
    <button
      type="button"
      className={`prv-balance prv-balance-${view.state}`}
      data-testid="prv-status-balance"
      data-state={view.state}
      title={view.title}
      onClick={() => providerStore.openSettings()}
    >
      {view.label}
    </button>
  );
}
