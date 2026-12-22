// The New image tab on the mocked core (new-asset-generation §6–7, §13 Vitest): the tab strip,
// models and controls for `generate`, the Size block per mode, the sketch block, the References
// block's own draft, estimate → confirm → submit through RGN's runner, the tracker badge, Retry,
// the draft and read-only.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { Tooltip } from 'radix-ui';

import type { FakeTauri } from '../../api/mocks/tauri';
import { generateTab } from '../../shared/generateTabs';
import { projectStore } from '../../store/project';
import { regionEditFeature } from '../region-edit';
import { newAssetGenerationFeature } from '.';
import { gen } from './store';
import {
  GEN_ASPECT,
  GEN_WH,
  genControls,
  mockGenCore,
  polyfillRadix,
  PROJECT_DIR,
  rgnControls,
  sketch,
  type GenSetup,
} from './testUtils';

vi.setConfig({ testTimeout: 15_000 });

const GeneratePanel = regionEditFeature.slots.right!;
const Tracker = regionEditFeature.slots.bottom!;
let fake: FakeTauri & { structure: unknown[] };

const tabIds = () => screen.queryAllByTestId('gen-tab').map((e) => e.dataset.recordId);
const selectedTab = () =>
  screen.queryAllByTestId('gen-tab').find((e) => e.getAttribute('aria-selected') === 'true')
    ?.dataset.recordId;
/** The prompt block of a host (both tabs host PRM's block, FR-GEN-36). */
const blockOf = (host: 'rgn' | 'gen') =>
  document.querySelector(`[data-testid="prm-block"][data-host="${host}"]`);
const controlIds = () =>
  screen.queryAllByTestId('gen-control-input').map((e) => e.dataset.recordId);
const control = (name: string) =>
  screen.getAllByTestId('gen-control-input').find((e) => e.dataset.recordId === name)!;

async function setup(opts: GenSetup & { tab?: 'new-image' | null } = {}) {
  polyfillRadix();
  expect(newAssetGenerationFeature.prefix).toBe('gen'); // registers the tab
  fake = mockGenCore(opts);
  projectStore.reset();
  if (opts.tab !== null) generateTab.openNextWith(opts.tab ?? 'new-image');
  await act(() => projectStore.open(PROJECT_DIR));
  render(
    <Tooltip.Provider>
      <GeneratePanel />
      <Tracker />
    </Tooltip.Provider>,
  );
  if (opts.tab !== null) await waitFor(() => expect(gen.get().fit).not.toBeNull());
}

async function openSelect(trigger: HTMLElement): Promise<string[]> {
  fireEvent.pointerDown(trigger, { button: 0, ctrlKey: false, pointerType: 'mouse' });
  const list = await screen.findByRole('listbox');
  return within(list)
    .getAllByRole('option')
    .map((o) => o.textContent ?? '');
}

async function choose(trigger: HTMLElement, label: string) {
  await openSelect(trigger);
  fireEvent.click(screen.getByRole('option', { name: label }));
  await waitFor(() => expect(screen.queryByRole('listbox')).toBeNull());
}

async function pickModel(name: string) {
  await choose(screen.getByTestId('gen-panel-model'), name);
  await waitFor(() => expect(gen.get().fit).not.toBeNull());
}

function setInt(testId: string, value: number) {
  const el = screen.getByTestId(testId);
  fireEvent.change(el, { target: { value: String(value) } });
  fireEvent.keyDown(el, { key: 'Enter' });
}

async function estimated() {
  await waitFor(() => expect(gen.get().estimate.status).toBe('ready'), { timeout: 4000 });
}

async function generate(prompt = 'flooded crypt, torchlight') {
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: prompt } });
  await estimated();
  await waitFor(() =>
    expect(screen.getByTestId<HTMLButtonElement>('gen-panel-submit').disabled).toBe(false),
  );
  await act(async () => fireEvent.click(screen.getByTestId('gen-panel-submit')));
  await screen.findByTestId('rgn-confirm');
  await act(async () => fireEvent.click(screen.getByTestId('rgn-confirm-ok')));
  await waitFor(() => expect(screen.queryByTestId('rgn-confirm')).toBeNull());
}

beforeEach(() => projectStore.reset());
afterEach(() => {
  act(() => projectStore.reset());
  cleanup();
  fake?.uninstall();
  generateTab.select('region');
});

