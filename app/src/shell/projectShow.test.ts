// FR-PRJ-62, FR-MCP-21, FR-MCP-25: `project:show-requested` opens the project through the close
// guards and is answered with `project_show_answer`; one window dialog at a time.
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { prjMock, samplePrjSeed } from '../api/mocks/prj';
import { installTestCore } from '../api/mocks/testCore';
import { holdWindow, resetDialogHolds, windowHeld } from '../shared/dialogs';
import { projectStore, type CloseGuard } from '../store/project';
import { guardedClose } from './appClose';
import { installProjectShow, SHOW_TIMEOUT_MS } from './projectShow';

const core = installTestCore();
const LIB = 'C:/pf-mock/library';
const CRYPT = `${LIB}/Maps/Crypt`;
const HARBOUR = `${LIB}/Maps/Harbour`;
const offs: (() => void)[] = [];
const answers = () => core.calls.filter((c) => c.cmd === 'project_show_answer').map((c) => c.input);
const tick = () => new Promise((r) => setTimeout(r, 0));
const settle = async () => {
  for (let i = 0; i < 6; i++) await tick();
};

function addDialog(): HTMLElement {
  const el = document.createElement('div');
  el.setAttribute('role', 'dialog');
  document.body.appendChild(el);
  return el;
}

beforeEach(async () => {
  core.useHandlers({
    ...prjMock(samplePrjSeed(LIB), { emit: core.emit }).handlers,
    project_show_answer: () => ({}),
  });
  projectStore.reset();
  await projectStore.open(CRYPT);
  offs.push(installProjectShow());
  await tick();
  core.calls.length = 0;
});

afterEach(() => {
  vi.useRealTimers();
  offs.splice(0).forEach((f) => f());
  resetDialogHolds();
  document.body.innerHTML = '';
  projectStore.reset();
});

test('FR-PRJ-62 FR-MCP-21 a show request opens the project through the guards and answers opened', async () => {
  let asked = 0;
  offs.push(
    projectStore.addCloseGuard((proceed) => {
      asked++;
      queueMicrotask(proceed);
      return false;
    }),
  );
  core.emit('project:show-requested', { request_id: 'q1', path: HARBOUR });
  await settle();
  expect(asked).toBe(1);
  expect(projectStore.get().project!.name).toBe('Harbour');
  expect(answers()).toEqual([{ request_id: 'q1', outcome: 'opened' }]);
});

test('FR-PRJ-62 a cancelled guard answers refused owner_cancelled', async () => {
  const g: CloseGuard = (_p, cancel) => {
    cancel();
    return false;
  };
  offs.push(projectStore.addCloseGuard(g));
  core.emit('project:show-requested', { request_id: 'q1', path: HARBOUR });
  await settle();
  expect(projectStore.get().project!.name).toBe('Crypt');
  expect(answers()).toEqual([{ request_id: 'q1', outcome: 'refused', reason: 'owner_cancelled' }]);
});

test('FR-PRJ-62 a failed open (the project is gone) answers refused owner_cancelled', async () => {
  core.emit('project:show-requested', { request_id: 'q1', path: `${LIB}/Maps/Nope` });
  await settle();
  expect(answers()).toEqual([{ request_id: 'q1', outcome: 'refused', reason: 'owner_cancelled' }]);
});

test('FR-MCP-25 FR-PRJ-62 a show request waits while a dialog is open, then runs', async () => {
  const dialog = addDialog();
  core.emit('project:show-requested', { request_id: 'q1', path: HARBOUR });
  await settle();
  expect(core.calls.map((c) => c.cmd)).not.toContain('project_open');
  expect(answers()).toEqual([]);
  dialog.remove();
  await settle();
  expect(answers()).toEqual([{ request_id: 'q1', outcome: 'opened' }]);
});

test('FR-MCP-25 a show request waits behind a queued Agent job dialog; the dialog waits while it runs', async () => {
  holdWindow('agent-confirm', true);
  core.emit('project:show-requested', { request_id: 'q1', path: HARBOUR });
  await settle();
  expect(answers()).toEqual([]);

  // While it runs (its guard question is open), the Agent job dialog waits for it.
  let release!: () => void;
  offs.push(
    projectStore.addCloseGuard((proceed) => {
      release = proceed;
      return false;
    }),
  );
  holdWindow('agent-confirm', false);
  await settle();
  expect(release).toBeTypeOf('function');
  // The Agent job dialog's own check (agentQueue `otherDialogOpen`).
  expect(windowHeld('agent-confirm')).toBe(true);
  release();
  await settle();
  expect(answers()).toEqual([{ request_id: 'q1', outcome: 'opened' }]);
  expect(windowHeld('agent-confirm')).toBe(false);
});

test('FR-PRJ-62 two requests run one after the other', async () => {
  core.emit('project:show-requested', { request_id: 'q1', path: HARBOUR });
  core.emit('project:show-requested', { request_id: 'q2', path: CRYPT });
  await settle();
  await settle();
  expect(answers()).toEqual([
    { request_id: 'q1', outcome: 'opened' },
    { request_id: 'q2', outcome: 'opened' },
  ]);
  expect(projectStore.get().project!.name).toBe('Crypt');
});

test('FR-PRJ-62 a guard question answered after the 30 s doesn’t open the project; the window is free again', async () => {
  vi.useFakeTimers();
  let release!: () => void;
  offs.push(
    projectStore.addCloseGuard((proceed) => {
      release = proceed;
      return false;
    }),
  );
  core.emit('project:show-requested', { request_id: 'q1', path: HARBOUR });
  await vi.advanceTimersByTimeAsync(10);
  expect(windowHeld('agent-confirm')).toBe(true);
  await vi.advanceTimersByTimeAsync(SHOW_TIMEOUT_MS);
  // Expired: the Agent job dialog no longer waits for it.
  expect(windowHeld('agent-confirm')).toBe(false);
  release();
  await vi.advanceTimersByTimeAsync(10);
  expect(core.calls.map((c) => c.cmd)).not.toContain('project_open');
  expect(answers()).toEqual([]);
  expect(projectStore.get().project!.name).toBe('Crypt');
});

test('FR-PRJ-62 a request still waiting after 30 s is dropped (the core answered timeout)', async () => {
  vi.useFakeTimers();
  const dialog = addDialog();
  core.emit('project:show-requested', { request_id: 'q1', path: HARBOUR });
  await vi.advanceTimersByTimeAsync(SHOW_TIMEOUT_MS + 10);
  dialog.remove();
  await vi.advanceTimersByTimeAsync(10);
  expect(answers()).toEqual([]);
  expect(projectStore.get().project!.name).toBe('Crypt');
});

test('FR-UPD-09 a show request after the update passed its guards is refused owner_cancelled', async () => {
  let finished!: () => void;
  const run = guardedClose(() => new Promise<void>((r) => (finished = r)));
  await settle();
  expect(projectStore.get().project).toBeNull();
  core.emit('project:show-requested', { request_id: 'q-upd', path: HARBOUR });
  await settle();
  expect(answers()).toEqual([
    { request_id: 'q-upd', outcome: 'refused', reason: 'owner_cancelled' },
  ]);
  expect(projectStore.get().project).toBeNull();
  finished();
  await run;
});
