// R101: the window X is a project close: the same guards, then exit; a refused close stays open.
import { afterEach, beforeEach, describe, expect, test } from 'vitest';

import { prjMock, samplePrjSeed, type PrjMockProject } from '../api/mocks/prj';
import { installTestCore } from '../api/mocks/testCore';
import { projectStore } from '../store/project';
import { closeThen } from '../shared/appClose';
import { closingDown, installAppClose, quit } from './appClose';

const core = installTestCore();
const LIB = 'C:/pf-mock/library';
const CRYPT = `${LIB}/Maps/Crypt`;
const offs: (() => void)[] = [];

// Every close request is acked (R109); the tests below check what follows it. The close question
// signal (R110) has its own tests.
const names = () => core.names().filter((n) => n !== 'app_close_ack' && n !== 'app_close_asking');
/** What the UI told the app about close questions (R110), in order. */
const asking = () => core.calls.filter((c) => c.cmd === 'app_close_asking').map((c) => c.input);
const flush = () => new Promise((r) => setTimeout(r, 0));

async function start(patch: Partial<PrjMockProject> | null): Promise<void> {
  const seed = samplePrjSeed(LIB);
  seed.projects[0] = { ...seed.projects[0]!, ...patch };
  core.useHandlers({
    ...prjMock(seed, { emit: core.emit }).handlers,
    app_close_guard: () => null,
    app_close_unguard: () => null,
    app_close_ack: () => true,
    app_close_asking: () => null,
    app_exit: () => null,
  });
  projectStore.reset();
  if (patch) await projectStore.open(CRYPT);
  offs.push(installAppClose());
  await flush();
  core.calls.length = 0;
}

async function pressX(): Promise<void> {
  core.emit('app:close-requested', null);
  await flush();
}

beforeEach(() => projectStore.reset());
afterEach(() => {
  offs.splice(0).forEach((f) => f());
  projectStore.reset();
});

test('R101 the app tells the core its close guards listen', async () => {
  core.useHandlers({ app_close_guard: () => null });
  offs.push(installAppClose());
  await flush();
  expect(names()).toContain('app_close_guard');
});

test('R101 the window X with no project open exits', async () => {
  await start(null);
  await pressX();
  expect(names()).toEqual(['app_exit']);
});

test('R101 FR-PRJ-21 the window X closes the project first, then exits', async () => {
  await start({});
  await pressX();
  expect(names()).toEqual(['project_close', 'app_exit']);
  expect(projectStore.get().project).toBeNull();
});

test('R101 FR-PRJ-21 the window X with a waiting save asks first; Close anyway then exits', async () => {
  await start({ pendingSave: true });
  await pressX();
  expect(names()).toEqual(['project_close']);
  expect(projectStore.get().error?.code).toBe('unsaved');
  expect(projectStore.get().project).not.toBeNull();
  await projectStore.close(true);
  await flush();
  expect(names()).toEqual(['project_close', 'project_close', 'app_exit']);
});

test('R101 FR-PRJ-21 Dismiss drops the quit: a later close only closes', async () => {
  await start({ pendingSave: true });
  await pressX();
  projectStore.clearError();
  await projectStore.close(true);
  await flush();
  expect(names()).not.toContain('app_exit');
});

test('R101 OQ-EXP-09 FR-EDT-28 a held guard holds the exit; cancelling keeps the app open', async () => {
  await start({});
  let answer!: { proceed: () => void; cancel: () => void };
  offs.push(
    projectStore.addCloseGuard((proceed, cancel) => {
      answer = { proceed, cancel };
      return false;
    }),
  );
  await pressX();
  await pressX(); // a second X while the question is open asks nothing more
  expect(names()).toEqual([]);
  answer.cancel();
  await flush();
  expect(names()).toEqual([]);
  expect(projectStore.get().project).not.toBeNull();
  // Asked again and allowed: the close goes on, then the exit.
  await pressX();
  answer.proceed();
  await flush();
  expect(names()).toEqual(['project_close', 'app_exit']);
});

test('R101 R109 FR-PRJ-21 several close requests share one pending close', async () => {
  await start({});
  let answer!: { proceed: () => void };
  offs.push(
    projectStore.addCloseGuard((proceed) => {
      answer = { proceed };
      return false;
    }),
  );
  let settled = 0;
  const first = quit();
  const second = quit();
  void first.then(() => settled++);
  void second.then(() => settled++);
  await flush();
  // Neither request settles before the held close is answered: the second waits with the first.
  expect(settled).toBe(0);
  answer.proceed();
  await Promise.all([first, second]);
  expect(settled).toBe(2);
  expect(names()).toEqual(['project_close', 'app_exit']);
  // Settled: the next request is a new quit.
  expect(quit()).not.toBe(first);
});

test('R109 FR-PRJ-21 every close request is acked at once, also while a quit waits', async () => {
  await start({});
  let cancel!: () => void;
  offs.push(
    projectStore.addCloseGuard((_, c) => {
      cancel = c;
      return false;
    }),
  );
  await pressX();
  await pressX();
  expect(core.names().filter((n) => n === 'app_close_ack')).toHaveLength(2);
  expect(names()).toEqual([]);
  cancel(); // the quit settles: nothing carries over to the next test
  await flush();
});

test('R109 FR-PRJ-21 removing the listener (an unmount) un-guards, so X closes', async () => {
  await start(null);
  offs.pop()!();
  await flush();
  expect(names()).toEqual(['app_close_unguard']);
  await pressX();
  expect(core.names()).toEqual(['app_close_unguard']);
});

test('R109 R101 a close request not sent by the app (another window) is ignored', async () => {
  await start({});
  core.useHandlers({ ...core.handlersSnapshot(), app_close_ack: () => false });
  await pressX();
  expect(core.names()).toEqual(['app_close_ack']);
  expect(projectStore.get().project).not.toBeNull();
});