test('FR-GEN-04 OQ-GEN-09 the tab strip is Region edit | New image; each tab mounts only while shown', async () => {
  await setup({ tab: null });
  await waitFor(() => expect(tabIds()).toEqual(['region', 'new-image']));
  expect(selectedTab()).toBe('region');
  expect(blockOf('rgn')).toBeTruthy();
  expect(screen.queryByTestId('gen-panel')).toBeNull();

  fireEvent.click(screen.getAllByTestId('gen-tab')[1]!);
  expect(selectedTab()).toBe('new-image');
  await screen.findByTestId('gen-panel');
  // Only the visible tab's prompt block is mounted (FR-GEN-36).
  expect(blockOf('rgn')).toBeNull();
  expect(blockOf('gen')).toBeTruthy();
  // Arrow keys move along the strip.
  fireEvent.keyDown(screen.getAllByTestId('gen-tab')[1]!, { key: 'ArrowLeft' });
  expect(selectedTab()).toBe('region');
  expect(screen.queryByTestId('gen-panel')).toBeNull();
});

test('FR-GEN-03 FR-GEN-04 a project with no image shows only the New image tab', async () => {
  await setup({ noImage: true, tab: null });
  await waitFor(() => expect(tabIds()).toEqual(['new-image']));
  expect(selectedTab()).toBe('new-image');
  expect(screen.getByTestId('gen-panel')).toBeTruthy();
  expect(blockOf('rgn')).toBeNull();
});

test('FR-GEN-01 a project opened from Generate new… starts on the New image tab', async () => {
  await setup();
  expect(selectedTab()).toBe('new-image');
});

test('FR-GEN-05 FR-GEN-06 FR-GEN-11 generate models and capabilities; output-size inputs are never controls', async () => {
  await setup();
  expect(fake.callsOf('provider_list_models').at(-1)).toEqual({ operation: 'generate' });
  expect(fake.callsOf('provider_get_capabilities').at(-1)).toEqual({
    model_id: 'fake-gen-wh',
    operation: 'generate',
  });
  await waitFor(() => expect(controlIds()).toEqual(['num_samples', 'background']));
  // The size is the Size block's, never a raw control.
  expect(controlIds()).not.toContain('width');
  expect(screen.getByTestId('gen-size').dataset.mode).toBe('grid');
  expect(screen.queryByTestId('gen-panel-count-single')).toBeNull();
  expect(fake.callsOf('gen_controls_evaluate').length).toBeGreaterThan(0);

  await pickModel('Fake gen (aspect)');
  await waitFor(() => expect(controlIds()).toEqual([]));
  expect(screen.getByTestId('gen-panel-count-single').textContent).toContain('1 result per job');
});

test('FR-GEN-07 FR-GEN-08 Maps: 30 × 40 at 70 by default; the model limit lowers px per square', async () => {
  await setup();
  expect(screen.getByTestId<HTMLInputElement>('gen-size-cols').value).toBe('30');
  expect(screen.getByTestId<HTMLInputElement>('gen-size-rows').value).toBe('40');
  expect(screen.getByTestId<HTMLInputElement>('gen-size-pps').value).toBe('70');
  expect(fake.callsOf('gen_size_fit').at(-1)).toEqual({
    model_id: 'fake-gen-wh',
    kind: 'map',
    size: { mode: 'grid', cols: 30, rows: 40, pps: 70 },
  });
  expect(screen.getByTestId('gen-size-result').textContent).toBe(
    'sent 1520 × 2032 · 50.7 × 50.8 px per square',
  );
  const notices = screen.getByTestId('gen-size-notices');
  expect(within(notices).getByText(/Model limit/).dataset.code).toBe('model_limit');

  setInt('gen-size-pps', 32);
  await waitFor(() =>
    expect(screen.getByTestId('gen-size-result').textContent).toBe(
      'sent 960 × 1280 · 32.0 × 32.0 px per square',
    ),
  );
  expect(screen.queryByTestId('gen-size-notices')).toBeNull();
  // Out of range is clamped before it is sent (cells 1–200, pps 16–512).
  setInt('gen-size-cols', 500);
  await waitFor(() => expect(gen.get().size).toMatchObject({ cols: 200 }));
});

