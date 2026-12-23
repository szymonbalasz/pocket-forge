import { describe, expect, test } from 'vitest';

import type { ProviderStatus } from '../../api';
import { balanceLabel, balanceViewOf, chipOf, realBadgeOf } from './chip';

const scenario = (patch: Partial<ProviderStatus>): ProviderStatus => ({
  mode: 'scenario',
  configured: true,
  key_suffix: 'abcd',
  connectivity: 'unknown',
  store_unavailable: false,
  ...patch,
});

const known = { kind: 'known', remaining: 1234, unit: 'CU', period_end: null } as const;

describe('provider chip (spec §7)', () => {
  test('FR-PRV-07 fake mode always shows the fake badge', () => {
    const c = chipOf({ ...scenario({}), mode: 'fake' });
    expect(c).toEqual({
      state: 'fake',
      label: 'Fake provider',
      linksToSettings: false,
    });
    expect(chipOf({ ...scenario({ connectivity: 'offline' }), mode: 'fake' }).label).toBe(
      'Fake provider · offline',
    );
  });

  test('FR-PRV-07 scenario states', () => {
    expect(chipOf(scenario({ configured: false }))).toMatchObject({
      state: 'not_configured',
      label: 'not configured',
      linksToSettings: true,
    });
    expect(chipOf(scenario({ connectivity: 'auth_error' }))).toMatchObject({
      state: 'auth_error',
      linksToSettings: true,
    });
    expect(chipOf(scenario({ connectivity: 'offline' })).label).toBe('offline');
    expect(chipOf(scenario({ connectivity: 'ok' })).label).toBe('Scenario · ok');
    expect(chipOf(scenario({})).label).toBe('Scenario · configured …abcd');
  });

  test('FR-PRV-28 the real-provider badge shows real credits and the spend cap', () => {
    expect(realBadgeOf({ ...scenario({}), mode: 'fake' }, null)).toBeNull();
    expect(realBadgeOf(scenario({}), null)).toEqual({
      label: 'Real credits · no spend cap yet',
      capSet: false,
    });
    expect(
      realBadgeOf(scenario({ configured: false }), { spend: 0, cap: null, threshold: 5 }),
    ).toMatchObject({ capSet: false });
    expect(realBadgeOf(scenario({}), { spend: 12.4, cap: 50, threshold: 5 })).toEqual({
      label: 'Real credits · cap 12 / 50 CU',
      capSet: true,
    });
  });

  test('FR-PRV-42 the balance segment: known, last known, unknown, hidden', () => {
    const unknown = { kind: 'unknown' } as const;
    const ok = scenario({ connectivity: 'ok' });
    const offline = scenario({ connectivity: 'offline' });
    expect(balanceViewOf(ok, known, known)).toMatchObject({
      state: 'known',
      label: 'Balance 1,234 CU',
    });
    expect(
      balanceViewOf(ok, { ...known, period_end: '2026-12-15T12:00:00Z' }, null)?.title,
    ).toContain('the billing period ends');
    expect(balanceViewOf(offline, unknown, known)).toMatchObject({
      state: 'stale',
      label: 'Balance 1,234 CU',
    });
    expect(balanceViewOf(offline, unknown, null)?.title).toBe('The provider can’t be reached');
    expect(balanceViewOf(ok, unknown, null)).toMatchObject({
      state: 'unknown',
      label: 'Balance unknown',
      title: expect.stringContaining('team id') as string,
    });
    expect(balanceViewOf(null, null, null)).toBeNull();
    expect(balanceViewOf(ok, null, null)).toBeNull();
    expect(balanceViewOf(scenario({ configured: false }), null, known)).toBeNull();
    expect(balanceViewOf(scenario({ connectivity: 'auth_error' }), unknown, known)).toBeNull();
  });

  test('FR-PRV-22 balance label', () => {
    expect(balanceLabel(null)).toBe('unknown');
    expect(balanceLabel({ kind: 'known', remaining: 12.6, unit: 'CU', period_end: null })).toBe(
      '13 CU',
    );
  });
});
