// FR-PRV-42: the balance segment follows the account (jobs, time, coming back to the window).
import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { installTestCore } from '../../api/mocks/testCore';
import { BalanceSegment } from './BalanceSegment';
import { BALANCE_FOCUS_MS, BALANCE_POLL_MS, BALANCE_SETTLE_MS, providerStore } from './store';

const core = installTestCore();

let mode: 'fake' | 'scenario';
let connectivity: 'ok' | 'offline' | 'auth_error';
let remaining: number | null;
let visibility: DocumentVisibilityState;

const reads = () => core.names().filter((n) => n === 'provider_balance').length;
const text = () => screen.queryByTestId('prv-status-balance')?.textContent ?? null;
const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
const spend = () => act(() => core.emit('rgn:spend', { spend: 1, cap: 50 }));

beforeEach(async () => {
  vi.useFakeTimers();
  mode = 'scenario';
  connectivity = 'ok';
  remaining = 100;
  visibility = 'visible';
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
  core.useHandlers({
    provider_status: () => ({
      mode,
      configured: true,
      key_suffix: 'abcd',
      connectivity,
      store_unavailable: false,
    }),
    provider_balance: () =>
      remaining === null
        ? { kind: 'unknown' }
        : { kind: 'known', remaining, unit: 'CU', period_end: null },
    rgn_spend_get: () => ({ spend: 0, cap: 50, threshold: null }),
  });
  providerStore.forgetBalance();
  await providerStore.listen();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

async function open(): Promise<void> {
  render(<BalanceSegment />);
  await act(() => providerStore.refresh());
  core.calls.length = 0;
}

test('FR-PRV-42 a job reads the balance again, once per burst of spend events', async () => {
  await open();
  expect(text()).toBe('Balance 100 CU');
  remaining = 88;
  spend();
  spend();
  await pass(BALANCE_SETTLE_MS);
  expect(text()).toBe('Balance 88 CU');
  expect(reads()).toBe(1);
});

test('FR-PRV-42 a visible window reads it every minute, a hidden one never', async () => {
  await open();
  remaining = 70;
  await pass(BALANCE_POLL_MS);
  expect(text()).toBe('Balance 70 CU');
  visibility = 'hidden';
  await pass(BALANCE_POLL_MS * 3);
  expect(reads()).toBe(1);
});

test('FR-PRV-42 coming back to the window reads it at once, but not twice', async () => {
  await open();
  await pass(BALANCE_FOCUS_MS);
  remaining = 60;
  act(() => {
    window.dispatchEvent(new Event('focus'));
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await pass(0);
  expect(text()).toBe('Balance 60 CU');
  expect(reads()).toBe(1);
});

test('FR-PRV-42 a charge during a read is read after it, one read at a time', async () => {
  await open();
  const answers: ((v: unknown) => void)[] = [];
  core.useHandlers({
    ...core.handlersSnapshot(),
    provider_balance: () => new Promise((r) => answers.push(r)),
  });
  const known = (n: number) => ({ kind: 'known', remaining: n, unit: 'CU', period_end: null });
  await pass(BALANCE_POLL_MS);
  spend();
  await pass(BALANCE_SETTLE_MS);
  expect(reads()).toBe(1);
  await act(async () => answers[0]!(known(100)));
  await pass(0);
  expect(reads()).toBe(2);
  await act(async () => answers[1]!(known(80)));
  await pass(0);
  expect(text()).toBe('Balance 80 CU');
});

test('FR-PRV-42 a failed read keeps the last balance, dimmed; a new account forgets it', async () => {
  await open();
  remaining = null;
  await pass(BALANCE_POLL_MS);
  expect(text()).toBe('Balance 100 CU');
  expect(screen.getByTestId('prv-status-balance').dataset.state).toBe('stale');
  act(() => providerStore.forgetBalance());
  await act(() => providerStore.refresh());
  expect(text()).toBe('Balance unknown');
});

test('FR-PRV-42 no reads for the fake provider or a refused key', async () => {
  mode = 'fake';
  await open();
  await pass(BALANCE_POLL_MS);
  mode = 'scenario';
  connectivity = 'auth_error';
  await act(() => providerStore.refresh());
  core.calls.length = 0;
  await pass(BALANCE_POLL_MS);
  expect(reads()).toBe(0);
});

test('FR-PRV-42 closing the segment stops the reads', async () => {
  await open();
  spend();
  cleanup();
  await pass(BALANCE_POLL_MS);
  act(() => void window.dispatchEvent(new Event('focus')));
  await pass(0);
  expect(reads()).toBe(0);
});