test('FR-GEN-08 FR-GEN-10 under the model minimum area the size is scaled up, with "model minimum"', async () => {
  const minWh = {
    ...GEN_WH,
    output_size: { mode: 'wh' as const, min: 64, max: 2048, step: 16, min_pixels: 2_000_000 },
  };
  await setup({ gen: { capabilities: { 'fake-gen-wh': minWh, 'fake-gen-aspect': GEN_ASPECT } } });
  // 1520 × 2032 (model limit) is above the minimum: no "model minimum".
  let notices = screen.getByTestId('gen-size-notices');
  expect(within(notices).queryByText(/Model minimum/)).toBeNull();
  // 30 × 40 at 32 = 960 × 1280 is under 2 000 000 px: both sides scale up to the step.
  setInt('gen-size-pps', 32);
  await waitFor(() =>
    expect(screen.getByTestId('gen-size-result').textContent).toBe(
      'sent 1232 × 1648 · 41.1 × 41.2 px per square',
    ),
  );
  notices = screen.getByTestId('gen-size-notices');
  const n = within(notices).getByText(/Model minimum/);
  expect(n.dataset.code).toBe('model_minimum');
  expect(n.textContent).toContain('2 000 000 px');
});

test('FR-GEN-09 aspect models: the nearest ratio, with "cells won’t be square" when off by > 1 %', async () => {
  await setup();
  await pickModel('Fake gen (aspect)');
  setInt('gen-size-cols', 25);
  await waitFor(() =>
    expect(screen.getByTestId('gen-size-result').textContent).toBe('sent ratio 2:3'),
  );
  expect(screen.getByTestId('gen-size-notices').textContent).toContain('won’t be square');
  // px per square isn't an input on an aspect model; it follows the result (walk M3).
  expect(screen.queryByTestId('gen-size-pps')).toBeNull();
  expect(screen.getByTestId('gen-size-pps-note').textContent).toContain('shown once a result');
  await generate('swamp');
  act(() => rgnControls().finish(1));
  await waitFor(() =>
    expect(screen.getByTestId('gen-size-result').textContent).toBe(
      'sent ratio 2:3 · result 683 × 1024 · 27.3 × 25.6 px per square',
    ),
  );
  expect(screen.getByTestId('gen-tracker-badge').textContent).toBe('new image · 683 × 1024');
  setInt('gen-size-cols', 30);
  setInt('gen-size-rows', 40);
  await waitFor(() =>
    expect(screen.getByTestId('gen-size-result').textContent).toBe('sent ratio 3:4'),
  );
  expect(screen.queryByTestId('gen-size-notices')).toBeNull();
});

test('FR-GEN-10 Tokens and Items: a ratio select (fixed list + long side on wh models, the model’s ratios on aspect models)', async () => {
  await setup({ kind: 'item' });
  expect(screen.queryByTestId('gen-size-cols')).toBeNull();
  expect(screen.getByTestId('gen-size-aspect').textContent).toContain('1:1');
  expect(await openSelect(screen.getByTestId('gen-size-aspect'))).toEqual([
    '1:1',
    '4:5',
    '5:4',
    '3:4',
    '4:3',
    '2:3',
    '3:2',
    '9:16',
    '16:9',
  ]);
  fireEvent.click(screen.getByRole('option', { name: '2:3' }));
  await waitFor(() =>
    expect(screen.getByTestId('gen-size-result').textContent).toBe('sent 672 × 1024'),
  );
  expect(screen.getByTestId<HTMLInputElement>('gen-size-long-side').value).toBe('1024');
  setInt('gen-size-long-side', 4000); // snapped into the model's 64–2048
  await waitFor(() => expect(gen.get().size).toMatchObject({ long_side: 2048 }));

  await pickModel('Fake gen (aspect)');
  expect(screen.queryByTestId('gen-size-long-side')).toBeNull();
  expect(await openSelect(screen.getByTestId('gen-size-aspect'))).toEqual([
    '1:1',
    '3:4',
    '4:3',
    '2:3',
  ]);
});

test('FR-GEN-12 OQ-GEN-11 Tokens default to a transparent background; Maps keep the model default', async () => {
  await setup({ kind: 'token' });
  await waitFor(() => expect(control('background').textContent).toContain('transparent'));
  expect(gen.get().touched).toContain('background'); // sent (FR-RGN-34)
  act(() => projectStore.reset());
  cleanup();
  fake.uninstall();
  await setup({ kind: 'map' });
  await waitFor(() => expect(control('background').textContent).toContain('opaque'));
});

