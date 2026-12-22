// The search on Home and merged thumbnail listings (FR-PRJ-67–70, #78), on the mocked core.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, test } from 'vitest';

import {
  prjMock,
  samplePrjSeed,
  type PrjMockProject,
  type PrjMockState,
} from '../../api/mocks/prj';
import { installTestCore } from '../../api/mocks/testCore';
import { homeView } from '../../shared/home';
import { projectStore } from '../../store/project';
import { Home } from './Home';
import { Rail } from './Rail';
import { libraryStore } from './store';

const core = installTestCore();
(globalThis as unknown as Record<string, unknown>).ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};
const LIB = 'C:/pf-mock/library';
let mock: PrjMockState;

const project = (section: PrjMockProject['section'], name: string, day: number) => ({
  section,
  name,
  last_edited: `2026-11-0${day}T10:00:00.000Z`,
});

async function setup() {
  const seed = samplePrjSeed(LIB);
  const m = prjMock(
    {
      ...seed,
      projects: [
        project('maps', 'Old Flooded Crypt', 5),
        project('maps', 'Forêt Noire', 4),
        project('maps', 'Crypt', 3),
        project('tokens', 'Crypt guard', 5),
        project('tokens', 'crypt rat', 4),
        project('tokens', 'Goblin', 3),
        project('items', 'Goblin knife', 5),
      ],
    },
    { emit: core.emit },
  );
  core.useHandlers(m.handlers);
  mock = m.state;
  render(
    <>
      <nav>
        <Rail />
      </nav>
      <Home />
    </>,
  );
  await waitFor(() => expect(names()).toHaveLength(3));
}

const names = () =>
  screen
    .queryAllByTestId('prj-home-card')
    .map((c) => within(c).getByTestId('prj-home-card-name').textContent);
const field = () => screen.getByTestId<HTMLInputElement>('prj-home-search');
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const others = () => screen.queryByTestId('prj-home-search-others')?.textContent ?? null;
const listings = (section: string) =>
  core.calls.filter(
    (c) =>
      c.cmd === 'library_list_projects' && (c.input as { section: string }).section === section,
  ).length;
const pause = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));

beforeEach(() => {
  projectStore.reset();
  libraryStore.reset();
  homeView.set('projects');
});
afterEach(cleanup);

test('FR-PRJ-67 typing filters the open section by every word, keeping the order; Recently deleted stays', async () => {
  await setup();
  await act(() =>
    libraryStore
      .remove(libraryStore.get().cards!.find((c) => c.name === 'Forêt Noire')!)
      .then(() => undefined),
  );
  type('crypt');
  expect(names()).toEqual(['Old Flooded Crypt', 'Crypt']);
  type('CRYPT old');
  expect(names()).toEqual(['Old Flooded Crypt']);
  expect(screen.getAllByTestId('prj-trash-item')).toHaveLength(1);
  type('   ');
  expect(names()).toEqual(['Old Flooded Crypt', 'Crypt']);
});

test('FR-PRJ-67 a name with accents is found without them', async () => {
  await setup();
  type('foret');
  expect(names()).toEqual(['Forêt Noire']);
});

test('FR-PRJ-68 one line names the matches in the other sections; a click switches and keeps the search', async () => {
  await setup();
  expect(listings('tokens')).toBe(0);
  type('crypt');
  await waitFor(() => expect(others()).toBe('Also in Tokens (2)'));
  type('goblin');
  expect(others()).toBe('Also in Tokens (1), Items (1)');
  expect(listings('tokens')).toBe(1); // listed when the search starts, not for each letter
  type('crypt');
  fireEvent.click(screen.getByTestId('prj-home-search-other'));
  await waitFor(() => expect(names()).toEqual(['Crypt guard', 'crypt rat']));
  expect(screen.getByTestId('prj-home-title').textContent).toBe('Tokens');
  expect(field().value).toBe('crypt');
  expect(document.activeElement).toBe(field());
  await waitFor(() => expect(others()).toBe('Also in Maps (2)'));
  type('');
  expect(others()).toBeNull();
});

test('FR-PRJ-68 FR-PRJ-61 a project an agent adds to another section joins the line; a section that can’t be listed isn’t named', async () => {
  await setup();
  const h = core.handlersSnapshot();
  core.useHandlers({
    ...h,
    library_list_projects: (input) =>
      input.section === 'items'
        ? Promise.reject({ code: 'io', message: 'no' })
        : h.library_list_projects!(input),
  });
  type('goblin');
  await waitFor(() => expect(others()).toBe('Also in Tokens (1)'));
  const [, any] = [...mock.projects.entries()].find(([, p]) => p.section === 'tokens')!;
  const path = `${LIB}/Tokens/Goblin boss`;
  mock.projects.set(path, { ...any, id: '01JAGENTGOBLIN', name: 'Goblin boss', path });
  act(() => core.emit('library:changed', { section: 'tokens' }));
  await waitFor(() => expect(others()).toBe('Also in Tokens (2)'));
});

