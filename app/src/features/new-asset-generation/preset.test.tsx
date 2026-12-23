// Presets on the New image tab, on the mocked core (token-item-presets §13 Vitest): applying,
// the label, a model change, Retry, No preset, saving, read-only, late answers and failures.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { Tooltip } from 'radix-ui';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import type { ExportSettingsInput, Preset } from '../../api';
import type { FakeTauri } from '../../api/mocks/tauri';
import { generateTab } from '../../shared/generateTabs';
import { projectStore } from '../../store/project';
import { regionEditFeature } from '../region-edit';
import { newAssetGenerationFeature } from '.';
import { gen } from './store';
import { mockGenCore, polyfillRadix, PROJECT_DIR, type GenSetup } from './testUtils';

type Rec = Record<string, unknown>;
type By = 'user' | 'apply';

const ex = vi.hoisted(() => ({
  calls: [] as [string, Record<string, unknown>][],
  fail: null as unknown,
  listeners: new Set<(p: string, s: never, by: 'user' | 'apply') => void>(),
}));
vi.mock('../export', async (original) => ({
  ...(await original<typeof import('../export')>()),
  applyExportSettings: async (projectId: string, patch: Record<string, unknown>) => {
    if (ex.fail) throw ex.fail;
    ex.calls.push([projectId, patch]);
    for (const l of ex.listeners)
      l(
        projectId,
        { grid: { mode: 'px' }, target_px_per_square: null, format: 'png', ...patch } as never,
        'apply',
      );
  },
  onExportSettings: (l: (p: string, s: never, by: 'user' | 'apply') => void) => {
    ex.listeners.add(l);
    return () => ex.listeners.delete(l);
  },
}));

const GeneratePanel = regionEditFeature.slots.right!;
const PROJECT = '01JPROJECT0000000000000000';
const TOP_DOWN = 'builtin:token-top-down';
const PORTRAIT = 'builtin:token-portrait';
let fake: FakeTauri;

const handlers = () =>
  (window as unknown as { __pfMockHandlers: Record<string, (i: Rec) => unknown> }).__pfMockHandlers;
const mine = (patch: Partial<Preset> & Pick<Preset, 'values'>): Preset => ({
  id: '01JINKTOKENS00000000000000',
  kind: 'token',
  name: 'Ink tokens',
  builtin: false,
  ...patch,
});

async function setup(opts: GenSetup = {}) {
  polyfillRadix();
  expect(newAssetGenerationFeature.prefix).toBe('gen'); // registers the tab
  fake = mockGenCore({ kind: 'token', noImage: true, ...opts });
  handlers().export_get_settings = () => ({
    grid: { mode: 'px', source_px_per_square: null },
    source_px_per_square: null,
    target_px_per_square: 140,
    format: 'png',
  });
  projectStore.reset();
  generateTab.openNextWith('new-image');
  await act(() => projectStore.open(PROJECT_DIR));
  render(
    <Tooltip.Provider>
      <GeneratePanel />
    </Tooltip.Provider>,
  );
  await waitFor(() => expect(gen.get().evaluation).not.toBeNull());
  await waitFor(() => expect(gen.get().fit).not.toBeNull());
}

const pick = (id: string, name = id) => act(() => gen.pickPreset({ id, name }));
const pickModel = async (id: string) => {
  await act(() => gen.pickModel(id));
  await settled();
};
/** The label's own answers are in (a re-resolve runs after the model's controls). */
const settled = () => act(() => new Promise((r) => setTimeout(r, 30)));
const notices = () => screen.queryAllByTestId('pre-row-notice').map((n) => n.dataset.code);
const rowText = () => screen.getByTestId('pre-row-select').textContent;
const userExport = (patch: Partial<ExportSettingsInput>) =>
  act(async () => {
    const s = { grid: { mode: 'px' }, target_px_per_square: 140, format: 'png', ...patch };
    for (const l of ex.listeners) l(PROJECT, s as never, 'user' as By);
  });
const drafts = () =>
  fake.callsOf('project_put_draft').map((i) => (i.draft as { generate: Rec }).generate);
/** Closing writes a draft that waits (FR-PRJ-19). */
const savedDraft = async () => {
  await act(() => projectStore.close());
  return drafts().at(-1);
};
const setupOf = () => {
  const { preset, modelId, values, touched, size, fit, promptHelpers, caps } = gen.get();
  return { preset, modelId, values, touched, size, fit, promptHelpers, caps };
};
async function menu(item: string) {
  fireEvent.pointerDown(screen.getByTestId('pre-row-menu'), { button: 0, pointerType: 'mouse' });
  fireEvent.click(await screen.findByTestId(`pre-row-menu-${item}`));
}
/** Holds a command's answers; `release` lets the nth one go. */
function hold(cmd: string) {
  const real = handlers()[cmd]!;
  const waiting: (() => void)[] = [];
  handlers()[cmd] = async (i) => {
    const out = await real(i);
    await new Promise<void>((r) => waiting.push(r));
    return out;
  };
  return { waiting, stop: () => (handlers()[cmd] = real) };
}

