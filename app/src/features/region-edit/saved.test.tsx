// The shared saved-controls cases (shared/spend/savedCases) on the Region edit tab, and the one
// only it has: a restored revision's draft (FR-PRJ-23).
import { act, cleanup, render, waitFor } from '@testing-library/react';
import { Tooltip } from 'radix-ui';
import { expect, test } from 'vitest';

import type { FakeTauri } from '../../api/mocks/tauri';
import { savedCases, type Saved } from '../../shared/spend/savedCases';
import { projectStore } from '../../store/project';
import { GeneratePanel } from './GeneratePanel';
import { rgn } from './store';
import { mockCore, polyfillRadix } from './testUtils';

type Rec = Record<string, unknown>;
type Handlers = Record<string, (i: Rec) => unknown>;
const w = () =>
  window as unknown as { __pfMockHandlers: Handlers; __pfMockSnapshot: { draft: Rec } };
const REGION = { x: 400, y: 400, w: 512, h: 512 };
let fake: FakeTauri;

async function open(saved: Saved | null, before: (h: Handlers) => void) {
  polyfillRadix();
  rgn.detach();
  fake = mockCore();
  if (saved)
    w().__pfMockSnapshot.draft = {
      ...w().__pfMockSnapshot.draft,
      ...saved,
      final_prompt: 'crypt',
    };
  before(w().__pfMockHandlers);
  projectStore.reset();
  await act(() => projectStore.open('C:/pf-test/library/Maps/map'));
  render(
    <Tooltip.Provider>
      <GeneratePanel />
    </Tooltip.Provider>,
  );
  return fake;
}
function close() {
  cleanup();
  rgn.detach();
  fake.uninstall();
}
const written = (i: Rec) => {
  const { model_id, controls } = i.draft as Rec;
  return { model_id, controls };
};

savedCases({
  name: 'Region edit',
  models: ['fake-all-types', 'fake-simple'],
  evaluateCmd: 'rgn_controls_evaluate',
  retryCmd: 'rgn_job_retry_draft',
  mine: () => true,
  open,
  close,
  state: () => rgn.get(),
  setCount: (n) => rgn.setValue('num_samples', n),
  retry: () => rgn.retry('job'),
  job: (saved) => ({
    ...saved,
    final_prompt: 'crypt',
    seed: null,
    region: { inner: REGION, margin: 128 },
    mask_id: null,
    references: null,
    blend_instruction: true,
  }),
  written,
});

test('FR-PRJ-23 FR-RGN-11 FR-PRJ-19 a restore whose capabilities fail keeps the restored controls: the draft it writes back has them', async () => {
  await open(null, () => undefined);
  try {
    await waitFor(() => expect(rgn.get().evaluation).not.toBeNull());
    act(() => rgn.setRegion(REGION)); // the live region stays, so the draft is written back
    act(() => rgn.setValue('num_samples', 1));
    const h = w().__pfMockHandlers;
    const saved = { model_id: 'fake-all-types', controls: { num_samples: 3 } };
    const project = projectStore.get().project!;
    h.project_get = () => ({
      ...project,
      ...w().__pfMockSnapshot,
      draft: { ...saved, final_prompt: 'crypt', region: null, mask_id: null },
    });
    h.provider_get_capabilities = () =>
      Promise.reject({ code: 'provider', message: 'unavailable' });
    const before = fake.callsOf('project_put_draft').length;
    await act(() => projectStore.restore('r0'));
    await waitFor(() => expect(rgn.get().capsError).not.toBeNull());
    await waitFor(() => expect(fake.callsOf('project_put_draft').length).toBeGreaterThan(before));
    expect(written(fake.callsOf('project_put_draft').at(-1)!)).toEqual(saved);
    expect(rgn.get().values.num_samples).toBe(3);
  } finally {
    close();
  }
});