test('R110 FR-PRJ-21 the Close anyway question pauses the quit deadline while it shows', async () => {
  await start({ pendingSave: true });
  await pressX();
  expect(asking()).toEqual([{ asking: true, cancel: false }]);
  await projectStore.close(true);
  await flush();
  // Answered: the deadline starts over for the close, which then exits.
  expect(asking()).toEqual([
    { asking: true, cancel: false },
    { asking: false, cancel: false },
  ]);
  expect(names()).toContain('app_exit');
});

test('R110 FR-PRJ-21 dismissing the Close anyway question cancels the quit', async () => {
  await start({ pendingSave: true });
  await pressX();
  projectStore.clearError();
  await flush();
  expect(asking()).toContainEqual({ asking: false, cancel: false });
  expect(asking().at(-1)).toEqual({ asking: false, cancel: true });
  expect(names()).not.toContain('app_exit');
});

test('R110 OQ-EXP-09 the export question pauses the deadline; Keep exporting cancels the quit', async () => {
  await start({});
  projectStore.setCloseQuestion('export', true); // the export question is on screen
  await flush();
  expect(asking()).toEqual([{ asking: true, cancel: false }]);
  let cancel!: () => void;
  offs.push(
    projectStore.addCloseGuard((_, c) => {
      cancel = c;
      return false;
    }),
  );
  await pressX();
  expect(asking()).toHaveLength(1);
  projectStore.setCloseQuestion('export', false);
  cancel(); // Keep exporting
  await flush();
  expect(asking()).toEqual([
    { asking: true, cancel: false },
    { asking: false, cancel: false },
    { asking: false, cancel: true },
  ]);
  expect(names()).toEqual([]);
});

test('R110 a close that just runs (a held flush, no question) never pauses the deadline', async () => {
  await start({});
  let proceed!: () => void;
  offs.push(
    projectStore.addCloseGuard((p) => {
      proceed = p;
      return false;
    }),
  );
  await pressX();
  proceed();
  await flush();
  expect(asking()).toEqual([]);
  expect(names()).toEqual(['project_close', 'app_exit']);
});

// FR-UPD-08, 09: the same guard run with the update's install as its final action.
describe('Install & restart (FR-UPD-08, 09)', () => {
  let installs = 0;
  const install = async () => {
    installs++;
  };
  beforeEach(() => {
    installs = 0;
  });

  test('FR-UPD-08 the guards run first, then the install; no exit', async () => {
    await start({});
    await closeThen(install);
    expect(names()).toEqual(['project_close']);
    expect(installs).toBe(1);
  });

  test('FR-UPD-08 with no project open the install runs at once', async () => {
    await start(null);
    await closeThen(install);
    expect(installs).toBe(1);
    expect(names()).toEqual([]);
  });

  test('FR-UPD-08 a cancelled guard means no install and the project stays open', async () => {
    await start({});
    offs.push(projectStore.addCloseGuard((_, cancel) => (cancel(), false)));
    await closeThen(install);
    expect(installs).toBe(0);
    expect(projectStore.get().project).not.toBeNull();
    expect(names()).not.toContain('app_exit');
  });

  test('FR-UPD-08 on unsaved: Cancel (dismiss) installs nothing; Close anyway installs', async () => {
    await start({ pendingSave: true });
    await closeThen(install);
    expect(projectStore.get().error?.code).toBe('unsaved');
    projectStore.clearError();
    await flush();
    expect(installs).toBe(0);
    expect(names()).toEqual(['project_close']);
    // Asked again, and Close anyway this time.
    await closeThen(install);
    await projectStore.close(true);
    await flush();
    expect(installs).toBe(1);
    expect(names()).not.toContain('app_exit');
  });

  test('FR-UPD-09 a quit during the guard run joins it and ends in app_exit', async () => {
    await start({});
    let answer!: { proceed: () => void };
    let asked = 0;
    offs.push(
      projectStore.addCloseGuard((proceed) => {
        asked++;
        answer = { proceed };
        return false;
      }),
    );
    const run = closeThen(install);
    await flush();
    await pressX();
    expect(asked).toBe(1);
    answer.proceed();
    await run;
    await flush();
    expect(asked).toBe(1);
    expect(installs).toBe(0);
    expect(names()).toEqual(['project_close', 'app_exit']);
  });

  test('FR-UPD-09 a quit while the unsaved question shows joins: Close anyway exits, no install', async () => {
    await start({ pendingSave: true });
    await closeThen(install);
    await pressX();
    // No second close, no second question.
    expect(names()).toEqual(['project_close']);
    await projectStore.close(true);
    await flush();
    expect(installs).toBe(0);
    expect(names()).toEqual(['project_close', 'project_close', 'app_exit']);
  });

  test('FR-UPD-09 a quit during the download abandons it and exits', async () => {
    await start(null);
    let finished!: () => void;
    const run = closeThen(
      () =>
        new Promise<void>((r) => {
          installs++;
          finished = r;
        }),
    );
    await flush();
    expect(installs).toBe(1);
    expect(closingDown()).toBe(true);
    await pressX();
    expect(names()).toEqual(['app_exit']);
    finished();
    await run;
    expect(closingDown()).toBe(false);
  });

  test('FR-UPD-08 an update joining a quit is dropped', async () => {
    await start({});
    let answer!: { proceed: () => void };
    offs.push(
      projectStore.addCloseGuard((proceed) => {
        answer = { proceed };
        return false;
      }),
    );
    const q = quit();
    await flush();
    const u = closeThen(install);
    answer.proceed();
    await Promise.all([q, u]);
    expect(installs).toBe(0);
    expect(names()).toEqual(['project_close', 'app_exit']);
  });
});
