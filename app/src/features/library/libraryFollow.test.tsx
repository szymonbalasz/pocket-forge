// FR-PRJ-61 (MCP slice 5): a project another caller (an agent) creates shows on Home without a
// click: `library:changed{section}` re-lists that section.
import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, test } from 'vitest';

import { prjMock, samplePrjSeed, type PrjMockState } from '../../api/mocks/prj';
import { installTestCore } from '../../api/mocks/testCore';
import { projectStore } from '../../store/project';
import { Home } from './Home';
import { libraryStore } from './store';

const core = installTestCore();
(globalThis as unknown as Record<string, unknown>).ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};
const LIB = 'C:/pf-mock/library';
let mock: PrjMockState;

const names = () =>
  screen
    .queryAllByTestId('prj-home-card')
    .map((c) => within(c).getByTestId('prj-home-card-name').textContent);
const lists = () => core.calls.filter((c) => c.cmd === 'library_list_projects').length;

/** As the agent's `project_create_empty` leaves it: a new project folder in Maps. */
function agentCreates(name: string): void {
  const [, any] = [...mock.projects.entries()].find(([, p]) => p.section === 'maps')!;
  const path = `${LIB}/Maps/${name}`;
  mock.projects.set(path, {
    ...any,
    id: `01JAGENT${name.toUpperCase().padEnd(18, '0')}`,
    name,
    path,
    last_edited: '2026-12-04T12:00:00.000Z',
  });
}

beforeEach(() => {
  projectStore.reset();
  libraryStore.reset();
  const m = prjMock(samplePrjSeed(LIB), { emit: core.emit });
  core.useHandlers(m.handlers);
  mock = m.state;
});
afterEach(cleanup);

test('FR-PRJ-61 FR-MCP-20 library:changed for the shown section re-lists Home: the new card shows without a click', async () => {
  render(<Home />);
  await waitFor(() => expect(names()).toContain('Crypt'));
  expect(names()).not.toContain('Agent Crypt');
  agentCreates('Agent Crypt');
  act(() => core.emit('library:changed', { section: 'maps' }));
  await waitFor(() => expect(names()[0]).toBe('Agent Crypt'));
});

test('FR-PRJ-61 library:changed for another section doesn’t re-list the shown one', async () => {
  render(<Home />);
  await waitFor(() => expect(names()).toContain('Crypt'));
  const before = lists();
  act(() => core.emit('library:changed', { section: 'tokens' }));
  await act(() => new Promise((r) => setTimeout(r, 20)));
  expect(lists()).toBe(before);
});