test('FR-GEN-14 the sketch block: None by default, structure/ images by name, badges, Add…, hidden without a sketch input', async () => {
  await setup({
    sketches: [sketch('b-room.png'), sketch('a-room.png'), sketch('c-bad.png', 'corrupt')],
  });
  const block = await screen.findByTestId('gen-sketch');
  await waitFor(() =>
    expect(
      within(block)
        .getAllByTestId('gen-sketch-item')
        .map((e) => e.dataset.recordId),
    ).toEqual(['a-room.png', 'b-room.png', 'c-bad.png']),
  );
  expect(screen.getByTestId('gen-sketch-none').getAttribute('aria-checked')).toBe('true');
  const bad = within(block).getAllByTestId('gen-sketch-item')[2]!;
  expect(bad.hasAttribute('disabled')).toBe(true);
  expect(within(block).getByTestId('gen-sketch-badge').dataset.badge).toBe('corrupt');

  fireEvent.click(within(block).getAllByTestId('gen-sketch-item')[0]!);
  expect(gen.get().sketch).toBe('a-room.png');

  // No native dialog here: Add… falls back to typed paths, copied in through project_folder_add.
  await act(async () => fireEvent.click(screen.getByTestId('gen-sketch-add')));
  fireEvent.change(await screen.findByTestId('gen-sketch-add-paths'), {
    target: { value: 'D:/layouts/crypt.png' },
  });
  await act(async () => fireEvent.click(screen.getByTestId('gen-sketch-add-ok')));
  await waitFor(() => expect(within(block).getAllByTestId('gen-sketch-item')).toHaveLength(4));
  expect(fake.callsOf('project_folder_add').at(-1)).toEqual({
    folder: 'structure',
    paths: ['D:/layouts/crypt.png'],
  });

  await pickModel('Fake gen (aspect)');
  expect(screen.queryByTestId('gen-sketch')).toBeNull();
  expect(screen.getByTestId('gen-sketch-unsupported').textContent).toBe(
    'This model takes no structural sketch',
  );
});

test('FR-GEN-13 the References block resolves for generate; a chosen sketch takes one place in its slot', async () => {
  await setup({ sketches: [sketch('a-room.png')], projectRefs: ['look.png'] });
  await waitFor(() => expect(screen.getByTestId('ref-block-count').textContent).toBe('1 / 4'));
  expect(fake.callsOf('ref_resolve').at(-1)).toMatchObject({
    model_id: 'fake-gen-wh',
    operation: 'generate',
    structure: null,
  });
  fireEvent.click(await screen.findByTestId('gen-sketch-item'));
  await waitFor(() => expect(screen.getByTestId('ref-block-count').textContent).toBe('1 / 3'));
  expect(fake.callsOf('ref_resolve').at(-1)).toMatchObject({ structure: 'a-room.png' });
  fireEvent.click(screen.getByTestId('gen-sketch-none'));
  await waitFor(() => expect(screen.getByTestId('ref-block-count').textContent).toBe('1 / 4'));
});

test('FR-GEN-20 FR-GEN-21 FR-GEN-22 FR-GEN-25 estimate, confirm "New image · W × H", submit through RGN’s runner, tracker badge', async () => {
  await setup({ projectRefs: ['look.png'] });
  await estimated();
  const est = fake.callsOf('gen_job_estimate').length;
  // The prompt never re-estimates (FR-GEN-20).
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'flooded crypt' } });
  await act(() => new Promise((r) => setTimeout(r, 700)));
  expect(fake.callsOf('gen_job_estimate').length).toBe(est);
  // fake-gen-wh's default count is 1 (the fixture is the fake's own, R80).
  expect(screen.getByTestId('gen-panel-estimate').dataset.cost).toBe('1');

  await act(async () => fireEvent.click(screen.getByTestId('gen-panel-submit')));
  const dialog = await screen.findByTestId('rgn-confirm');
  expect(within(dialog).getByTestId('gen-confirm-summary').textContent).toBe(
    'New image · 1520 × 2032',
  );
  expect(within(dialog).getByTestId('rgn-confirm-references').textContent).toContain(
    'with 1 reference',
  );
  await act(async () => fireEvent.click(screen.getByTestId('rgn-confirm-ok')));
  await waitFor(() => expect(screen.queryByTestId('rgn-confirm')).toBeNull());

  const sent = fake.callsOf('gen_job_submit').at(-1)!;
  expect(sent.draft).toMatchObject({
    model_id: 'fake-gen-wh',
    size: { mode: 'grid', cols: 30, rows: 40, pps: 70 },
    structure: null,
    typed_prompt: 'flooded crypt',
    final_prompt: 'flooded crypt',
    controls: {},
  });
  // One active job per project, shared with RGN (FR-GEN-22).
  await waitFor(() =>
    expect(screen.getByTestId('gen-panel-submit-reason').textContent).toBe('A job is running.'),
  );
  act(() => rgnControls().finish());
  const badge = await screen.findByTestId('gen-tracker-badge');
  expect(badge.textContent).toBe('new image · 1520 × 2032');
  expect(screen.getByTestId('rgn-tracker-item').dataset.n).toBe('1');
});

