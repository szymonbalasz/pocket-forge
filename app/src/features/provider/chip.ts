// The labels and states of the provider status chip and the balance segment (provider spec §7).
// Pure, so they are unit tested.
import type { Balance, ProviderStatus, Spend } from '../../api';
import { dateLabel } from '../../shared/dates';

export type ChipState = 'fake' | 'ok' | 'offline' | 'auth_error' | 'not_configured' | 'configured';

export interface Chip {
  state: ChipState;
  label: string;
  /** The chip links to the provider settings (not configured, auth error). */
  linksToSettings: boolean;
}

const units = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });

/** `1,234 CU` or `unknown`. */
export function balanceLabel(balance: Balance | null): string {
  if (!balance || balance.kind === 'unknown') return 'unknown';
  return `${units.format(balance.remaining)} ${balance.unit}`;
}

export interface BalanceView {
  /** `stale`: the last known balance, while the provider doesn't report one. */
  state: 'known' | 'stale' | 'unknown';
  label: string;
  title: string;
}

/** FR-PRV-42: the balance segment; `null` hides it (no usable key, or not read yet). */
export function balanceViewOf(
  status: ProviderStatus | null,
  balance: Balance | null,
  last: Balance | null,
): BalanceView | null {
  if (!status?.configured || status.connectivity === 'auth_error' || !balance) return null;
  if (balance.kind === 'known') {
    const end = balance.period_end ? dateLabel(balance.period_end) : '';
    return {
      state: 'known',
      label: `Balance ${balanceLabel(balance)}`,
      title: `Credits left on the provider account${end ? `; the billing period ends ${end}` : ''}`,
    };
  }
  if (last?.kind === 'known') {
    return {
      state: 'stale',
      label: `Balance ${balanceLabel(last)}`,
      title: 'Last known balance: the provider isn’t reporting it right now',
    };
  }
  return {
    state: 'unknown',
    label: 'Balance unknown',
    title:
      status.connectivity === 'offline'
        ? 'The provider can’t be reached'
        : 'Enter your team id in Settings to see the balance. If it is there, the key may not be allowed to read it.',
  };
}

/** The always-visible real-provider badge (FR-PRV-28): real credits, and the spend cap. */
export interface RealBadge {
  label: string;
  /** No session cap yet: the first submit asks for one (FR-RGN-16). */
  capSet: boolean;
}

/** `null` in fake mode; otherwise `Real credits · cap 12 / 50 CU` or `… · no spend cap yet`. */
export function realBadgeOf(status: ProviderStatus, spend: Spend | null): RealBadge | null {
  if (status.mode !== 'scenario') return null;
  if (spend?.cap == null) {
    return { label: 'Real credits · no spend cap yet', capSet: false };
  }
  return {
    label: `Real credits · cap ${units.format(spend.spend)} / ${units.format(spend.cap)} CU`,
    capSet: true,
  };
}

export function chipOf(status: ProviderStatus): Chip {
  if (status.mode === 'fake') {
    const issue =
      status.connectivity === 'offline'
        ? ' · offline'
        : status.connectivity === 'auth_error'
          ? ' · auth error'
          : '';
    return {
      state: 'fake',
      label: `Fake provider${issue}`,
      linksToSettings: false,
    };
  }
  if (!status.configured) {
    return { state: 'not_configured', label: 'not configured', linksToSettings: true };
  }
  switch (status.connectivity) {
    case 'auth_error':
      return { state: 'auth_error', label: 'auth error', linksToSettings: true };
    case 'offline':
      return { state: 'offline', label: 'offline', linksToSettings: false };
    case 'ok':
      return { state: 'ok', label: 'Scenario · ok', linksToSettings: false };
    default:
      return {
        state: 'configured',
        label: `Scenario · configured …${status.key_suffix ?? ''}`,
        linksToSettings: false,
      };
  }
}
