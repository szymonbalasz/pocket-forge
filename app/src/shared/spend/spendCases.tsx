// The spend cases both generate flows must pass (FR-RGN-12–16, FR-GEN-20–22): one suite, run by
// each feature's `spend.test.tsx` against its own store, tab and mocked core. Test-only; never
// imported by app code. Features can't import each other's internals (AGENTS §9), so a feature
// hands in an adapter and the cases live here.
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import { confirmPlan, initialForm, type ConfirmPlan } from './confirm';
import type { SpendEstimate } from './types';

type Rec = Record<string, unknown>;
type Handler = (input: Rec) => unknown;

/** What the cases read from a store. */
export interface SpendView {
  estimate: {
    status: string;
    result: SpendEstimate | null;
    error: { code: string } | null;
  };
  confirmOpen: boolean;
  confirmError: { code: string } | null;
  submitting: boolean;
  submitError: { code: string } | null;
  spend: { spend: number; cap: number | null; threshold: number | null } | null;
}

export interface SpendSeed {
  spend: { cap: number | null; threshold: number | null };
  /** The provider can't tell the cost. */
  unknownCost?: boolean;
}

export interface SpendAdapter {
  /** Names the run. */
  name: string;
  estimateCmd: string;
  submitCmd: string;
  /** The Generate button, and the line that says why it is disabled. */
  submitId: string;
  reasonId: string;
  /** Retry, next to a failed estimate. */
  retryId: string;
  /** Opens a project on the mocked core with the tab rendered and a prompt typed. */
  open(seed: SpendSeed): Promise<{
    callsOf(cmd: string): Rec[];
    emit(event: string, payload: unknown): void;
  }>;
  /** Unmounts, and closes the project. */
  close(): void;
  state(): SpendView;
  /** Sets the number of results: cost-affecting, 1 CU each. */
  setCount(n: number): void;
  /** The store's own confirm, without the dialog and its disabled button. */
  confirm(plan: ConfirmPlan): Promise<void>;
}

const DEBOUNCE_MS = 500;
const LIMITS = { cap: 100, threshold: 10 };
const STALE = { code: 'estimate_stale', message: 'The estimate is out of date.' };

