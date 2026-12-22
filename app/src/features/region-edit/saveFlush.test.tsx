// BL-51: a save (Ctrl+S, History's Save) first writes what the panel still holds back, so the
// revision holds what the owner sees (FR-PRJ-19, FR-PRJ-23).
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { Tooltip } from 'radix-ui';

import type { FakeTauri } from '../../api/mocks/tauri';
import { projectStore } from '../../store/project';
import { GeneratePanel } from './GeneratePanel';
import { DRAFT_SAVE_MS, rgn } from './store';
import { mockCore, polyfillRadix } from './testUtils';

type Rec = Record<string, unknown>;
type Handlers = Record<string, (i: Rec) => unknown>;

let fake: FakeTauri;
/** What the core holds: the draft's prompt, and the prompt each revision was made with. */
let stored: string;
let revisions: string[];

const w = () =>
  window as unknown as {
    __pfMockHandlers: Handlers;
    __pfMockSnapshot: Record<string, unknown>;
  };
const type = (value: string) =>
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value } });
const order = () =>
  fake.calls
    .map((c) => c.cmd)
    .filter((c) => ['project_put_draft', 'project_save_revision', 'project_close'].includes(c));
const settle = () => act(() => new Promise((r) => setTimeout(r, 0)));

/** A `project_put_draft` that waits for `release`. */
function gatePut(): () => void {
  let release!: () => void;
  const gate = new Promise<void>((r) => (release = r));
  const put = w().__pfMockHandlers.project_put_draft!;
  w().__pfMockHandlers.project_put_draft = async (i) => {
    await gate;
    return put(i);
  };
  return release;
}

beforeEach(async () => {
  rgn.detach();
  polyfillRadix();
  fake = mockCore();
  stored = '';
  revisions = [''];
  Object.assign(w().__pfMockHandlers, {
    project_put_draft: (i: Record<string, unknown>) => {
      stored = (i.draft as { final_prompt: string }).final_prompt;
      fake.emit('project:committed', { seq: 2, head_revision: 'r0' });
      return { seq: 2 };
    },
    // As pf-core: `unchanged` if the stored draft is the head revision's.
    project_save_revision: () => {
      if (stored === revisions.at(-1)) throw { code: 'unchanged', message: 'nothing changed' };
      revisions.push(stored);
      return { id: `r${revisions.length}`, seq: 1, created_at: '2026-12-22T10:00:00Z' };
    },
  } satisfies Handlers);
  projectStore.reset();
  await act(() => projectStore.open('C:/pf-test/library/Maps/map'));
  render(
    <Tooltip.Provider>
      <GeneratePanel />
    </Tooltip.Provider>,
  );
  await waitFor(() => expect(rgn.get().evaluation).not.toBeNull());
});
afterEach(() => {
  vi.useRealTimers();
  cleanup();
  rgn.detach();
  fake.uninstall();
});

test('FR-PRJ-23 FR-PRJ-19 a save right after typing writes the prompt first, so the revision holds it', async () => {
  type('flooded crypt');
  await act(() => projectStore.save());
  expect(order()).toEqual(['project_put_draft', 'project_save_revision']);
  expect(revisions).toEqual(['', 'flooded crypt']);
  expect(projectStore.get().save.kind).toBe('saved');
});

test('FR-PRJ-19 a save waits for a draft write that is already running', async () => {
  const release = gatePut();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  type('flooded crypt');
  await act(() => vi.advanceTimersByTimeAsync(DRAFT_SAVE_MS));
  vi.useRealTimers();
  expect(order()).toEqual(['project_put_draft']);
  const saving = projectStore.save();
  await settle();
  expect(order(), 'no revision before the draft landed').toEqual(['project_put_draft']);
  release();
  await act(() => saving);
  expect(order()).toEqual(['project_put_draft', 'project_save_revision']);
  expect(revisions.at(-1)).toBe('flooded crypt');
});