test('FR-GEN-32 Retry from the tracker fills the New image tab, flags a changed sketch, and estimates again', async () => {
  await setup({ sketches: [sketch('a-room.png')] });
  fireEvent.click(await screen.findByTestId('gen-sketch-item'));
  setInt('gen-size-cols', 20);
  await generate('crypt');
  act(() => rgnControls().finish());
  await screen.findByTestId('gen-tracker-badge');

  // Somewhere else meanwhile: Region edit, another prompt, the sketch edited in Explorer.
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'other' } });
  fireEvent.click(screen.getByTestId('gen-sketch-none'));
  fireEvent.click(screen.getAllByTestId('gen-tab')[0]!);
  genControls().changeSketch('a-room.png');

  await act(async () => fireEvent.click(await screen.findByTestId('rgn-job-retry')));
  await act(async () => fireEvent.click(await screen.findByTestId('rgn-job-retry-ask-confirm')));
  await waitFor(() => expect(selectedTab()).toBe('new-image'));
  await waitFor(() =>
    expect(screen.getByTestId<HTMLTextAreaElement>('prm-block-prompt').value).toBe('crypt'),
  );
  expect(fake.callsOf('gen_job_retry_draft')).toHaveLength(1);
  expect(fake.callsOf('rgn_job_retry_draft')).toHaveLength(0);
  expect(gen.get().size).toMatchObject({ cols: 20 });
  expect(gen.get().sketch).toBe('a-room.png');
  expect((await screen.findByTestId('gen-sketch-flag')).textContent).toBe('changed since 001');
  expect(screen.getByTestId('gen-panel-info').textContent).toContain('filled from the job');
  await estimated();
});

test('FR-GEN-19 a saved model the list no longer offers falls back to the first one, with a notice', async () => {
  // A draft from before its model left the list (GPT Image 2, removed 2026-11-11).
  await setup({
    draft: {
      model_id: 'model_openai-gpt-image-2',
      controls: { quality: 'high' },
      seed: null,
      size: null,
      structure: null,
      references: null,
      typed_prompt: 'swamp',
    },
  });
  const first = gen.get().models[0]!.id;
  expect(gen.get().modelId).toBe(first);
  expect(gen.get().notices).toContain(
    'The saved model isn’t available; the first one is selected.',
  );
  expect(gen.get().values.quality).toBeUndefined();
  expect(fake.callsOf('provider_get_capabilities').map((c) => c.model_id)).not.toContain(
    'model_openai-gpt-image-2',
  );
});

test('FR-GEN-19 draft.generate is saved after an edit and restored on open', async () => {
  await setup({
    draft: {
      model_id: 'fake-gen-aspect',
      controls: {},
      seed: 7,
      size: { mode: 'grid', cols: 12, rows: 16, pps: 64 },
      structure: null,
      references: null,
      typed_prompt: 'swamp',
    },
  });
  expect(gen.get().modelId).toBe('fake-gen-aspect');
  expect(screen.getByTestId<HTMLInputElement>('gen-size-cols').value).toBe('12');
  expect(screen.getByTestId<HTMLTextAreaElement>('prm-block-prompt').value).toBe('swamp');
  expect(screen.getByTestId<HTMLInputElement>('gen-panel-seed-value').value).toBe('7');

  setInt('gen-size-rows', 18);
  await waitFor(() => expect(fake.callsOf('project_put_draft').length).toBe(1), { timeout: 4000 });
  expect(fake.callsOf('project_put_draft')[0]).toEqual({
    project_id: expect.any(String),
    draft: {
      generate: {
        model_id: 'fake-gen-aspect',
        controls: {},
        seed: 7,
        size: { mode: 'grid', cols: 12, rows: 18, pps: 64 },
        structure: null,
        references: null,
        typed_prompt: 'swamp',
      },
    },
  });
});