beforeEach(() => {
  ex.calls.length = 0;
  ex.fail = null;
});
afterEach(() => {
  act(() => projectStore.reset());
  cleanup();
  fake?.uninstall();
  generateTab.select('region');
});

describe('applying', () => {
  test('FR-PRE-05 FR-PRE-06 one apply is one store update, one export change and one draft save', async () => {
    await setup();
    const updates: ReturnType<typeof setupOf>[] = [];
    const before = setupOf();
    const off = gen.subscribe(() => updates.push(setupOf()));
    await pick(TOP_DOWN, 'Token, top-down');
    off();
    const labelled = updates.findIndex((u) => u.preset);
    // Nothing of the preset shows before the label does, and everything does with it.
    for (const u of updates.slice(0, labelled)) expect(u).toEqual(before);
    expect(updates[labelled]).toMatchObject({
      preset: { id: TOP_DOWN, name: 'Token, top-down', changed: false },
      promptHelpers: ['builtin:token-single', 'builtin:no-text'],
      size: { mode: 'ratio', aspect: '1:1', long_side: 1024 },
      values: { background: 'transparent' },
    });
    expect(updates[labelled]!.touched).toContain('background');
    expect(ex.calls).toEqual([
      [PROJECT, { target_px_per_square: 140, format: 'png', creature_size: 1 }],
    ]);
    expect(rowText()).toContain('Token, top-down');
    expect(screen.getByTestId('pre-row-summary').textContent).toBe(
      '2 helpers · 1:1 · transparent · 140 px per square PNG',
    );
    expect(notices()).toEqual(['creature_size_set']);
    expect(fake.callsOf('gen_job_submit')).toHaveLength(0);
    const n = drafts().length;
    expect(await savedDraft()).toMatchObject({
      preset: { id: TOP_DOWN, name: 'Token, top-down', changed: false },
      prompt_helpers: ['builtin:token-single', 'builtin:no-text'],
      controls: { background: 'transparent' },
    });
    expect(drafts()).toHaveLength(n + 1);
  });

  test('FR-PRE-05 the typed prompt, seed and other controls stay; the estimate has no label (FR-PRE-14)', async () => {
    await setup();
    act(() => {
      gen.setPrompt('an ogre');
      gen.setSeedMode('pinned');
      gen.setSeed(7);
      gen.setValue('num_samples', 3);
    });
    await pick(TOP_DOWN);
    expect(gen.get()).toMatchObject({ prompt: 'an ogre', seed: 7, seedMode: 'pinned' });
    expect(gen.get().values.num_samples).toBe(3);
    await waitFor(() => expect(fake.callsOf('gen_job_estimate').length).toBeGreaterThan(0), {
      timeout: 3000,
    });
    for (const i of fake.callsOf('gen_job_estimate')) expect(i.draft).not.toHaveProperty('preset');
  });

  test('FR-PRE-05 the notices of a new apply replace the old ones', async () => {
    await setup({
      pre: {
        presets: [
          mine({ values: { helpers: [{ id: '01JGONE0000000000000000000', label: 'Ink' }] } }),
        ],
      },
    });
    await pick('01JINKTOKENS00000000000000');
    expect(notices()).toEqual(['helper_missing']);
    expect(screen.getByTestId('pre-row-notice').textContent).toContain('Ink');
    await pick(PORTRAIT);
    expect(notices()).toEqual(['creature_size_set']);
  });

  test('FR-PRE-10 the picked packs become the preset’s; the project’s own references stay', async () => {
    await setup({ projectRefs: ['hero.png'] });
    const packs = (await handlers().ref_list_packs!({})) as { pack_id: string; name: string }[];
    const [a, b] = packs.filter((p) => p.pack_id);
    handlers().pre_resolve = () => ({
      model_id: 'fake-gen-wh',
      values: { packs: [{ pack_id: b!.pack_id, name: b!.name }] },
      notices: [],
    });
    await waitFor(() => expect(screen.queryAllByTestId('ref-block-group')).toHaveLength(1));
    await pick(TOP_DOWN);
    await waitFor(() =>
      expect(screen.getAllByTestId('ref-block-group').map((g) => g.dataset.recordId)).toEqual([
        'project',
        b!.pack_id,
      ]),
    );
    expect(gen.get().preset?.changed).toBe(false);
    const refs = (await savedDraft())!.references as { packs: Rec[]; items: { key: string }[] };
    expect(refs.packs).toEqual([{ pack_id: b!.pack_id, name: b!.name }]);
    expect(refs.items.map((i) => i.key)).toContain('project:hero.png');
    expect(a!.pack_id).not.toBe(b!.pack_id);
  });

  test('FR-PRE-11 a preset’s model is selected with the rest, and one that isn’t offered leaves the model', async () => {
    const values = { shape: { aspect: '4:5', long_side: 1024 }, model_id: 'fake-gen-aspect' };
    await setup({
      pre: {
        presets: [
          mine({ values }),
          mine({ id: '01JOLD', name: 'Old', values: { ...values, model_id: 'gone' } }),
        ],
      },
    });
    await pick('01JOLD', 'Old');
    expect(gen.get().modelId).toBe('fake-gen-wh');
    expect(notices()).toEqual(['model_missing']);
    expect(gen.get().size).toMatchObject({ aspect: '4:5' });
    await pick('01JINKTOKENS00000000000000', 'Ink tokens');
    expect(gen.get()).toMatchObject({ modelId: 'fake-gen-aspect', capsLoading: false });
    expect(gen.get().caps?.model_id).toBe('fake-gen-aspect');
    expect(gen.get().size).toMatchObject({ aspect: '3:4' });
    expect(notices()).toEqual(['ratio_changed']);
    expect(screen.getByTestId('pre-row-summary').textContent).toBe('Fake gen (aspect) · 3:4');
  });

  test.each([
    ['pre_resolve', 'fake-gen-wh'],
    ['provider_get_capabilities', 'fake-gen-aspect'],
    ['gen_controls_evaluate', 'fake-gen-aspect'],
    ['gen_size_fit', 'fake-gen-aspect'],
    ['the export settings', 'fake-gen-aspect'],
  ])('FR-PRE-06 FR-PRE-24 when %s fails, nothing is applied', async (cmd, model_id) => {
    await setup({
      pre: {
        presets: [
          mine({
            values: {
              helpers: [],
              shape: { aspect: '2:3', long_side: 512 },
              model_id,
              export: { target_px_per_square: 70, format: 'webp' },
            },
          }),
        ],
      },
    });
    const before = setupOf();
    const error = { code: 'io', message: 'broken' };
    if (cmd === 'the export settings') ex.fail = error;
    else {
      const real = handlers()[cmd]!;
      // The mock's resolve asks the same commands; only the window's own call fails.
      if (cmd === 'pre_resolve') handlers()[cmd] = () => Promise.reject(error);
      else {
        const resolve = handlers().pre_resolve!;
        handlers().pre_resolve = async (i) => {
          const out = await resolve(i);
          handlers()[cmd] = (x) =>
            cmd !== 'provider_get_capabilities' || x.model_id === model_id
              ? Promise.reject(error)
              : real(x);
          return out;
        };
      }
    }
    await pick('01JINKTOKENS00000000000000', 'Ink tokens');
    expect(setupOf()).toEqual(before);
    expect(gen.get().presetPending).toBeNull();
    expect(ex.calls).toEqual([]);
    expect(screen.getByTestId('pre-row-error').textContent).toContain(
      '“Ink tokens” wasn’t applied',
    );
    await act(() => projectStore.close());
    expect(drafts()).toEqual([]);
  });

  test('FR-PRE-05 picks A, then B: B wins, also when A answers last', async () => {
    await setup();
    const held = hold('pre_resolve');
    let a: Promise<void>, b: Promise<void>;
    act(() => {
      a = gen.pickPreset({ id: TOP_DOWN, name: 'A' });
      b = gen.pickPreset({ id: PORTRAIT, name: 'B' });
    });
    await waitFor(() => expect(held.waiting).toHaveLength(2));
    held.waiting[1]!();
    await act(() => b);
    held.waiting[0]!();
    await act(() => a);
    expect(gen.get().preset).toMatchObject({ id: PORTRAIT, name: 'B' });
    expect(gen.get().promptHelpers).toEqual(['builtin:token-portrait', 'builtin:no-text']);
    expect(ex.calls).toHaveLength(1);
  });

  test('R85 R86 FR-PRE-05 a project closed or switched meanwhile gets nothing from the old one', async () => {
    await setup();
    const held = hold('pre_resolve');
    let a: Promise<void>;
    act(() => {
      a = gen.pickPreset({ id: TOP_DOWN, name: 'A' });
    });
    await waitFor(() => expect(held.waiting).toHaveLength(1));
    await act(() => projectStore.close());
    const open = handlers().project_open!;
    handlers().project_open = (i) => ({ ...(open(i) as Rec), project_id: '01JOTHER' });
    await act(() => projectStore.open(PROJECT_DIR));
    await waitFor(() => expect(gen.get().projectId).toBe('01JOTHER'));
    held.waiting[0]!();
    await act(() => a);
    await settled();
    expect(gen.get()).toMatchObject({ preset: null, presetPending: null, promptHelpers: null });
    expect(ex.calls).toEqual([]);
  });

  test('FR-PRE-05 a control the user changes while the preset is worked out keeps the change', async () => {
    await setup();
    const held = hold('pre_resolve');
    let a: Promise<void>;
    act(() => {
      a = gen.pickPreset({ id: TOP_DOWN, name: 'A' });
    });
    await waitFor(() => expect(held.waiting).toHaveLength(1));
    held.stop();
    act(() => gen.setValue('num_samples', 4));
    held.waiting[0]!();
    await act(() => a);
    expect(gen.get().values).toMatchObject({ num_samples: 4, background: 'transparent' });
    expect(gen.get().preset?.changed).toBe(false);
  });

  test('FR-PRE-11 a model the user picks meanwhile wins over the preset’s own model', async () => {
    const own = mine({ values: { helpers: [], model_id: 'fake-gen-wh' } });
    await setup({ pre: { presets: [own] } });
    const held = hold('pre_resolve');
    let a: Promise<void>;
    act(() => {
      a = gen.pickPreset({ id: own.id, name: own.name });
    });
    await waitFor(() => expect(held.waiting).toHaveLength(1));
    await pickModel('fake-gen-aspect');
    held.waiting[0]!();
    await act(() => a);
    expect(gen.get()).toMatchObject({
      modelId: 'fake-gen-aspect',
      preset: null,
      presetPending: null,
      promptHelpers: null,
    });
    expect(ex.calls).toEqual([]);
    expect(screen.getByTestId('pre-row-error').textContent).toBe(
      '“Ink tokens” wasn’t applied. You picked another model.',
    );
  });

  test('FR-PRE-13 a preset without a model is applied for the model picked meanwhile', async () => {
    await setup();
    const held = hold('pre_resolve');
    let a: Promise<void>;
    act(() => {
      a = gen.pickPreset({ id: TOP_DOWN, name: 'A' });
    });
    await waitFor(() => expect(held.waiting).toHaveLength(1));
    held.stop();
    await pickModel('fake-gen-aspect');
    held.waiting[0]!();
    await act(() => a);
    expect(gen.get()).toMatchObject({ modelId: 'fake-gen-aspect', preset: { id: TOP_DOWN } });
    expect(notices()).toEqual(['background_unavailable', 'creature_size_set']);
  });

  test('FR-PRE-12 Generate waits while a preset is being applied', async () => {
    await setup();
    const held = hold('pre_resolve');
    let a: Promise<void>;
    act(() => {
      a = gen.pickPreset({ id: TOP_DOWN, name: 'A' });
    });
    expect(screen.getByTestId('gen-panel-submit-reason').textContent).toBe('Applying the preset…');
    await waitFor(() => expect(held.waiting).toHaveLength(1));
    held.waiting[0]!();
    await act(() => a);
    expect(gen.get().presetPending).toBeNull();
  });
});

