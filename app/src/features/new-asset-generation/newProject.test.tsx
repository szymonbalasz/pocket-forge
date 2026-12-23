// Generate new… (FR-GEN-01, BL-40, R85/R86): the dialog's two requests (start on the New image tab,
// focus the next step) are for the project it creates; an open that fails or is cancelled must
// not hand them to the next project opened.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, test, vi } from 'vitest';

import { installPreMock } from '../../api/mocks/pre';
import { installTestCore } from '../../api/mocks/testCore';
import { generateTab } from '../../shared/generateTabs';
import { projectStore } from '../../store/project';
import { presets } from '../presets';
import { NewProjectDialog } from './NewProjectDialog';
import { gen } from './store';
import { polyfillRadix } from './testUtils';

const core = installTestCore();

afterEach(() => {
  cleanup();
  gen.takeFocusRequest();
  generateTab.openNextWith(null);
  generateTab.select('region');
});

async function create(opened: boolean) {
  core.useHandlers({ gen_project_create: () => ({ path: 'C:/pf-test/library/Maps/Crypt' }) });
  const onCreated = vi.fn(() => Promise.resolve(opened));
  render(
    <NewProjectDialog
      open
      section="maps"
      taken={[]}
      onOpenChange={() => undefined}
      onCreated={onCreated}
    />,
  );
  await act(async () => fireEvent.click(await screen.findByTestId('gen-new-ok')));
  await waitFor(() => expect(onCreated).toHaveBeenCalledWith('C:/pf-test/library/Maps/Crypt'));
  await act(() => Promise.resolve());
}

test('FR-GEN-01 BL-40 the created project opens on New image with the focus request', async () => {
  await create(true);
  expect(gen.focusRequested()).toBe(true);
  generateTab.projectOpened('01JPROJECTCRYPT00000000000');
  expect(generateTab.get()).toBe('new-image');
});

test('R85 R86 an open that failed or was cancelled hands neither the tab nor the focus to the next project', async () => {
  await create(false);
  expect(gen.focusRequested()).toBe(false);
  generateTab.projectOpened('01JOTHERPROJECT00000000000');
  expect(generateTab.get()).toBe('region');
});

describe('presets in the dialog', () => {
  const PROJECT = '01JPROJECTOGRE000000000000';
  const PATH = 'C:/pf-test/library/Tokens/Ogre';
  const TOP_DOWN = { id: 'builtin:token-top-down', name: 'Token, top-down' };

  async function dialog(section: 'maps' | 'tokens' | 'items', more: Record<string, unknown> = {}) {
    polyfillRadix();
    presets.reset();
    core.useHandlers({});
    const w = window as unknown as { __pfMockHandlers?: Record<string, (i: never) => unknown> };
    w.__pfMockHandlers = {};
    installPreMock();
    core.useHandlers({
      ...w.__pfMockHandlers,
      gen_project_create: () => ({ path: PATH }),
      ...(more as Record<string, () => unknown>),
    });
    const startWith = vi.spyOn(gen, 'startWith').mockImplementation(() => undefined);
    vi.spyOn(projectStore, 'get').mockReturnValue({
      ...projectStore.get(),
      project: { project_id: PROJECT },
    } as ReturnType<typeof projectStore.get>);
    const onCreated = vi.fn(() => Promise.resolve(true));
    render(
      <NewProjectDialog
        open
        section={section}
        taken={[]}
        onOpenChange={() => undefined}
        onCreated={onCreated}
      />,
    );
    const ok = await screen.findByTestId('gen-new-ok');
    return {
      startWith,
      onCreated,
      create: async () => {
        await act(async () => fireEvent.click(ok));
        await act(() => new Promise((r) => setTimeout(r, 10)));
      },
    };
  }
  const pick = async (testId: string, option: string) => {
    fireEvent.pointerDown(screen.getByTestId(testId), { button: 0, pointerType: 'mouse' });
    fireEvent.click(await screen.findByRole('option', { name: option }));
  };
  const inputs = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.input);

  afterEach(() => vi.restoreAllMocks());

  test('FR-PRE-15 Tokens start on the first built-in and size 1; the choice goes to the new project', async () => {
    const d = await dialog('tokens');
    await waitFor(() =>
      expect(screen.getByTestId('pre-new-select').textContent).toContain('Token, top-down'),
    );
    expect(screen.getByTestId('pre-new-size').textContent).toContain('Small or Medium 1');
    expect(document.activeElement).toBe(screen.getByTestId('gen-new-name'));
    await pick('pre-new-size', 'Large 2');
    expect(inputs('pre_set_last')).toEqual([]);
    await d.create();
    // The core's input is as before: a preset isn't part of making the project.
    expect(Object.keys(inputs('gen_project_create')[0]!)).toEqual(['section', 'name']);
    expect(inputs('pre_set_last')).toEqual([{ kind: 'token', preset_id: TOP_DOWN.id }]);
    expect(d.startWith).toHaveBeenCalledWith(PROJECT, {
      preset: TOP_DOWN,
      creatureSize: 2,
      chosen: true,
    });
  });

  test('FR-PRE-15 No preset is remembered for the next project of that asset type', async () => {
    const d = await dialog('tokens');
    await waitFor(() =>
      expect(screen.getByTestId<HTMLButtonElement>('pre-new-select').disabled).toBe(false),
    );
    await pick('pre-new-select', 'No preset');
    await d.create();
    expect(inputs('pre_set_last')).toEqual([{ kind: 'token', preset_id: null }]);
    expect(d.startWith.mock.calls[0]![1]).toMatchObject({ preset: null, creatureSize: 1 });
    expect(presets.get().list?.last).toEqual({ token: 'none' });
  });

  test('FR-PRE-15 Items have no creature size; Maps have neither and ask for no presets', async () => {
    const items = await dialog('items');
    await waitFor(() =>
      expect(screen.getByTestId('pre-new-select').textContent).toContain('Item, icon'),
    );
    expect(screen.queryByTestId('pre-new-size')).toBeNull();
    await items.create();
    expect(items.startWith.mock.calls[0]![1]).toMatchObject({ creatureSize: null });
    cleanup();
    vi.restoreAllMocks();
    const maps = await dialog('maps');
    expect(screen.queryByTestId('pre-new-select')).toBeNull();
    await maps.create();
    expect(maps.onCreated).toHaveBeenCalled();
    expect(maps.startWith).not.toHaveBeenCalled();
    expect(core.names().filter((n) => n.startsWith('pre_'))).toEqual([]);
  });

  test('FR-PRE-15 nothing is remembered when the project isn’t made', async () => {
    const d = await dialog('tokens', {
      gen_project_create: () => Promise.reject({ code: 'io', message: 'disk full' }),
    });
    await d.create();
    expect(screen.getByTestId('gen-new-error')).toBeTruthy();
    expect(inputs('pre_set_last')).toEqual([]);
    expect(d.startWith).not.toHaveBeenCalled();
  });

  test('FR-PRE-15 presets that can’t be read don’t stop Create, and nothing is remembered', async () => {
    const d = await dialog('tokens', {
      pre_list: () => Promise.reject({ code: 'io', message: 'broken' }),
    });
    await waitFor(() => expect(screen.getByTestId('pre-new-error')).toBeTruthy());
    await d.create();
    expect(d.onCreated).toHaveBeenCalledWith(PATH);
    expect(inputs('pre_set_last')).toEqual([]);
    expect(d.startWith.mock.calls[0]![1]).toMatchObject({ preset: null, creatureSize: 1 });
  });
});