test('FR-GEN-34 read-only: the tab is shown, no estimate, Generate disabled with the reason', async () => {
  await setup({ readOnly: true });
  expect(screen.getByTestId('gen-panel-readonly')).toBeTruthy();
  expect(screen.getByTestId('gen-panel-estimate').dataset.status).toBe('idle');
  expect(screen.getByTestId<HTMLButtonElement>('gen-panel-submit').disabled).toBe(true);
  expect(screen.getByTestId('gen-panel-submit-reason').textContent).toBe(
    'The project is read-only.',
  );
  expect(fake.callsOf('gen_job_estimate')).toHaveLength(0);
  // Walk L3: with no estimate the unit is still the provider's ("fake"), never "CU".
  await waitFor(() => expect(screen.getByTestId('gen-panel-spend').textContent).toContain('fake'));
  expect(screen.getByTestId('gen-panel-spend').textContent).not.toContain('CU');
});

test('FR-GEN-20 FR-GEN-21 a moved project folder blocks Generate and estimates, and closes the confirm', async () => {
  await setup();
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'crypt' } });
  await estimated();
  const button = () => screen.getByTestId<HTMLButtonElement>('gen-panel-submit');
  await waitFor(() => expect(button().disabled).toBe(false));
  await act(async () => fireEvent.click(button()));
  await screen.findByTestId('rgn-confirm');

  act(() => projectStore.noteFolderMoved()); // another feature's call found it moved
  await waitFor(() => expect(screen.queryByTestId('rgn-confirm')).toBeNull());
  expect(button().disabled).toBe(true);
  expect(screen.getByTestId('gen-panel-submit-reason').textContent).toBe(
    'The project folder was moved or renamed. Reopen it from home to generate.',
  );
  expect(gen.get().estimate.status).toBe('idle');
  const before = fake.callsOf('gen_job_estimate').length;
  act(() => gen.setValue('num_samples', 3));
  await act(() => new Promise((r) => setTimeout(r, 600)));
  expect(fake.callsOf('gen_job_estimate')).toHaveLength(before);

  // The next save that goes through says the folder is back.
  mockWindow().__pfMockHandlers.project_save_revision = () => ({
    id: 'r1',
    seq: 1,
    created_at: '2026-12-22T10:00:00Z',
  });
  await act(() => projectStore.save());
  await estimated();
  await waitFor(() => expect(button().disabled).toBe(false));
  expect(fake.callsOf('gen_job_estimate')).toHaveLength(before + 1);
});

test('FR-GEN-20 a New image estimate that finds the folder moved blocks Generate', async () => {
  await setup();
  mockWindow().__pfMockHandlers.gen_job_estimate = () =>
    Promise.reject({ code: 'not_found', message: 'gone', detail: { reason: 'folder_moved' } });
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'crypt' } });
  act(() => gen.setValue('num_samples', 3));
  await waitFor(
    () =>
      expect(screen.getByTestId('gen-panel-submit-reason').textContent).toMatch(
        /^The project folder was moved/,
      ),
    { timeout: 4000 },
  );
});

test('walk L2 FR-GEN-14 the sketch list follows structure/ changes (the project panel ⟳, focus, Add)', async () => {
  await setup({ sketches: [sketch('a-room.png')] });
  await waitFor(() => expect(screen.getAllByTestId('gen-sketch-item')).toHaveLength(1));
  // Copied in with Explorer, then ⟳ on the project panel's Structure folder.
  (fake.structure as unknown[]).push(sketch('b-hall.png'));
  act(() => projectStore.folderChanged('structure'));
  await waitFor(() => expect(screen.getAllByTestId('gen-sketch-item')).toHaveLength(2));
  // Another folder changing doesn't reload the sketches.
  const lists = fake.callsOf('project_folder_list').length;
  act(() => projectStore.folderChanged('references'));
  await act(() => new Promise((r) => setTimeout(r, 50)));
  expect(fake.callsOf('project_folder_list').length).toBe(lists);
});

test('walk L4 FR-GEN-19 notices name the control, and a model switch or a submit clears stale ones', async () => {
  await setup();
  act(() => gen.setValue('num_samples', 3));
  await pickModel('Fake gen (aspect)');
  await waitFor(() =>
    expect(gen.get().notices).toContain(
      '“num samples” isn’t a setting of this model, so it was dropped.',
    ),
  );
  await pickModel('Fake gen (wh)');
  expect(gen.get().notices).toEqual([]);
  act(() => projectStore.setTrashNotice({ at: 'tracker', text: '2 candidates discarded' }));
  await generate('crypt');
  expect(gen.get().notices).toEqual([]);
  expect(gen.get().info).toBeNull();
  expect(projectStore.get().trashNotice).toBeNull();
});