describe('the label', () => {
  const edits: [string, () => unknown][] = [
    ['a helper', () => gen.setPromptHelpers(['builtin:no-text'])],
    ['the aspect', () => gen.setRatio({ aspect: '2:3' })],
    ['the long side', () => gen.setRatio({ long_side: 512 })],
    ['the background', () => gen.setValue('background', 'opaque')],
  ];
  test.each(edits)('FR-PRE-12 editing %s makes it changed', async (_, edit) => {
    await setup();
    await pick(TOP_DOWN, 'Token, top-down');
    expect(rowText()).not.toContain('changed');
    await act(async () => void edit());
    expect(rowText()).toContain('Token, top-down · changed');
    expect((await savedDraft())!.preset).toEqual({
      id: TOP_DOWN,
      name: 'Token, top-down',
      changed: true,
    });
  });

  test('FR-PRE-12 the target and the format of the Export panel count, its other settings don’t', async () => {
    await setup();
    await pick(TOP_DOWN);
    await userExport({ grid: { mode: 'px', source_px_per_square: 50 }, keep_alpha: false });
    expect(gen.get().preset?.changed).toBe(false);
    await userExport({ format: 'webp' });
    expect(gen.get().preset?.changed).toBe(true);
    await pick(TOP_DOWN);
    expect(gen.get().preset?.changed).toBe(false);
    await userExport({ target_px_per_square: null });
    expect(gen.get().preset?.changed).toBe(true);
  });

  test('FR-PRE-12 a target set after a full-resolution preset counts; on an item preset none does', async () => {
    await setup();
    // The core lists a full-resolution preset without its target.
    const full = await handlers().pre_save!({
      kind: 'token',
      name: 'Full',
      values: { export: { target_px_per_square: null, format: 'png' } },
    });
    await pick((full as Preset).id);
    expect(ex.calls.at(-1)![1]).toEqual({ target_px_per_square: null, format: 'png' });
    expect(screen.getByTestId('pre-row-summary').textContent).toBe('full resolution PNG');
    await userExport({ target_px_per_square: 140 });
    expect(gen.get().preset?.changed).toBe(true);
    act(() => projectStore.reset());
    cleanup();
    fake.uninstall();
    await setup({ kind: 'item' });
    await pick('builtin:item-icon');
    await userExport({ target_px_per_square: 70 });
    expect(gen.get().preset?.changed).toBe(false);
  });

  test('FR-PRE-12 picking or removing a pack counts only if the preset holds packs; ticks never do', async () => {
    const pack = async () =>
      ((await handlers().ref_list_packs!({})) as { pack_id: string; name: string }[]).find(
        (p) => p.pack_id,
      )!;
    await setup({ projectRefs: ['hero.png'] });
    const p = await pack();
    const own = mine({ values: { packs: [{ pack_id: p.pack_id, pack_name: p.name }] } });
    await handlers().pre_save!({ kind: 'token', name: own.name, values: own.values });
    await pick(TOP_DOWN);
    // Not a group of Token, top-down.
    fireEvent.click(await screen.findByTestId('ref-block-pack-picker'));
    const options = await screen.findAllByTestId('ref-block-pack-option');
    const option = options.find((o) => o.dataset.disabled !== 'true')!;
    fireEvent.click(within(option).getByRole('checkbox'));
    await settled();
    expect(gen.get().preset?.changed).toBe(false);

    const id = (window as unknown as { __pfPreMock: { items: Preset[] } }).__pfPreMock.items[0]!.id;
    await pick(id, own.name);
    await settled();
    fireEvent.click(screen.getAllByTestId('ref-block-item-check')[0]!);
    await settled();
    expect(gen.get().preset).toMatchObject({ id, changed: false });
    fireEvent.click(screen.getByTestId('ref-block-pack-unpick'));
    await settled();
    expect(gen.get().preset).toMatchObject({ id, changed: true });
  });

  test('FR-PRE-12 other edits, and a group the preset doesn’t hold, leave it unchanged', async () => {
    await setup({ pre: { presets: [mine({ values: { background: 'opaque' } })] } });
    await pick('01JINKTOKENS00000000000000');
    await act(async () => {
      gen.setPrompt('ogre');
      gen.setValue('num_samples', 2);
      gen.setSeedMode('pinned');
      gen.setPromptHelpers([]);
      gen.setRatio({ aspect: '2:3' });
    });
    expect(gen.get().preset?.changed).toBe(false);
  });

  test('FR-PRE-12 opening a project applies nothing and changes no label; an edit then does', async () => {
    const preset = { id: TOP_DOWN, name: 'Token, top-down', changed: false };
    await setup({
      draft: {
        model_id: 'fake-gen-wh',
        controls: { background: 'transparent' },
        size: { mode: 'ratio', aspect: '1:1', long_side: 4096 }, // over the model's limit
        typed_prompt: 'ogre',
        prompt_helpers: ['builtin:token-single', 'builtin:no-text'],
        preset,
      },
    });
    await settled();
    expect(gen.get().size).toMatchObject({ long_side: 2048 });
    expect(gen.get().preset).toEqual(preset);
    expect(fake.callsOf('pre_resolve')).toHaveLength(0);
    expect(drafts()).toEqual([]);
    await userExport({ target_px_per_square: 70 });
    expect(gen.get().preset?.changed).toBe(true);
  });

  test('FR-PRE-12 BL-80 a model that can’t be loaded wipes neither the label nor the saved values', async () => {
    const preset = { id: TOP_DOWN, name: 'Token, top-down', changed: false };
    const draft = { model_id: 'fake-gen-wh', controls: { background: 'opaque' }, preset };
    polyfillRadix();
    fake = mockGenCore({ kind: 'token', noImage: true, draft });
    handlers().provider_get_capabilities = () =>
      Promise.reject({ code: 'provider', message: 'unavailable' });
    generateTab.openNextWith('new-image');
    await act(() => projectStore.open(PROJECT_DIR));
    render(
      <Tooltip.Provider>
        <GeneratePanel />
      </Tooltip.Provider>,
    );
    await waitFor(() => expect(gen.get().capsError).not.toBeNull());
    expect(screen.getByTestId<HTMLButtonElement>('pre-row-select').disabled).toBe(true);
    expect(screen.getByTestId('pre-row-blocked').textContent).toContain('none could be loaded');
    act(() => gen.setPrompt('ogre'));
    expect(await savedDraft()).toMatchObject(draft);
  });
});