export function spendCases(a: SpendAdapter): void {
  let core: Awaited<ReturnType<SpendAdapter['open']>>;

  const handlers = () =>
    (window as unknown as { __pfMockHandlers: Record<string, Handler> }).__pfMockHandlers;
  const estimates = () => core.callsOf(a.estimateCmd).length;
  const submits = () => core.callsOf(a.submitCmd) as { estimate_id: string; confirmations: [] }[];
  const spent = () =>
    (window as unknown as { __pfRgnMock: { state(): { spend: number } } }).__pfRgnMock.state()
      .spend;
  const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
  const button = () => screen.getByTestId<HTMLButtonElement>(a.submitId);
  const el = <T extends HTMLElement>(id: string) => screen.getByTestId<T>(id);
  const cost = () => a.state().estimate.result?.cost.amount;

  /** Opens the project and waits for the first estimate of `count` results. */
  async function ready(seed: SpendSeed = { spend: LIMITS }, count = 2) {
    core = await a.open(seed);
    act(() => a.setCount(count));
    await pass(DEBOUNCE_MS);
    await waitFor(() => expect(a.state().estimate.status).toBe('ready'));
    await waitFor(() => expect(button().disabled).toBe(false));
  }
  async function openConfirm() {
    fireEvent.click(button());
    return screen.findByTestId('rgn-confirm');
  }
  const ok = () => el<HTMLButtonElement>('rgn-confirm-ok');
  const type = (id: string, value: string) => fireEvent.change(el(id), { target: { value } });
  const closed = () => waitFor(() => expect(screen.queryByTestId('rgn-confirm')).toBeNull());

  /** The next `times` submits find their estimate expired. */
  function staleSubmits(times: number) {
    const h = handlers();
    const submit = h[a.submitCmd]!;
    let left = times;
    h[a.submitCmd] = (i) => (left-- > 0 ? Promise.reject(STALE) : submit(i));
  }
  function setOnline(on: boolean) {
    const connectivity = on ? 'ok' : 'offline';
    handlers().provider_status = () => ({
      mode: 'fake',
      configured: true,
      connectivity,
      store_unavailable: false,
    });
    act(() => core.emit('provider:status-changed', { connectivity }));
  }
  /** Estimates wait until the case answers them, in the order they were asked. */
  function holdEstimates() {
    const h = handlers();
    const estimate = h[a.estimateCmd]!;
    const held: { answer(): Promise<void>; fail(e: unknown): Promise<void> }[] = [];
    h[a.estimateCmd] = (i) =>
      new Promise((resolve, reject) =>
        held.push({
          answer: () => act(async () => resolve(await estimate(i))),
          fail: (e) => act(async () => reject(e)),
        }),
      );
    return held;
  }

  describe(`spend flow: ${a.name}`, { timeout: 20_000 }, () => {
    beforeEach(() => {
      vi.useFakeTimers({ shouldAdvanceTime: true });
    });
    afterEach(() => {
      a.close();
      vi.useRealTimers();
    });

    test('FR-RGN-12 FR-GEN-20 one estimate 500 ms after the last cost change; the same inputs never ask again', async () => {
      await ready();
      const before = estimates();
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS - 100);
      act(() => a.setCount(4));
      await pass(DEBOUNCE_MS - 100);
      expect(a.state().estimate.status).toBe('waiting');
      expect(button().disabled).toBe(true);
      expect(estimates()).toBe(before);
      await pass(100);
      await waitFor(() => expect(cost()).toBe(4));
      expect(estimates()).toBe(before + 1);
      act(() => a.setCount(4));
      await pass(DEBOUNCE_MS * 2);
      expect(estimates()).toBe(before + 1);
    });

    test('FR-RGN-14 FR-GEN-21 within the limits: one submit with the estimate shown, then the dialog closes', async () => {
      await ready();
      const dlg = await openConfirm();
      expect(within(dlg).getByTestId('rgn-confirm-estimate').textContent).toContain('2 CU');
      const id = a.state().estimate.result!.estimate_id;
      fireEvent.click(ok());
      await closed();
      expect(submits()).toMatchObject([{ estimate_id: id, confirmations: [] }]);
      expect(core.callsOf('rgn_spend_set')).toEqual([]);
      expect(a.state()).toMatchObject({ submitting: false, confirmOpen: false, submitError: null });
      await waitFor(() => expect(a.state().spend?.spend).toBe(2));
    });

    test('FR-RGN-14 FR-GEN-21 over the cap: blocked until the cap is raised, which is stored before the submit', async () => {
      await ready({ spend: { cap: 3, threshold: 10 } }, 4);
      const dlg = await openConfirm();
      expect(dlg.dataset.overCap).toBe('true');
      expect(ok().disabled).toBe(true);
      type('rgn-confirm-cap', '20');
      expect(ok().disabled).toBe(false);
      fireEvent.click(ok());
      await closed();
      expect(core.callsOf('rgn_spend_set')).toEqual([{ cap: 20, threshold: 10 }]);
      expect(submits()).toHaveLength(1);
      expect(spent()).toBe(4);
    });

    test('FR-RGN-14 FR-GEN-21 the core refuses over the cap: the dialog stays, with the core’s spend read again', async () => {
      await ready();
      await openConfirm();
      const h = handlers();
      h[a.submitCmd] = () => Promise.reject({ code: 'over_spend_cap', message: 'Over the cap.' });
      h.rgn_spend_get = () => ({ spend: 99, cap: 100, threshold: 10 });
      fireEvent.click(ok());
      await waitFor(() => expect(a.state().confirmError?.code).toBe('over_spend_cap'));
      expect(a.state()).toMatchObject({ confirmOpen: true, submitting: false, submitError: null });
      expect(a.state().spend?.spend).toBe(99);
      expect(el('rgn-confirm').dataset.overCap).toBe('true');
      expect(submits()).toHaveLength(1);
    });

    test('FR-RGN-15 FR-GEN-21 over the threshold: only the second confirmation submits, never Enter', async () => {
      await ready({ spend: { cap: 100, threshold: 3 } }, 4);
      const dlg = await openConfirm();
      expect(dlg.dataset.overThreshold).toBe('true');
      expect(ok().disabled).toBe(true);
      fireEvent.click(el('rgn-confirm-second'));
      fireEvent.submit(dlg.querySelector('form')!);
      await pass(50);
      expect(submits()).toHaveLength(0);
      fireEvent.click(ok());
      await closed();
      expect(submits()).toMatchObject([{ confirmations: ['threshold'] }]);
    });

    test('FR-RGN-15 FR-GEN-21 an unknown cost always asks twice', async () => {
      await ready({ spend: LIMITS, unknownCost: true });
      const dlg = await openConfirm();
      expect(dlg.dataset.unknownCost).toBe('true');
      expect(ok().disabled).toBe(true);
      fireEvent.click(el('rgn-confirm-second'));
      fireEvent.click(ok());
      await closed();
      expect(submits()).toMatchObject([{ confirmations: ['unknown_cost'] }]);
    });

    test('FR-RGN-16 FR-GEN-21 first-time setup: asks for cap and threshold, stores them, then submits', async () => {
      await ready({ spend: { cap: null, threshold: null } });
      const dlg = await openConfirm();
      expect(dlg.dataset.setup).toBe('true');
      expect(ok().disabled).toBe(true);
      type('rgn-confirm-cap', '50');
      type('rgn-confirm-threshold', '5');
      fireEvent.click(ok());
      await closed();
      expect(core.callsOf('rgn_spend_set')).toEqual([{ cap: 50, threshold: 5 }]);
      expect(submits()).toMatchObject([{ confirmations: ['set_cap'] }]);
      expect(a.state().spend).toMatchObject({ cap: 50, threshold: 5 });
    });

    test('FR-RGN-13 FR-GEN-20 stale once, no dearer: estimated again and submitted without asking', async () => {
      await ready();
      await openConfirm();
      const before = estimates();
      staleSubmits(1);
      fireEvent.click(ok());
      await closed();
      expect(estimates()).toBe(before + 1);
      expect(submits()).toHaveLength(2);
      expect(a.state()).toMatchObject({ submitError: null, submitting: false });
      expect(spent()).toBe(2);
    });

    test('FR-RGN-13 FR-GEN-20 stale once, dearer: the confirm shows the new cost and nothing is spent', async () => {
      await ready();
      await openConfirm();
      staleSubmits(1);
      const h = handlers();
      const estimate = h[a.estimateCmd]!;
      h[a.estimateCmd] = async (i) => ({
        ...((await estimate(i)) as Rec),
        estimate_id: 'E-dearer',
        cost: { amount: 3, unit: 'CU' },
      });
      fireEvent.click(ok());
      await waitFor(() => expect(a.state().confirmError?.code).toBe('estimate_changed'));
      expect(el('rgn-confirm-estimate').textContent).toContain('3 CU');
      expect(a.state()).toMatchObject({ confirmOpen: true, submitting: false });
      expect(submits()).toHaveLength(1);
      expect(spent()).toBe(0);
    });

    test('FR-RGN-13 FR-GEN-20 stale twice: no third submit; the dialog closes and the tab estimates again', async () => {
      await ready();
      await openConfirm();
      const before = estimates();
      staleSubmits(2);
      fireEvent.click(ok());
      await closed();
      expect(a.state().submitError?.code).toBe('estimate_stale');
      expect(submits()).toHaveLength(2);
      expect(estimates()).toBe(before + 1);
      await pass(DEBOUNCE_MS);
      await waitFor(() => expect(estimates()).toBe(before + 2));
      await waitFor(() => expect(button().disabled).toBe(false));
      expect(submits()).toHaveLength(2);
      expect(spent()).toBe(0);
    });

    test('FR-RGN-17 FR-GEN-22 a double click on submit sends one job', async () => {
      await ready();
      await openConfirm();
      const h = handlers();
      const submit = h[a.submitCmd]!;
      let release: () => void = () => undefined;
      const gate = new Promise<void>((r) => (release = r));
      h[a.submitCmd] = async (i) => {
        await gate;
        return submit(i);
      };
      const button = ok();
      fireEvent.click(button);
      fireEvent.click(button);
      await waitFor(() => expect(submits()).toHaveLength(1));
      expect(a.state().submitting).toBe(true);
      expect(button.disabled).toBe(true);
      fireEvent.click(button);
      await act(async () => release());
      await closed();
      expect(submits()).toHaveLength(1);
      expect(spent()).toBe(2);
    });

    test('FR-RGN-13 FR-RGN-17 FR-GEN-22 a second confirm while the first one runs, or after it, does nothing', async () => {
      await ready();
      await openConfirm();
      const est = a.state().estimate.result!;
      const plan = confirmPlan(est, LIMITS, initialForm(est, LIMITS.threshold));
      expect(plan.canConfirm).toBe(true);
      let first!: Promise<void>;
      act(() => {
        first = a.confirm(plan);
        void a.confirm(plan);
      });
      await act(() => first);
      await act(() => a.confirm(plan)); // the dialog is closed
      expect(submits()).toHaveLength(1);
      expect(a.state()).toMatchObject({ submitting: false, submitError: null });
      expect(spent()).toBe(2);
    });

    test('FR-RGN-12 FR-GEN-20 an input change while an estimate runs: the late answer is dropped', async () => {
      await ready();
      const held = holdEstimates();
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS);
      expect(held).toHaveLength(1);
      act(() => a.setCount(4));
      await held[0]!.answer();
      expect(a.state().estimate).toMatchObject({ status: 'waiting', result: null });
      expect(button().disabled).toBe(true);
      await pass(DEBOUNCE_MS);
      expect(held).toHaveLength(2);
      await held[1]!.answer();
      await waitFor(() => expect(cost()).toBe(4));
    });

    test('FR-RGN-12 FR-GEN-20 the older of two running estimates never wins, answer or error', async () => {
      await ready();
      const held = holdEstimates();
      for (const n of [3, 4, 1]) {
        act(() => a.setCount(n));
        await pass(DEBOUNCE_MS);
      }
      expect(held).toHaveLength(3);
      await held[2]!.answer();
      await waitFor(() => expect(cost()).toBe(1));
      await held[0]!.answer();
      await held[1]!.fail({ code: 'io', message: 'late' });
      expect(a.state().estimate).toMatchObject({ status: 'ready', error: null });
      expect(cost()).toBe(1);
    });

    test('FR-RGN-12 FR-GEN-20 an input change while an estimate runs: its late error is dropped', async () => {
      await ready();
      const held = holdEstimates();
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS);
      expect(held).toHaveLength(1);
      act(() => a.setCount(4));
      await held[0]!.fail({ code: 'io', message: 'late' });
      expect(a.state().estimate).toMatchObject({ status: 'waiting', error: null });
      await pass(DEBOUNCE_MS);
      expect(held).toHaveLength(2);
      await held[1]!.answer();
      await waitFor(() => expect(cost()).toBe(4));
    });

    test('FR-RGN-12 FR-GEN-20 back to an earlier input: only the estimate asked last counts', async () => {
      await ready();
      const held = holdEstimates();
      for (const n of [3, 4, 3]) {
        act(() => a.setCount(n));
        await pass(DEBOUNCE_MS);
      }
      expect(held).toHaveLength(3);
      // The same inputs as the last one, but asked before it.
      await held[0]!.answer();
      expect(a.state().estimate).toMatchObject({ status: 'loading', result: null });
      await held[2]!.answer();
      await waitFor(() => expect(cost()).toBe(3));
    });

    test('FR-RGN-12 FR-GEN-20 a failed estimate blocks Generate until an input changes', async () => {
      await ready();
      const h = handlers();
      const estimate = h[a.estimateCmd]!;
      h[a.estimateCmd] = () =>
        Promise.reject({
          code: 'provider',
          message: 'busy',
          detail: { provider: { code: 'rate_limited' } },
        });
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS);
      // The provider's own code, not the wrapper's.
      await waitFor(() => expect(a.state().estimate.error?.code).toBe('rate_limited'));
      expect(button().disabled).toBe(true);
      h[a.estimateCmd] = estimate;
      act(() => a.setCount(4));
      await pass(DEBOUNCE_MS);
      await waitFor(() => expect(cost()).toBe(4));
    });

    test('FR-RGN-12 FR-GEN-20 a failed estimate offers Retry, which estimates the same inputs again', async () => {
      await ready();
      expect(screen.queryByTestId(a.retryId)).toBeNull();
      const h = handlers();
      const estimate = h[a.estimateCmd]!;
      h[a.estimateCmd] = () => Promise.reject({ code: 'io', message: 'busy' });
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS);
      await waitFor(() => expect(a.state().estimate.status).toBe('error'));
      h[a.estimateCmd] = estimate;
      const before = estimates();
      fireEvent.click(el(a.retryId));
      await pass(DEBOUNCE_MS);
      await waitFor(() => expect(cost()).toBe(3));
      expect(estimates()).toBe(before + 1);
      expect(screen.queryByTestId(a.retryId)).toBeNull();
      expect(button().disabled).toBe(false);
    });

    test('§7 offline: no estimate and no submit; back online it estimates again', async () => {
      await ready();
      setOnline(false);
      await waitFor(() => expect(button().disabled).toBe(true));
      expect(el(a.reasonId).textContent).toMatch(/^Offline/);
      expect(a.state().estimate).toMatchObject({ status: 'idle', result: null });
      const before = estimates();
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS * 2);
      expect(estimates()).toBe(before);
      setOnline(true);
      await pass(DEBOUNCE_MS);
      await waitFor(() => expect(cost()).toBe(3));
      expect(submits()).toHaveLength(0);
    });

    test('§7 offline while an estimate runs: its late answer is dropped', async () => {
      await ready();
      const held = holdEstimates();
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS);
      setOnline(false);
      await waitFor(() => expect(a.state().estimate.status).toBe('idle'));
      await held[0]!.answer();
      expect(a.state().estimate).toMatchObject({ status: 'idle', result: null });
    });

    test('§7 offline while an estimate runs: its late error is dropped', async () => {
      await ready();
      const held = holdEstimates();
      act(() => a.setCount(3));
      await pass(DEBOUNCE_MS);
      setOnline(false);
      await waitFor(() => expect(a.state().estimate.status).toBe('idle'));
      await held[0]!.fail({ code: 'io', message: 'late' });
      expect(a.state().estimate).toMatchObject({ status: 'idle', error: null });
    });

    test('§7 offline at the submit: the error is shown and nothing is sent again', async () => {
      await ready();
      await openConfirm();
      handlers()[a.submitCmd] = () =>
        Promise.reject({
          code: 'provider',
          message: 'offline',
          detail: { provider: { code: 'offline' } },
        });
      fireEvent.click(ok());
      await closed();
      expect(a.state().submitError?.code).toBe('offline');
      await pass(DEBOUNCE_MS * 2);
      expect(submits()).toHaveLength(1);
    });

    test('FR-RGN-14 FR-GEN-21 offline with the confirm open: it closes with its estimate and doesn’t come back by itself', async () => {
      await ready();
      await openConfirm();
      setOnline(false);
      await closed();
      setOnline(true);
      await pass(DEBOUNCE_MS);
      await waitFor(() => expect(a.state().estimate.status).toBe('ready'));
      await pass(50);
      expect(screen.queryByTestId('rgn-confirm')).toBeNull();
      expect(a.state().confirmOpen).toBe(false);
      expect(submits()).toHaveLength(0);
    });

    test('FR-RGN-14 FR-GEN-21 offline while the confirm opens: it doesn’t open without its estimate', async () => {
      await ready();
      const h = handlers();
      const limits = h.rgn_spend_get!;
      let release: () => void = () => undefined;
      const gate = new Promise<void>((r) => (release = r));
      h.rgn_spend_get = async (i) => {
        await gate;
        return limits(i);
      };
      fireEvent.click(button());
      setOnline(false);
      await waitFor(() => expect(a.state().estimate.status).toBe('idle'));
      await act(async () => release());
      expect(a.state().confirmOpen).toBe(false);
    });

    test('FR-RGN-14 FR-GEN-21 offline while a submit runs that is refused: the dialog closes and the reason stays', async () => {
      await ready();
      await openConfirm();
      let refuse: (e: unknown) => void = () => undefined;
      handlers()[a.submitCmd] = () => new Promise((_, reject) => (refuse = reject));
      fireEvent.click(ok());
      await waitFor(() => expect(submits()).toHaveLength(1));
      setOnline(false);
      await waitFor(() => expect(a.state().estimate.status).toBe('idle'));
      await act(async () => refuse({ code: 'over_spend_cap', message: 'Over the cap.' }));
      await waitFor(() => expect(a.state().submitting).toBe(false));
      expect(a.state()).toMatchObject({
        confirmOpen: false,
        submitError: { code: 'over_spend_cap' },
      });
    });
  });
}