test('walk L7 Radix tips (no native title) and a sketch hint that fits the kind', async () => {
  await setup({ kind: 'token' });
  const panel = screen.getByTestId('gen-panel');
  expect(panel.querySelectorAll('[title]')).toHaveLength(0);
  expect(screen.getByTestId('gen-panel-submit').closest('[data-tooltip]')).toBeTruthy();
  if (screen.queryByTestId('gen-sketch-hint'))
    expect(screen.getByTestId('gen-sketch-hint').textContent).not.toContain('map');
});

test('R84 FR-GEN-21 the confirm dialog names the sketch: "with a sketch and N references"', async () => {
  await setup({ sketches: [sketch('a-room.png')], projectRefs: ['look.png'] });
  fireEvent.click(await screen.findByTestId('gen-sketch-item'));
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'crypt' } });
  await estimated();
  await act(async () => fireEvent.click(screen.getByTestId('gen-panel-submit')));
  const dialog = await screen.findByTestId('rgn-confirm');
  expect(within(dialog).getByTestId('rgn-confirm-references').textContent?.trim()).toBe(
    'with a sketch and 1 reference',
  );
});

test('BL-40 a project just made by Generate new… opens focused on Generate when no prompt is needed', async () => {
  const noPrompt = {
    ...GEN_WH,
    prompt_required: false,
    controls: GEN_WH.controls.map((c) => (c.role === 'prompt' ? { ...c, required: false } : c)),
  };
  gen.focusOnOpen();
  await setup({
    gen: { capabilities: { 'fake-gen-wh': noPrompt, 'fake-gen-aspect': GEN_ASPECT } },
  });
  await waitFor(() => expect(document.activeElement).toBe(screen.getByTestId('gen-panel-submit')), {
    timeout: 4000,
  });
  // Once only: a later open doesn't steal the focus.
  expect(gen.focusRequested()).toBe(false);
});

const mockWindow = () =>
  window as unknown as {
    __pfMockHandlers: Record<string, (i: Record<string, unknown>) => unknown>;
    __pfMockSnapshot: Record<string, unknown>;
  };
const PROJECT_B = '01JPROJECTB000000000000000';

test('FR-PRJ-19 R97 a New image edit still waiting for its save is written on close and on project switch', async () => {
  await setup();
  const order = () =>
    fake.calls.map((c) => c.cmd).filter((c) => c === 'project_put_draft' || c === 'project_close');

  // Close inside the 2 s debounce: the edit is saved first, not dropped.
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'sunken temple' } });
  await act(() => projectStore.close());
  expect(order()).toEqual(['project_put_draft', 'project_close']);
  expect(fake.callsOf('project_put_draft')[0]).toMatchObject({
    draft: { generate: { typed_prompt: 'sunken temple' } },
  });

  // Switch to another project the same way.
  await act(() => projectStore.open(PROJECT_DIR));
  await waitFor(() => expect(gen.get().fit).not.toBeNull());
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'sunken hall' } });
  mockWindow().__pfMockSnapshot.project_id = PROJECT_B;
  await act(() => projectStore.open('C:/pf-test/library/Maps/other'));
  expect(order()).toEqual([
    'project_put_draft',
    'project_close',
    'project_put_draft',
    'project_close',
  ]);
  expect(fake.callsOf('project_put_draft')[1]).toMatchObject({
    draft: { generate: { typed_prompt: 'sunken hall' } },
  });
});

test('FR-PRJ-23 FR-PRJ-19 a save right after a New image edit writes the draft before the revision', async () => {
  await setup();
  mockWindow().__pfMockHandlers.project_save_revision = () => ({
    id: 'r1',
    seq: 1,
    created_at: '2026-12-22T10:00:00Z',
  });
  const order = () =>
    fake.calls
      .map((c) => c.cmd)
      .filter((c) => c === 'project_put_draft' || c === 'project_save_revision');
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'sunken temple' } });
  await act(() => projectStore.save());
  expect(order()).toEqual(['project_put_draft', 'project_save_revision']);
  expect(fake.callsOf('project_put_draft')[0]).toMatchObject({
    draft: { generate: { typed_prompt: 'sunken temple' } },
  });

  // A failed write: no revision, and the next save writes it again.
  mockWindow().__pfMockHandlers.project_put_draft = () => {
    throw { code: 'io', message: 'disk full' };
  };
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'sunken hall' } });
  await act(() => projectStore.save());
  expect(projectStore.get().save).toMatchObject({ kind: 'failed', code: 'io' });
  await act(() => projectStore.save());
  expect(order().slice(2)).toEqual(['project_put_draft', 'project_put_draft']);
});