describe('a model change', () => {
  test('FR-PRE-13 resolves shape, background and notices again without marking it changed', async () => {
    await setup();
    await pick(TOP_DOWN);
    await act(async () => gen.setValue('num_samples', 2));
    await pickModel('fake-gen-aspect');
    expect(gen.get().preset).toMatchObject({ id: TOP_DOWN, changed: false });
    expect(notices()).toEqual(['creature_size_set', 'background_unavailable']);
    // The row says it, so the model's notices don't repeat it.
    expect(gen.get().notices.join()).not.toContain('background');
    expect(screen.getByTestId('pre-row-summary').textContent).toBe(
      '2 helpers · 1:1 · 140 px per square PNG',
    );
    expect(ex.calls).toHaveLength(1);
    await pickModel('fake-gen-wh');
    expect(gen.get().values.background).toBe('transparent');
    expect(notices()).toEqual(['creature_size_set']);
    expect(gen.get().preset?.changed).toBe(false);
  });

  test('FR-PRE-13 FR-PRE-08 the preset’s ratio comes back on a model that has it', async () => {
    await setup({ kind: 'item' });
    await pick('builtin:item-illustration');
    await pickModel('fake-gen-aspect');
    expect(gen.get().size).toMatchObject({ aspect: '3:4' });
    expect(notices()).toEqual(['ratio_changed']);
    await pickModel('fake-gen-wh');
    expect(gen.get().size).toMatchObject({ aspect: '4:5' });
    expect(gen.get().values.background).toBe('opaque');
    expect(notices()).toEqual([]);
  });

  test('FR-PRE-13 a changed label isn’t resolved again, and a preset with a model becomes changed', async () => {
    await setup({ pre: { presets: [mine({ values: { model_id: 'fake-gen-wh' } })] } });
    await pick(TOP_DOWN);
    act(() => gen.setRatio({ aspect: '2:3' }));
    const n = fake.callsOf('pre_resolve').length;
    await pickModel('fake-gen-aspect');
    expect(gen.get().size).toMatchObject({ aspect: '2:3' });
    expect(fake.callsOf('pre_resolve')).toHaveLength(n);
    await pick('01JINKTOKENS00000000000000');
    expect(gen.get().modelId).toBe('fake-gen-wh');
    await pickModel('fake-gen-aspect');
    expect(gen.get()).toMatchObject({ modelId: 'fake-gen-aspect', preset: { changed: true } });
    expect(fake.callsOf('pre_resolve')).toHaveLength(n + 1);
  });

  test('FR-PRE-13 an edit made before the answer wins over it', async () => {
    await setup({ kind: 'item' });
    await pick('builtin:item-illustration');
    const held = hold('pre_resolve');
    await act(() => gen.pickModel('fake-gen-aspect'));
    await waitFor(() => expect(held.waiting).toHaveLength(1));
    act(() => gen.setRatio({ aspect: '2:3' }));
    held.waiting[0]!();
    await settled();
    expect(gen.get().size).toMatchObject({ aspect: '2:3' });
    expect(gen.get().preset?.changed).toBe(true);
  });

  test('FR-PRE-13 FR-PRE-18 a deleted preset: values and label stay, with no error', async () => {
    await setup({
      pre: { presets: [mine({ values: { shape: { aspect: '2:3', long_side: 512 } } })] },
    });
    await pick('01JINKTOKENS00000000000000', 'Ink tokens');
    await menu('delete');
    expect(screen.getByTestId('pre-row-delete').textContent).toContain('Delete “Ink tokens”?');
    expect(fake.callsOf('pre_delete')).toHaveLength(0);
    await act(async () => fireEvent.click(screen.getByTestId('pre-row-delete-ok')));
    await settled();
    expect(rowText()).toContain('Ink tokens');
    await pickModel('fake-gen-aspect');
    expect(gen.get().size).toMatchObject({ aspect: '2:3' });
    expect(gen.get().preset).toMatchObject({ name: 'Ink tokens', changed: false });
    expect(screen.queryByTestId('pre-row-error')).toBeNull();
  });
});