test('FR-PRJ-69 Ctrl+F and Cmd+F focus the field and select its text, but not from another text field', async () => {
  await setup();
  type('crypt');
  expect(document.activeElement).not.toBe(field());
  // fireEvent returns false when the default (the webview's find bar) was prevented.
  expect(fireEvent.keyDown(document.body, { key: 'f', ctrlKey: true })).toBe(false);
  expect(document.activeElement).toBe(field());
  expect([field().selectionStart, field().selectionEnd]).toEqual([0, 5]);
  field().blur();
  expect(fireEvent.keyDown(document.body, { key: 'f', metaKey: true })).toBe(false);
  expect(document.activeElement).toBe(field());
  field().blur();
  fireEvent.keyDown(document.body, { key: 'f' });
  expect(document.activeElement).not.toBe(field());

  fireEvent.keyDown(within(screen.getAllByTestId('prj-home-card')[0]!).getByRole('button'), {
    key: 'F2',
  });
  const rename = screen.getByTestId('prj-home-card-rename-input');
  await waitFor(() => expect(document.activeElement).toBe(rename));
  fireEvent.keyDown(rename, { key: 'f', ctrlKey: true });
  expect(document.activeElement).toBe(rename);
});

test('FR-PRJ-69 Ctrl+F leaves an open dialog alone', async () => {
  await setup();
  const dialog = document.createElement('div');
  dialog.setAttribute('role', 'alertdialog');
  document.body.append(dialog);
  fireEvent.keyDown(document.body, { key: 'f', ctrlKey: true });
  expect(document.activeElement).not.toBe(field());
  dialog.remove();
});

test('FR-PRJ-69 Esc clears the search', async () => {
  await setup();
  type('crypt');
  expect(names()).toHaveLength(2);
  fireEvent.keyDown(field(), { key: 'Escape' });
  expect(field().value).toBe('');
  expect(names()).toHaveLength(3);
});

test('FR-PRJ-69 no match: a plain sentence, the other sections and Clear', async () => {
  await setup();
  type('goblin');
  expect(names()).toEqual([]);
  expect(screen.getByTestId('prj-home-no-match').textContent).toContain('No maps match “goblin”.');
  expect(screen.queryByTestId('prj-home-empty')).toBeNull();
  await waitFor(() => expect(others()).toBe('Also in Tokens (1), Items (1)'));
  fireEvent.click(screen.getByTestId('prj-home-search-clear'));
  expect(names()).toHaveLength(3);
  expect(field().value).toBe('');
  expect(document.activeElement).toBe(field());
});

test('FR-PRJ-69 the search is cleared when a project opens, when References shows and when projects are created', async () => {
  await setup();
  type('noire');
  fireEvent.click(within(screen.getByTestId('prj-home-card')).getByRole('button'));
  await waitFor(() => expect(projectStore.get().project?.name).toBe('Forêt Noire'));
  await act(() => projectStore.close());
  await waitFor(() => expect(names()).toHaveLength(3));
  expect(field().value).toBe('');

  type('noire');
  fireEvent.click(screen.getByTestId('prj-rail-references'));
  await waitFor(() => expect(screen.queryByTestId('prj-home-search')).toBeNull());
  fireEvent.click(screen.getByTestId('prj-rail-maps'));
  await waitFor(() => expect(names()).toHaveLength(3));
  expect(field().value).toBe('');

  type('noire');
  await act(async () => {
    core.emit('tauri://drag-drop', { paths: ['D:/maps/Sewer.png'], position: { x: 0, y: 0 } });
  });
  await waitFor(() => expect(names()).toContain('Sewer'));
  expect(field().value).toBe('');
});

test('FR-PRJ-69 changing the library folder clears the search', async () => {
  await setup();
  type('noire');
  expect(names()).toHaveLength(1);
  await act(() => libraryStore.setRoot('D:/library-2').then(() => undefined));
  await waitFor(() => expect(field().value).toBe(''));
});

test('FR-PRJ-70 a burst of thumbnail updates re-lists at once and then once more, and shows the last one', async () => {
  await setup();
  const h = core.handlersSnapshot();
  let version = 0;
  core.useHandlers({
    ...h,
    library_list_projects: async (input) => {
      const url = `http://pf-tiles.localhost/i/v${version}.png`;
      const cards = (await h.library_list_projects!(input)) as { thumb_url: string | null }[];
      return cards.map((c) => ({ ...c, thumb_url: url }));
    },
  });
  const before = listings('maps'); // new handlers start a new call list
  const landed = () => core.emit('project:thumb-updated', { project_id: 'x' });
  version = 1;
  act(landed);
  await pause(5);
  expect(listings('maps')).toBe(before + 1);
  // The other nine land together, while the first one's 250 ms still run.
  version = 10;
  act(() => {
    for (let i = 2; i <= 10; i++) landed();
  });
  const thumb = () => screen.getAllByTestId('prj-home-card-thumb')[0]!.getAttribute('src');
  await waitFor(() => expect(thumb()).toMatch(/v10\.png$/));
  await pause(300);
  expect(listings('maps')).toBe(before + 2);
  // The burst is over: the next update lists at once again.
  act(landed);
  await pause(5);
  expect(listings('maps')).toBe(before + 3);
});