test('FR-PRJ-19 a New image write queued behind a slow one is dropped when another project opened meanwhile, and the slow one’s refusal shows no error there', async () => {
  await setup();
  let release!: () => void;
  const gate = new Promise<void>((r) => (release = r));
  let closed!: () => void;
  Object.assign(mockWindow().__pfMockHandlers, {
    // The core has the other project open when the write gets its turn.
    project_put_draft: () =>
      gate.then(() =>
        Promise.reject({ code: 'unknown_id', message: 'not open', field: 'project_id' }),
      ),
    project_close: () => new Promise<void>((r) => (closed = r)),
  });
  const mine = projectStore.get().project!.project_id;
  const opening = projectStore.open('C:/pf-test/library/Maps/other');
  await act(() => new Promise((r) => setTimeout(r, 0)));
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  for (const value of ['sunken', 'sunken temple']) {
    fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value } });
    await act(() => vi.advanceTimersByTimeAsync(2000));
  }
  vi.useRealTimers();
  mockWindow().__pfMockSnapshot.project_id = PROJECT_B;
  closed();
  await act(() => opening);
  await waitFor(() => expect(projectStore.get().project?.project_id).toBe(PROJECT_B));
  release();
  await act(() => new Promise((r) => setTimeout(r, 0)));
  expect(fake.callsOf('project_put_draft')).toMatchObject([
    { project_id: mine, draft: { generate: { typed_prompt: 'sunken' } } },
  ]);
  expect(projectStore.get().save.kind).toBe('saved');
});

test('FR-GEN-19 R97 a late model list of the previous project never lands in the next one', async () => {
  let release: (v: unknown) => void = () => undefined;
  polyfillRadix();
  fake = mockGenCore();
  const h = mockWindow().__pfMockHandlers;
  const list = h.provider_list_models!;
  let first = true;
  h.provider_list_models = (i) => {
    if (!first || i.operation !== 'generate') return list(i);
    first = false;
    // Project A's answer comes late, and lists only the aspect model.
    return new Promise((r) => (release = r)).then(() => ({
      models: [{ id: 'fake-gen-aspect', name: 'Fake gen (aspect)', operations: ['generate'] }],
      stale: false,
    }));
  };
  generateTab.openNextWith('new-image');
  await act(() => projectStore.open(PROJECT_DIR));
  render(
    <Tooltip.Provider>
      <GeneratePanel />
    </Tooltip.Provider>,
  );
  await waitFor(() => expect(gen.get().modelsLoading).toBe(true));
  // Project B opens and loads its own list.
  mockWindow().__pfMockSnapshot.project_id = PROJECT_B;
  generateTab.openNextWith('new-image');
  await act(() => projectStore.open('C:/pf-test/library/Maps/other'));
  await waitFor(() => expect(gen.get().projectId).toBe(PROJECT_B));
  await waitFor(() => expect(gen.get().fit).not.toBeNull());
  expect(gen.get().modelId).toBe('fake-gen-wh');
  await act(async () => release(null));
  await act(() => new Promise((r) => setTimeout(r, 50)));
  expect(gen.get().models.map((m) => m.id)).toEqual(['fake-gen-wh', 'fake-gen-aspect']);
  expect(gen.get().modelId).toBe('fake-gen-wh');
  expect(gen.get().notices).toEqual([]);
});

test('R109 FR-PRJ-19 a second close while the close-time save runs waits for it', async () => {
  await setup();
  let release!: () => void;
  const gate = new Promise<void>((r) => (release = r));
  mockWindow().__pfMockHandlers.project_put_draft = async () => {
    await gate;
    return { seq: 9 };
  };
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: 'sunken temple' } });
  let first!: Promise<void>;
  let second!: Promise<void>;
  act(() => {
    // The window X, then ← Home at once.
    first = projectStore.close();
    second = projectStore.close();
  });
  await act(() => new Promise((r) => setTimeout(r, 0)));
  expect(fake.callsOf('project_put_draft')).toHaveLength(1);
  expect(fake.callsOf('project_close'), 'no close before the save lands').toHaveLength(0);
  release();
  await act(() => Promise.all([first, second]));
  expect(fake.callsOf('project_close').length).toBeGreaterThan(0);
  expect(projectStore.get().project).toBeNull();
});
