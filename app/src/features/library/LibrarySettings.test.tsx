// FR-PRJ-66: Settings → Library folder → Change… against the mocked PRJ commands.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test } from 'vitest';

import { prjMock, samplePrjSeed, type PrjMockSeed, type PrjMockState } from '../../api/mocks/prj';
import { installTestCore } from '../../api/mocks/testCore';
import { onSettingsCloseRequested } from '../../shared/settings';
import { projectStore } from '../../store/project';
import { Home } from './Home';
import { LibrarySettings } from './LibrarySettings';
import { libraryStore } from './store';

const core = installTestCore();

(globalThis as unknown as Record<string, unknown>).ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

const LIB = 'C:/pf-mock/library';
const OTHER = 'C:/pf-mock/other';
const CRYPT = `${LIB}/Maps/Crypt`;
let mock: PrjMockState;
let closes = 0;
let offClose: () => void = () => undefined;

async function setup(patch: Partial<PrjMockSeed> = {}, overridden = false) {
  const m = prjMock({ ...samplePrjSeed(LIB), ...patch }, { emit: core.emit });
  const handlers = overridden
    ? {
        ...m.handlers,
        library_get_config: (i: Record<string, unknown>) => ({
          ...(m.handlers.library_get_config!(i) as object),
          overridden: true,
        }),
      }
    : m.handlers;
  core.useHandlers(handlers);
  mock = m.state;
  await act(() => libraryStore.init());
  return render(
    <>
      <LibrarySettings />
      <Home />
    </>,
  );
}

const sets = () => core.calls.filter((c) => c.cmd === 'library_set_roots');

beforeEach(() => {
  projectStore.reset();
  libraryStore.reset();
  closes = 0;
  offClose = onSettingsCloseRequested(() => closes++);
});
afterEach(() => {
  offClose();
  cleanup();
});

test('FR-PRJ-66 Settings shows the library folder; Change… closes Settings and shows the chooser prefilled', async () => {
  await setup();
  expect(screen.getByTestId('prj-settings-library-path').textContent).toBe(LIB);
  fireEvent.click(screen.getByTestId('prj-settings-library-change'));
  await screen.findByTestId('prj-setup');
  expect(closes).toBe(1);
  expect((screen.getByTestId('prj-setup-root-path') as HTMLInputElement).value).toBe(LIB);
});

test('FR-PRJ-66 picking another folder switches the library; nothing is moved', async () => {
  await setup();
  fireEvent.click(screen.getByTestId('prj-settings-library-change'));
  fireEvent.change(await screen.findByTestId('prj-setup-root-path'), {
    target: { value: OTHER },
  });
  fireEvent.click(screen.getByTestId('prj-setup-pick-root'));
  await waitFor(() => expect(screen.queryByTestId('prj-setup')).toBeNull());
  expect(sets().map((c) => c.input)).toEqual([{ roots: [OTHER] }]);
  expect(mock.config.root).toBe(OTHER);
  expect(screen.getByTestId('prj-settings-library-path').textContent).toBe(OTHER);
  // The only write is the new root: no project command touched the old folder.
  expect(core.calls.some((c) => /^project_(delete|rename|create)/.test(c.cmd))).toBe(false);
});

test('FR-PRJ-66 Cancel goes back to the library with the old folder', async () => {
  await setup();
  fireEvent.click(screen.getByTestId('prj-settings-library-change'));
  fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
  await waitFor(() => expect(screen.queryByTestId('prj-setup')).toBeNull());
  expect(sets()).toHaveLength(0);
  expect(mock.config.root).toBe(LIB);
  expect(screen.getByTestId('prj-settings-library-path').textContent).toBe(LIB);
});

test('FR-PRJ-66 an open project closes first, then the chooser shows', async () => {
  await setup();
  await act(async () => void (await projectStore.open(CRYPT)));
  expect(projectStore.get().project?.name).toBe('Crypt');
  expect(await act(() => libraryStore.changeRoot())).toBe(true);
  expect(projectStore.get().project).toBeNull();
  expect(libraryStore.get().choosingRoot).toBe(true);
});

test('FR-PRJ-66 a refused close (unsaved) keeps the project open and shows no chooser', async () => {
  const seed = samplePrjSeed(LIB);
  seed.projects[0] = { ...seed.projects[0]!, pendingSave: true };
  await setup({ projects: seed.projects });
  await act(async () => void (await projectStore.open(CRYPT)));
  expect(await act(() => libraryStore.changeRoot())).toBe(false);
  expect(projectStore.get().project?.name).toBe('Crypt');
  expect(projectStore.get().error?.code).toBe('unsaved');
  expect(libraryStore.get().choosingRoot).toBe(false);
  expect(sets()).toHaveLength(0);
});

test('FR-PRJ-66 a PF_LIBRARY_DIR override shows why and disables Change…', async () => {
  await setup({}, true);
  screen.getByTestId('prj-settings-library-overridden');
  expect((screen.getByTestId('prj-settings-library-change') as HTMLButtonElement).disabled).toBe(
    true,
  );
});