test('FR-PRJ-19 an edit typed while a draft write runs is written after it, never beside it', async () => {
  const release = gatePut();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  type('flooded');
  await act(() => vi.advanceTimersByTimeAsync(DRAFT_SAVE_MS));
  vi.useRealTimers();
  type('flooded crypt');
  const saving = projectStore.save();
  await settle();
  expect(order()).toEqual(['project_put_draft']);
  release();
  await act(() => saving);
  expect(order()).toEqual(['project_put_draft', 'project_put_draft', 'project_save_revision']);
  expect(revisions.at(-1)).toBe('flooded crypt');
});

test('FR-PRJ-23 FR-PRJ-21 a draft that can’t be written makes no revision and never says saved; the next save writes it again', async () => {
  const put = w().__pfMockHandlers.project_put_draft!;
  w().__pfMockHandlers.project_put_draft = () => {
    throw { code: 'io', message: 'disk full' };
  };
  // Another flush commits meanwhile (the mask): its commit must not turn the segment to Saved.
  const off = projectStore.addFlush(async () => {
    await new Promise((r) => setTimeout(r, 5));
    fake.emit('project:committed', { seq: 2, head_revision: 'r0' });
  });
  type('flooded crypt');
  await act(() => projectStore.save());
  off();
  expect(order()).toEqual(['project_put_draft']);
  expect(projectStore.get().save).toMatchObject({ kind: 'failed', code: 'io' });

  // Nothing was typed since, but the draft isn't on disk: not `unchanged`.
  w().__pfMockHandlers.project_put_draft = put;
  await act(() => projectStore.save());
  expect(revisions).toEqual(['', 'flooded crypt']);
  expect(projectStore.get().save.kind).toBe('saved');
});

test('FR-PRJ-23 a project switch while the draft is written makes no revision in the other project', async () => {
  const release = gatePut();
  type('flooded crypt');
  const saving = projectStore.save();
  w().__pfMockSnapshot.project_id = '01JPROJECTB000000000000000';
  // The close is slow, so the save goes on while the first project still shows as open.
  let closed!: () => void;
  w().__pfMockHandlers.project_close = () => new Promise<void>((r) => (closed = r));
  const opening = projectStore.open('C:/pf-test/library/Maps/other');
  release();
  await waitFor(() => expect(order()).toContain('project_close'));
  await settle();
  closed();
  await act(() => Promise.all([saving, opening]));
  await settle();
  const cmds = order();
  expect(cmds.slice(cmds.indexOf('project_close'))).toEqual(['project_close']);
  expect(projectStore.get().project?.project_id).toBe('01JPROJECTB000000000000000');
  expect(projectStore.get().save.kind).toBe('saved');
});

test('FR-PRJ-23 a save given up for a close that is then refused doesn’t stay on Saving…', async () => {
  // This flush ends after the close started; it isn't a close guard, so the close goes ahead.
  let end!: () => void;
  const off = projectStore.addFlush(() => new Promise<void>((r) => (end = r)));
  w().__pfMockHandlers.project_close = () => {
    throw { code: 'unsaved', message: 'a save is waiting' };
  };
  const saving = projectStore.save();
  await act(() => projectStore.close());
  end();
  await act(() => saving);
  off();
  expect(order()).toEqual(['project_close']);
  expect(projectStore.get().project).not.toBeNull();
  expect(projectStore.get().save.kind).toBe('saved');
});

test('FR-PRJ-23 two quick saves make one revision; an edit typed between them gets its own', async () => {
  type('flooded crypt');
  let both = Promise.all([projectStore.save(), projectStore.save()]);
  await act(() => both);
  expect(revisions).toEqual(['', 'flooded crypt']);
  expect(order()).toEqual(['project_put_draft', 'project_save_revision', 'project_save_revision']);
  expect(projectStore.get().save.kind).toBe('unchanged');

  type('flooded hall');
  const first = projectStore.save();
  type('flooded hall, moss');
  both = Promise.all([first, projectStore.save()]);
  await act(() => both);
  expect(revisions.slice(2)).toEqual(['flooded hall', 'flooded hall, moss']);
});

