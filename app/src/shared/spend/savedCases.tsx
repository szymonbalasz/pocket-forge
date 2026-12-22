// Saved control values (a draft's, a job's) while the provider doesn't answer: the cases both
// generate flows must pass (FR-RGN-11, FR-GEN-19, FR-PRJ-19). Run by each feature's
// `saved.test.tsx` against its own store, tab and mocked core, as `spendCases` is. Test-only.
import { act, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import { PROVIDER_PROBE_MS, type ModelState } from './models';

type Rec = Record<string, unknown>;
type Handlers = Record<string, (input: Rec) => unknown>;

/** What a draft or a job says about its model. */
export interface Saved {
  model_id: string;
  controls: Rec;
}

export interface SavedAdapter {
  /** Names the run. */
  name: string;
  /** Two offered models; both have `num_samples` (default 2) or the second one lacks it. */
  models: [string, string];
  evaluateCmd: string;
  retryCmd: string;
  /** This tab's own provider calls: the other tab asks as well. */
  mine(input: Rec): boolean;
  /** Opens a project whose draft holds `saved`, with the tab rendered; `before` runs on the
   *  mocked core's handlers first. Doesn't wait for the model. */
  open(
    saved: Saved | null,
    before: (h: Handlers) => void,
  ): Promise<{ callsOf(cmd: string): Rec[] }>;
  close(): void;
  state(): ModelState;
  setCount(n: number): void;
  /** The job's Retry; `job` as the tab's retry command answers. */
  retry(): Promise<void>;
  job(saved: Saved): Rec;
  /** The model and controls in a `project_put_draft` input. */
  written(input: Rec): unknown;
}

const LIST = 'provider_list_models';
const CAPS = 'provider_get_capabilities';
const DRAFT_SAVE_MS = 2000;

export function savedCases(a: SavedAdapter): void {
  let core: Awaited<ReturnType<SavedAdapter['open']>>;
  /** The commands that fail now, for this tab only. */
  let failing: Set<string>;
  const handlers = () => (window as unknown as { __pfMockHandlers: Handlers }).__pfMockHandlers;
  const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
  const saved = (): Saved => ({ model_id: a.models[0], controls: { num_samples: 3 } });

  const open = async (draft: Saved | null, fail: string[]) => {
    failing = new Set(fail);
    core = await a.open(draft, (h) => {
      for (const cmd of [LIST, CAPS]) {
        const real = h[cmd]!;
        h[cmd] = (i) =>
          failing.has(cmd) && a.mine(i)
            ? Promise.reject({ code: 'provider', message: 'unavailable' })
            : real(i);
      }
    });
  };
  const failed = () =>
    waitFor(() => expect(a.state().modelsError ?? a.state().capsError).not.toBeNull());
  const loaded = () => waitFor(() => expect(a.state().evaluation).not.toBeNull());
  const recover = async () => {
    failing.clear();
    await pass(PROVIDER_PROBE_MS);
    await loaded();
  };
  const editPrompt = async () => {
    const before = core.callsOf('project_put_draft').length;
    fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'crypt, moss' } });
    await pass(DRAFT_SAVE_MS);
    await waitFor(() => expect(core.callsOf('project_put_draft').length).toBeGreaterThan(before));
    return a.written(core.callsOf('project_put_draft').at(-1)!);
  };

  describe(`saved controls: ${a.name}`, { timeout: 20_000 }, () => {
    beforeEach(() => {
      vi.useFakeTimers({ shouldAdvanceTime: true });
    });
    afterEach(() => {
      a.close();
      vi.useRealTimers();
    });

    describe.each([
      ['the model list', LIST],
      ['the capabilities', CAPS],
    ])('%s fails at open', (_, cmd) => {
      test('FR-GEN-19 FR-RGN-11 then it answers: the saved controls are back', async () => {
        await open(saved(), [cmd]);
        await failed();
        await recover();
        expect(a.state().modelId).toBe(a.models[0]);
        expect(a.state().values.num_samples).toBe(3);
        expect(a.state().touched).toContain('num_samples');
      });

      test('FR-GEN-19 FR-RGN-11 FR-PRJ-19 a prompt edit is saved with the saved controls', async () => {
        await open(saved(), [cmd]);
        await failed();
        expect(await editPrompt()).toEqual(saved());
      });
    });

    test('FR-GEN-19 FR-RGN-11 a saved model that is gone drops its controls, also when the next model’s capabilities fail first', async () => {
      await open({ model_id: 'gone', controls: { num_samples: 3 } }, [CAPS]);
      await failed();
      expect(await editPrompt()).toEqual({ model_id: a.models[0], controls: {} });
      await recover();
      expect(a.state().modelId).toBe(a.models[0]);
      expect(a.state().touched).toEqual([]);
    });

    test('FR-GEN-19 FR-RGN-11 a list that is empty for a while gives the saved controls to no other model', async () => {
      let empty = true;
      core = await a.open({ model_id: a.models[1], controls: { num_samples: 3 } }, (h) => {
        const real = h[LIST]!;
        h[LIST] = (i) => (empty && a.mine(i) ? { models: [], stale: false } : real(i));
      });
      await waitFor(() => expect(a.state().modelId).toBeNull());
      empty = false;
      await pass(PROVIDER_PROBE_MS);
      await loaded();
      expect(a.state().modelId).toBe(a.models[0]);
      expect(a.state().touched).toEqual([]);
    });

    test('FR-GEN-32 FR-RGN-21 FR-PRJ-19 a Retry whose capabilities fail keeps the job’s controls: saved, and back with the model', async () => {
      await open(null, []);
      await loaded();
      act(() => a.setCount(1));
      handlers()[a.retryCmd] = () => a.job(saved());
      failing.add(CAPS);
      await act(() => a.retry());
      await failed();
      await pass(DRAFT_SAVE_MS);
      await waitFor(() => expect(core.callsOf('project_put_draft')).not.toHaveLength(0));
      expect(a.written(core.callsOf('project_put_draft').at(-1)!)).toEqual(saved());
      await recover();
      expect(a.state().values.num_samples).toBe(3);
    });

    test('FR-GEN-32 FR-RGN-21 a late evaluation of the values before a Retry never resets the job’s', async () => {
      await open(null, []);
      await loaded();
      const h = handlers();
      const evaluate = h[a.evaluateCmd]!;
      let answer: () => void = () => undefined;
      const late = new Promise<void>((r) => (answer = r));
      h[a.evaluateCmd] = async (i) => {
        await late;
        const r = (await evaluate(i)) as { controls: Rec[] };
        return {
          ...r,
          controls: r.controls.map((c) =>
            c.name === 'num_samples' ? { ...c, value: 2, reset: true } : c,
          ),
        };
      };
      act(() => a.setCount(1));
      h[a.evaluateCmd] = evaluate;
      h[a.retryCmd] = () => a.job(saved());
      const caps = h[CAPS]!;
      let load: () => void = () => undefined;
      const loading = new Promise<void>((r) => (load = r));
      h[CAPS] = async (i) => {
        await loading;
        return caps(i);
      };
      const retrying = a.retry();
      await waitFor(() => expect(a.state().capsLoading).toBe(true));
      await act(async () => answer());
      await act(async () => load());
      await act(() => retrying);
      await loaded();
      expect(a.state().values.num_samples).toBe(3);
      expect(a.state().touched).toContain('num_samples');
    });
  });
}
