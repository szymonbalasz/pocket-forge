// After offline → online the New image tab recovers without a reopen, as Region edit does (GEN §7
// offline, RGN walk D5): both run the shared probe (shared/spend/models).
import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { Tooltip } from 'radix-ui';

import type { FakeTauri } from '../../api/mocks/tauri';
import { generateTab } from '../../shared/generateTabs';
import { isOffline, PROVIDER_PROBE_MS } from '../../shared/spend/models';
import { projectStore } from '../../store/project';
import { regionEditFeature } from '../region-edit';
import { newAssetGenerationFeature } from '.';
import { gen } from './store';
import { mockGenCore, polyfillRadix, PROJECT_DIR } from './testUtils';

type Rec = Record<string, unknown>;
type Handlers = Record<string, (i: Rec) => unknown>;
const handlers = () => (window as unknown as { __pfMockHandlers: Handlers }).__pfMockHandlers;
const GeneratePanel = regionEditFeature.slots.right!;
const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

let fake: FakeTauri;
const lists = () => fake.callsOf('provider_list_models').filter((i) => i.operation === 'generate');

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
});
afterEach(() => {
  act(() => projectStore.reset());
  cleanup();
  fake.uninstall();
  generateTab.select('region');
  vi.useRealTimers();
});

/** Only New image's own calls fail, so nothing here is Region edit's doing. */
async function openOffline(fail: 'models' | 'caps', draft?: Rec) {
  polyfillRadix();
  expect(newAssetGenerationFeature.prefix).toBe('gen'); // registers the tab
  fake = mockGenCore({ draft });
  const h = handlers();
  const real = {
    list: h.provider_list_models!,
    caps: h.provider_get_capabilities!,
    status: h.provider_status!,
  };
  let offline = true;
  h.provider_status = (i) =>
    offline && fail === 'models'
      ? { ...(real.status(i) as Rec), connectivity: 'offline' }
      : real.status(i);
  h.provider_list_models = (i) =>
    offline && fail === 'models' && i.operation === 'generate'
      ? Promise.reject({
          code: 'provider',
          message: 'offline',
          detail: { provider: { code: 'offline' } },
        })
      : real.list(i);
  h.provider_get_capabilities = (i) =>
    offline && fail === 'caps' && i.operation === 'generate'
      ? Promise.reject({ code: 'provider', message: 'the provider balance is too low' })
      : real.caps(i);
  projectStore.reset();
  generateTab.openNextWith('new-image');
  await act(() => projectStore.open(PROJECT_DIR));
  render(
    <Tooltip.Provider>
      <GeneratePanel />
    </Tooltip.Provider>,
  );
  return {
    online: () => {
      offline = false; // the core emits nothing until a call goes through
    },
  };
}

test('FR-GEN-20 §7 offline at open → online: the models, the status and the estimate recover without a reopen', async () => {
  const p = await openOffline('models');
  await waitFor(() => expect(gen.get().modelsError).not.toBeNull());
  expect(isOffline(gen.get())).toBe(true);
  const calls = lists().length;
  await pass(PROVIDER_PROBE_MS);
  await waitFor(() => expect(lists().length).toBe(calls + 1));
  expect(isOffline(gen.get())).toBe(true);

  p.online();
  await pass(PROVIDER_PROBE_MS);
  await waitFor(() => expect(gen.get().caps).not.toBeNull());
  expect(gen.get().modelsError).toBeNull();
  await waitFor(() => expect(isOffline(gen.get())).toBe(false));
  expect(screen.getByTestId('gen-panel-model').textContent).toContain('Fake gen (wh)');
  await pass(1000);
  await waitFor(() => expect(gen.get().estimate.status).toBe('ready'));
  // Recovered: no more probes.
  const after = lists().length;
  await pass(PROVIDER_PROBE_MS * 2);
  expect(lists().length).toBe(after);
});

test('FR-GEN-20 §7 a capability error clears once the provider answers again', async () => {
  const p = await openOffline('caps');
  await waitFor(() => expect(gen.get().capsError).not.toBeNull());
  p.online();
  await pass(PROVIDER_PROBE_MS);
  await waitFor(() => expect(gen.get().caps).not.toBeNull());
  expect(gen.get().capsError).toBeNull();
});

test('FR-GEN-20 §7 provider:status-changed back online reloads the models at once', async () => {
  const p = await openOffline('models');
  await waitFor(() => expect(gen.get().modelsError).not.toBeNull());
  p.online();
  act(() => fake.emit('provider:status-changed', { connectivity: 'ok' }));
  await waitFor(() => expect(gen.get().caps).not.toBeNull());
  expect(isOffline(gen.get())).toBe(false);
});

test('FR-GEN-19 §7 a first list slower than the probe isn’t asked over again, and keeps the saved controls', async () => {
  const saved = { model_id: 'fake-gen-wh', controls: { num_samples: 3 }, typed_prompt: 'crypt' };
  const p = await openOffline('models', saved);
  await waitFor(() => expect(gen.get().modelsError).not.toBeNull());
  // Reopened, still offline: the provider takes longer than a probe to answer.
  act(() => projectStore.reset());
  const h = handlers();
  const list = h.provider_list_models!;
  let answer: () => void = () => undefined;
  const gate = new Promise<void>((r) => (answer = r));
  h.provider_list_models = async (i) => {
    await gate;
    return list(i);
  };
  generateTab.openNextWith('new-image');
  await act(() => projectStore.open(PROJECT_DIR));
  await waitFor(() => expect(isOffline(gen.get())).toBe(true));
  const asked = lists().length;
  await pass(PROVIDER_PROBE_MS * 1.5);
  expect(lists()).toHaveLength(asked);
  p.online();
  await act(async () => answer());
  await waitFor(() => expect(gen.get().caps).not.toBeNull());
  expect(gen.get().values.num_samples).toBe(3);
  expect(gen.get().touched).toContain('num_samples');
});

test('FR-GEN-19 §7 a control changed while a probe runs is kept', async () => {
  const p = await openOffline('models');
  await waitFor(() => expect(gen.get().modelsError).not.toBeNull());
  p.online();
  await pass(PROVIDER_PROBE_MS);
  await waitFor(() => expect(gen.get().evaluation).not.toBeNull());

  const h = handlers();
  const { provider_list_models: list, provider_status: status } = h;
  h.provider_status = (i) => ({ ...(status!(i) as Rec), connectivity: 'offline' });
  act(() => fake.emit('provider:status-changed', { connectivity: 'offline' }));
  await waitFor(() => expect(isOffline(gen.get())).toBe(true));
  let answer: () => void = () => undefined;
  const gate = new Promise<void>((r) => (answer = r));
  h.provider_list_models = async (i) => {
    await gate;
    return list!(i);
  };
  const before = lists().length;
  await pass(PROVIDER_PROBE_MS);
  await waitFor(() => expect(lists().length).toBe(before + 1));
  act(() => gen.setValue('num_samples', 3));
  await act(async () => answer());
  await waitFor(() => expect(gen.get().capsLoading).toBe(false));
  await pass(50);
  expect(gen.get().values.num_samples).toBe(3);
});