test('FR-PRE-14 FR-GEN-32 Retry fills the tab and clears the label', async () => {
  await setup();
  await pick(TOP_DOWN);
  handlers().gen_job_retry_draft = () => ({
    model_id: 'fake-gen-wh',
    controls: { background: 'opaque' },
    seed: null,
    size: { mode: 'ratio', aspect: '2:3', long_side: 512 },
    structure: null,
    references: null,
    typed_prompt: 'troll',
    prompt_helpers: [],
  });
  await act(() => gen.retry('job'));
  await settled();
  expect(gen.get()).toMatchObject({ preset: null, presetNotices: [], prompt: 'troll' });
  expect(gen.get().size).toMatchObject({ aspect: '2:3' });
  expect(rowText()).toContain('No preset');
  expect(await savedDraft()).not.toHaveProperty('preset');
});

test('FR-PRE-16 No preset clears the label and changes nothing else', async () => {
  await setup();
  await pick(TOP_DOWN);
  const { preset, ...before } = setupOf();
  expect(preset).not.toBeNull();
  await act(() => gen.pickPreset(null));
  expect(setupOf()).toEqual({ preset: null, ...before });
  expect(ex.calls).toHaveLength(1);
  expect(notices()).toEqual([]);
  expect(await savedDraft()).not.toHaveProperty('preset');
});