test('FR-PRJ-19 FR-PRJ-23 an edit or a save made while the project is switching never reaches the other project', async () => {
  const release = gatePut();
  let closed!: () => void;
  w().__pfMockHandlers.project_close = () => new Promise<void>((r) => (closed = r));
  // Nothing waits, so the guards let the switch go ahead; the close is slow.
  const opening = projectStore.open('C:/pf-test/library/Maps/other');
  await settle();
  expect(order()).toEqual(['project_close']);
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  type('flooded');
  await act(() => vi.advanceTimersByTimeAsync(DRAFT_SAVE_MS)); // written, and slow to land
  type('flooded crypt');
  await act(() => vi.advanceTimersByTimeAsync(DRAFT_SAVE_MS)); // queued behind it
  vi.useRealTimers();
  const saving = projectStore.save();
  expect(await projectStore.flush()).toBe(false);

  w().__pfMockSnapshot.project_id = '01JPROJECTB000000000000000';
  closed();
  await act(() => Promise.all([opening, saving]));
  await waitFor(() => expect(rgn.get().projectId).toBe('01JPROJECTB000000000000000'));
  release();
  await settle();
  // Only the write sent while the first project was still open.
  expect(order()).toEqual(['project_close', 'project_put_draft']);
  expect(fake.callsOf('project_put_draft')[0]).toMatchObject({
    draft: { final_prompt: 'flooded' },
  });
  expect(revisions).toEqual(['']);
});

test('FR-PRJ-19 FR-PRJ-36 a draft write queued behind a slow one is dropped when Keep other replaces the draft', async () => {
  const release = gatePut();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  type('mine');
  await act(() => vi.advanceTimersByTimeAsync(DRAFT_SAVE_MS)); // written, and slow to land
  type('mine, moss');
  await act(() => vi.advanceTimersByTimeAsync(DRAFT_SAVE_MS)); // queued behind it
  vi.useRealTimers();
  w().__pfMockSnapshot.draft = { final_prompt: 'theirs', model_id: null, controls: {} };
  await act(() => projectStore.resolved('other'));
  expect(rgn.get().prompt).toBe('theirs');
  release();
  await settle();
  const sent = fake.callsOf('project_put_draft').map((c) => (c.draft as Rec).final_prompt);
  expect(sent).not.toContain('mine, moss');
  expect(sent[0]).toBe('mine');
});

test('FR-PRJ-19 a draft write refused because another project opened meanwhile shows no error there', async () => {
  const mine = projectStore.get().project!.project_id;
  let refuse!: () => void;
  const gate = new Promise<void>((r) => (refuse = r));
  let closed!: () => void;
  Object.assign(w().__pfMockHandlers, {
    project_close: () => new Promise<void>((r) => (closed = r)),
    project_put_draft: async () => {
      await gate;
      throw { code: 'unknown_id', message: 'that asset project is not open', field: 'project_id' };
    },
  } satisfies Handlers);
  const opening = projectStore.open('C:/pf-test/library/Maps/other');
  await settle();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  type('flooded');
  await act(() => vi.advanceTimersByTimeAsync(DRAFT_SAVE_MS)); // sent while the project switches
  vi.useRealTimers();
  expect(fake.callsOf('project_put_draft')).toMatchObject([
    { project_id: mine, draft: { final_prompt: 'flooded' } },
  ]);
  w().__pfMockSnapshot.project_id = '01JPROJECTB000000000000000';
  closed();
  await act(() => opening);
  await waitFor(() => expect(rgn.get().projectId).toBe('01JPROJECTB000000000000000'));
  refuse();
  await settle();
  expect(projectStore.get().save.kind).toBe('saved');
  expect(projectStore.get().error).toBeNull();
  expect(rgn.get().trackerNotice).toBeNull();
});

test('FR-PRJ-19 FR-PRJ-23 an accept or a pick whose draft write fails after the project switched is dropped without an error', async () => {
  let fail!: () => void;
  const off = projectStore.addFlush(
    () => new Promise<void>((_, reject) => (fail = () => reject(new Error('refused')))),
  );
  const flushed = projectStore.flush();
  w().__pfMockSnapshot.project_id = '01JPROJECTB000000000000000';
  await act(() => projectStore.open('C:/pf-test/library/Maps/other'));
  fail();
  off();
  await expect(flushed).resolves.toBe(false);
  expect(projectStore.get().save.kind).toBe('saved');
});
