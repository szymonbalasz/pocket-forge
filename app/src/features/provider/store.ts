// Provider status for the chip and the settings view. No domain logic: every change is a core
// command; the store keeps the results and refreshes on `provider:status-changed`. The balance is
// also read again on its own, so it follows the account (FR-PRV-42).
import { useSyncExternalStore } from 'react';

import { api, hasCore, onEvent, type Balance, type ProviderStatus, type Spend } from '../../api';
import { onSettingsCloseRequested, onSettingsRequested } from '../../shared/settings';

/** How often a visible window reads the balance again (FR-PRV-42). */
export const BALANCE_POLL_MS = 60_000;
/** Coming back to the window reads it at once, unless it was read this recently. */
export const BALANCE_FOCUS_MS = 5_000;
/** One job step can send several spend events: they become one read. */
export const BALANCE_SETTLE_MS = 1_000;

export type KnownBalance = Extract<Balance, { kind: 'known' }>;

export interface ProviderState {
  status: ProviderStatus | null;
  balance: Balance | null;
  /** The last balance the provider reported for this account; shown while a read fails. */
  lastBalance: KnownBalance | null;
  /** Session spend and cap, shown on the real-provider badge (scenario mode only). */
  spend: Spend | null;
  settingsOpen: boolean;
}

let state: ProviderState = {
  status: null,
  balance: null,
  lastBalance: null,
  spend: null,
  settingsOpen: false,
};
const listeners = new Set<() => void>();
let listening = false;
/** Bumped by every `refresh` (FR-PRV-22). */
let refreshSeq = 0;
/** Bumped by every balance read, so the newest one wins whoever asked. */
let balanceSeq = 0;
let balanceReadAt = 0;
let balanceBusy = false;
let balanceAgain = false;
let settleTimer: ReturnType<typeof setTimeout> | undefined;

function set(patch: Partial<ProviderState>): void {
  state = { ...state, ...patch };
  for (const l of listeners) l();
}

async function readBalance(): Promise<void> {
  const seq = ++balanceSeq;
  balanceReadAt = Date.now();
  const balance = await api.provider.balance();
  if (seq !== balanceSeq) return;
  set({ balance, lastBalance: balance.kind === 'known' ? balance : state.lastBalance });
}

/** Only the real provider's balance changes by itself; a refused key isn't asked again. */
function balanceIsLive(): boolean {
  const s = state.status;
  return s?.mode === 'scenario' && s.configured && s.connectivity !== 'auth_error';
}

export const providerStore = {
  get: (): ProviderState => state,
  subscribe(listener: () => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },

  /** Reloads the status and the balance. Balance never fails (it becomes `unknown`). */
  async refresh(): Promise<void> {
    if (!hasCore()) return;
    // The newest refresh wins: a late status or balance (a slow network call for the previous
    // key) never replaces a newer one.
    const seq = ++refreshSeq;
    try {
      const status = await api.provider.status();
      if (seq !== refreshSeq) return;
      set({ status });
      if (status.configured) await readBalance();
      else {
        balanceSeq += 1; // a read still running is about the removed key
        set({ balance: null });
      }
      if (seq !== refreshSeq) return;
    } catch {
      // The chip keeps its last state; the next status change retries.
    }
    if (state.status?.mode === 'scenario') await providerStore.refreshSpend();
  },

  /** FR-PRV-42: reads only the balance again. One read at a time (offline retries take seconds);
   *  asking during one reads once more after it, since it may predate the charge. */
  async refreshBalance(): Promise<void> {
    if (!hasCore() || !balanceIsLive()) return;
    if (balanceBusy) {
      balanceAgain = true;
      return;
    }
    balanceBusy = true;
    try {
      do {
        balanceAgain = false;
        await readBalance();
      } while (balanceAgain && balanceIsLive());
    } catch {
      // The segment keeps its last balance; the next read retries.
    } finally {
      balanceBusy = false;
    }
  },

  /** FR-PRV-42: keeps the balance fresh while the window is visible. Returns the stop function. */
  watchBalance(): () => void {
    const poll = () => {
      if (document.visibilityState === 'visible') void providerStore.refreshBalance();
    };
    const back = () => {
      if (Date.now() - balanceReadAt >= BALANCE_FOCUS_MS) poll();
    };
    const timer = setInterval(poll, BALANCE_POLL_MS);
    window.addEventListener('focus', back);
    document.addEventListener('visibilitychange', back);
    return () => {
      clearInterval(timer);
      clearTimeout(settleTimer);
      window.removeEventListener('focus', back);
      document.removeEventListener('visibilitychange', back);
    };
  },

  /** The key or the team changed: the last balance belongs to another account. */
  forgetBalance(): void {
    balanceSeq += 1;
    set({ balance: null, lastBalance: null });
  },

  /** Reloads the session spend and cap for the real-provider badge. */
  async refreshSpend(): Promise<void> {
    try {
      set({ spend: await api.region.getSpend() });
    } catch {
      // The badge keeps "no spend cap yet" until the next refresh.
    }
  },

  /** Subscribes to status changes once. */
  async listen(): Promise<void> {
    if (listening || !hasCore()) return;
    listening = true;
    await onEvent('provider:status-changed', () => void providerStore.refresh());
    await onEvent('rgn:spend', (e) => {
      set({ spend: { spend: e.spend, cap: e.cap, threshold: state.spend?.threshold ?? null } });
      // A job was sent, ended or was fetched: the account moved with it (FR-PRV-42).
      clearTimeout(settleTimer);
      settleTimer = setTimeout(() => void providerStore.refreshBalance(), BALANCE_SETTLE_MS);
    });
  },

  openSettings(): void {
    set({ settingsOpen: true });
  },
  closeSettings(): void {
    set({ settingsOpen: false });
  },
};

// The section rail's Settings entry (PRJ) opens the provider settings.
onSettingsRequested(() => providerStore.openSettings());
// A section that leads elsewhere (Library folder → Change…, FR-PRJ-66) closes the dialog first.
onSettingsCloseRequested(() => providerStore.closeSettings());

export function useProviderState(): ProviderState {
  return useSyncExternalStore(providerStore.subscribe, providerStore.get);
}