test('FR-PRE-16 maps have no preset row', async () => {
  await setup({ kind: 'map' });
  expect(screen.queryByTestId('pre-row')).toBeNull();
  expect(fake.callsOf('pre_list')).toHaveLength(0);
});

test('FR-PRE-05 the shown preset can be picked again from the list', async () => {
  await setup();
  await pick(TOP_DOWN);
  act(() => gen.setRatio({ aspect: '2:3' }));
  fireEvent.pointerDown(screen.getByTestId('pre-row-select'), { button: 0, pointerType: 'mouse' });
  const list = within(await screen.findByRole('listbox'));
  expect(list.getAllByRole('option').map((o) => o.textContent)).toEqual([
    'No preset',
    'Token, top-down',
    'Token, portrait',
  ]);
  fireEvent.click(list.getByRole('option', { name: 'Token, top-down' }));
  await settled();
  expect(gen.get().size).toMatchObject({ aspect: '1:1' });
  expect(gen.get().preset?.changed).toBe(false);
});

describe('saving', () => {
  const save = async () => {
    const ok = await screen.findByTestId<HTMLButtonElement>('pre-save-ok');
    await waitFor(() => expect(ok.disabled).toBe(false));
    await act(async () => fireEvent.click(ok));
    await waitFor(() => expect(screen.queryByTestId('pre-save')).toBeNull());
    return fake.callsOf('pre_save').at(-1)!;
  };

  test('FR-PRE-17 Save as preset… takes the setup, lists it, and leaves the label alone', async () => {
    await setup();
    await pick(TOP_DOWN, 'Token, top-down');
    act(() => gen.setPromptHelpers(['builtin:no-text']));
    await menu('save');
    fireEvent.change(await screen.findByTestId('pre-save-name'), {
      target: { value: 'Ink tokens' },
    });
    expect((await screen.findByTestId('pre-save-list')).textContent).toBe(
      'HelpersNo textShape1:1, long side 1024 pxBackgroundtransparentExport140 px per square PNG',
    );
    expect(screen.getByTestId<HTMLButtonElement>('pre-save-packs').disabled).toBe(true);
    expect(screen.getByTestId('pre-save-model').getAttribute('aria-checked')).toBe('false');
    fireEvent.click(screen.getByTestId('pre-save-model'));
    expect(await save()).toEqual({
      kind: 'token',
      name: 'Ink tokens',
      values: {
        helpers: [{ id: 'builtin:no-text', label: 'No text' }],
        shape: { aspect: '1:1', long_side: 1024 },
        background: 'transparent',
        model_id: 'fake-gen-wh',
        export: { target_px_per_square: 140, format: 'png' },
      },
    });
    expect(rowText()).toContain('Token, top-down · changed');
  });

  test('FR-PRE-17 no background without the control; no target on items; null = full resolution', async () => {
    await setup({ kind: 'item' });
    await pickModel('fake-gen-aspect');
    await menu('save');
    fireEvent.change(await screen.findByTestId('pre-save-name'), { target: { value: 'Loot' } });
    expect((await save()).values).toEqual({
      helpers: [],
      shape: { aspect: '1:1', long_side: 1024 },
      export: { format: 'png' },
    });
    act(() => projectStore.reset());
    cleanup();
    fake.uninstall();
    await setup();
    handlers().export_get_settings = () => ({ target_px_per_square: null, format: 'webp' });
    await menu('save');
    fireEvent.change(await screen.findByTestId('pre-save-name'), { target: { value: 'Loot' } });
    expect((await save()).values).toMatchObject({
      export: { target_px_per_square: null, format: 'webp' },
    });
  });

  test('FR-PRE-17 a taken name is said in the dialog, and nothing is saved', async () => {
    await setup();
    await menu('save');
    fireEvent.change(await screen.findByTestId('pre-save-name'), {
      target: { value: 'token, TOP-DOWN' },
    });
    const ok = screen.getByTestId<HTMLButtonElement>('pre-save-ok');
    await waitFor(() => expect(ok.disabled).toBe(false));
    await act(async () => fireEvent.click(ok));
    expect(screen.getByTestId('pre-save-error').textContent).toContain('already exists');
    expect(ok.disabled).toBe(false);
  });

  test('FR-PRE-18 Update, Rename and Delete are for your own presets', async () => {
    const own = mine({ values: { helpers: [], shape: { aspect: '1:1', long_side: 512 } } });
    await setup({ pre: { presets: [own] } });
    await pick(TOP_DOWN);
    fireEvent.pointerDown(screen.getByTestId('pre-row-menu'), { button: 0, pointerType: 'mouse' });
    for (const id of ['update', 'rename', 'delete'])
      expect((await screen.findByTestId(`pre-row-menu-${id}`)).hasAttribute('data-disabled')).toBe(
        true,
      );
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });

    await pick(own.id, own.name);
    act(() => gen.setRatio({ aspect: '2:3' }));
    expect(rowText()).toContain('Ink tokens · changed');
    await menu('update');
    const sent = await save();
    expect(sent).toMatchObject({ id: own.id, name: own.name });
    expect(sent.values).toMatchObject({ shape: { aspect: '2:3', long_side: 512 } });
    // The preset holds exactly this setup now.
    expect(gen.get().preset).toEqual({ id: own.id, name: own.name, changed: false });

    await menu('rename');
    fireEvent.change(await screen.findByTestId('pre-save-name'), { target: { value: 'Ink' } });
    expect(await save()).toEqual({ ...sent, name: 'Ink' });
    expect(rowText()).toContain('Ink');
    expect((await savedDraft())!.preset).toEqual({ id: own.id, name: 'Ink', changed: false });
  });
});

test('FR-PRE-23 a read-only project applies nothing, but its setup can be saved', async () => {
  const preset = { id: TOP_DOWN, name: 'Token, top-down', changed: false };
  await setup({ readOnly: true, draft: { model_id: 'fake-gen-wh', controls: {}, preset } });
  const read = { ...(projectStore.get().project as object), read_only: 'newer_version' };
  expect(read).toBeTruthy();
  await waitFor(() => expect(gen.get().readOnly).toBeTruthy());
  expect(screen.getByTestId<HTMLButtonElement>('pre-row-select').disabled).toBe(true);
  expect(screen.getByTestId('pre-row-blocked').textContent).toContain('read-only');
  await pick(PORTRAIT);
  expect(gen.get().preset).toEqual(preset);
  expect(fake.callsOf('pre_resolve')).toHaveLength(0);
  await menu('save');
  fireEvent.change(await screen.findByTestId('pre-save-name'), { target: { value: 'Kept' } });
  const ok = screen.getByTestId<HTMLButtonElement>('pre-save-ok');
  await waitFor(() => expect(ok.disabled).toBe(false));
  await act(async () => fireEvent.click(ok));
  expect(fake.callsOf('pre_save')).toHaveLength(1);
  expect(drafts()).toEqual([]);
});

describe('a new project', () => {
  const start = (presetId: string | null, creatureSize: 0.5 | 1 | 2 | 3 | 4 | null) => ({
    preset: presetId === null ? null : { id: presetId, name: 'Token, top-down' },
    creatureSize,
    chosen: true,
  });

  test('FR-PRE-15 FR-PRE-22 the chosen creature size wins over 1, with no notice about it', async () => {
    await setup();
    await act(async () => gen.startWith(PROJECT, start(TOP_DOWN, 2)));
    await waitFor(() => expect(gen.get().preset).not.toBeNull());
    expect(ex.calls).toEqual([
      [PROJECT, { target_px_per_square: 140, format: 'png', creature_size: 2 }],
    ]);
    expect(notices()).toEqual([]);
  });

  test('FR-PRE-15 with No preset only the creature size is set', async () => {
    await setup();
    const before = setupOf();
    await act(async () => gen.startWith(PROJECT, start(null, 3)));
    await settled();
    expect(ex.calls).toEqual([[PROJECT, { creature_size: 3 }]]);
    expect(setupOf()).toEqual(before);
  });

  test('FR-PRE-15 both wait for the model; another project gets nothing', async () => {
    polyfillRadix();
    fake = mockGenCore({ kind: 'token', noImage: true });
    const caps = hold('provider_get_capabilities');
    generateTab.openNextWith('new-image');
    await act(() => projectStore.open(PROJECT_DIR));
    render(
      <Tooltip.Provider>
        <GeneratePanel />
      </Tooltip.Provider>,
    );
    await waitFor(() => expect(gen.get().capsLoading).toBe(true));
    act(() => gen.startWith(PROJECT, start(TOP_DOWN, 2)));
    expect(screen.getByTestId('pre-row-blocked').textContent).toBe(
      'Loading the model… “Token, top-down” is applied after that.',
    );
    expect(fake.callsOf('pre_resolve')).toHaveLength(0);
    caps.stop();
    await act(async () => caps.waiting.forEach((go) => go()));
    await waitFor(() => expect(gen.get().preset).toMatchObject({ id: TOP_DOWN }));
    expect(ex.calls).toHaveLength(1);

    act(() => gen.startWith('01JOTHER', start(PORTRAIT, 4)));
    await settled();
    expect(gen.get().preset).toMatchObject({ id: TOP_DOWN });
    expect(ex.calls).toHaveLength(1);
  });

  test('FR-PRE-15 when it fails, the project keeps GEN’s defaults and the row says so', async () => {
    await setup();
    const before = setupOf();
    handlers().pre_resolve = () => Promise.reject({ code: 'io', message: 'broken' });
    await act(async () => gen.startWith(PROJECT, start(TOP_DOWN, 2)));
    await settled();
    expect(setupOf()).toEqual(before);
    expect(ex.calls).toEqual([]);
    expect(screen.getByTestId('pre-row-error').textContent).toContain(
      '“Token, top-down” and the creature size weren’t applied.',
    );
  });
});
