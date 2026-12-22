// PRJ's close guards (R51, R55): a feature holds the close (EDT's last mask submit, EXP's prompt)
// and lets it go on; `close` resolves once it really closed, so callers can check the outcome.
import { afterEach, beforeEach, expect, test } from 'vitest';

import { ApiError } from '../api';
import { prjMock, samplePrjSeed } from '../api/mocks/prj';
import { installTestCore } from '../api/mocks/testCore';
import { folderMoved, projectStore, type CloseGuard } from './project';

const core = installTestCore();
const LIB = 'C:/pf-mock/library';
const CRYPT = `${LIB}/Maps/Crypt`;
const offs: (() => void)[] = [];

const guard = (g: CloseGuard) => offs.push(projectStore.addCloseGuard(g));
const cmds = () => core.calls.map((c) => c.cmd);

beforeEach(async () => {
  core.useHandlers(prjMock(samplePrjSeed(LIB), { emit: core.emit }).handlers);
  projectStore.reset();
  await projectStore.open(CRYPT);
  core.calls.length = 0;
});

afterEach(() => {
  offs.splice(0).forEach((f) => f());
  projectStore.reset();
});

test('FR-EDT-28 R55 a held close waits for the guard, then closes; close resolves after it', async () => {
  let release!: () => void;
  guard((proceed) => {
    release = proceed;
    return false;
  });
  let done = false;
  const closing = projectStore.close().then(() => (done = true));
  await Promise.resolve();
  expect(done).toBe(false);
  expect(cmds()).not.toContain('project_close');
  release();
  await closing;
  expect(cmds()).toContain('project_close');
  expect(projectStore.get().project).toBeNull();
});

test('R55 proceeding from a held guard still asks the guards after it', async () => {
  const asked: string[] = [];
  guard((proceed) => {
    asked.push('mask');
    queueMicrotask(proceed);
    return false;
  });
  guard((_proceed, cancel) => {
    asked.push('export');
    cancel(); // "Cancel the export and close?" → no
    return false;
  });
  await projectStore.close();
  expect(asked).toEqual(['mask', 'export']);
  expect(cmds()).not.toContain('project_close');
  expect(projectStore.get().project).not.toBeNull();
});

test('FR-PRJ-14 R55 opening another project asks the guards before closing this one', async () => {
  let held = 0;
  guard((proceed) => {
    held++;
    queueMicrotask(proceed);
    return false;
  });
  expect(await projectStore.open(`${LIB}/Maps/Harbour`)).toBe(true);
  expect(held).toBe(1);
  expect(projectStore.get().project?.name).toBe('Harbour');
  expect(cmds().indexOf('project_close')).toBeLessThan(cmds().indexOf('project_open'));
});

const openId = () => projectStore.get().project!.project_id;

test('FR-PRJ-19 FR-PRJ-21 a failed draft write shows on its own project only', () => {
  const io = new ApiError({ code: 'io', message: 'disk full' });
  projectStore.draftSaveFailed(io, 'another project');
  expect(projectStore.get().save.kind).toBe('saved');
  // The core has the next project open already, this window doesn't yet.
  const refused = { code: 'unknown_id', message: 'not open', field: 'project_id' };
  projectStore.draftSaveFailed(new ApiError(refused), openId());
  expect(projectStore.get().save.kind).toBe('saved');
  projectStore.draftSaveFailed(io, openId());
  expect(projectStore.get().save).toMatchObject({ kind: 'failed', code: 'io' });
});

test('FR-PRJ-21 a restore that couldn’t write never says Saved', async () => {
  const fail = (code: string) => () => Promise.reject({ code, message: `core: ${code}` });
  const base = core.handlersSnapshot();
  projectStore.draftSaveFailed({ code: 'locked', message: 'locked' }, openId());
  core.useHandlers({ ...base, project_restore_revision: fail('locked') });
  await projectStore.restore('r0');
  expect(projectStore.get().save).toMatchObject({ kind: 'failed', code: 'locked' });
  core.useHandlers({ ...base, project_restore_revision: fail('conflict') });
  await projectStore.restore('r0');
  expect(projectStore.get().save.kind).toBe('conflict');
  // Refused without writing anything: the segment stays as it was (still failed).
  projectStore.draftSaveFailed({ code: 'locked', message: 'locked' }, openId());
  core.useHandlers({ ...base, project_restore_revision: fail('unknown_id') });
  await projectStore.restore('r0');
  expect(projectStore.get().save.kind).toBe('failed');
  expect(projectStore.get().error?.code).toBe('unknown_id');
});

test('FR-PRJ-23 a save or restore answered after the project closed changes nothing', async () => {
  const base = core.handlersSnapshot();
  let reject!: (e: unknown) => void;
  const pending = () => new Promise((_r, rej) => (reject = rej));
  for (const run of [() => projectStore.restore('r0'), () => projectStore.save()]) {
    await projectStore.open(CRYPT);
    core.useHandlers({
      ...base,
      project_restore_revision: pending,
      project_save_revision: pending,
    });
    const p = run();
    await Promise.resolve();
    await projectStore.close();
    reject({ code: 'locked', message: 'locked' });
    await p;
    expect(projectStore.get().project).toBeNull();
    expect(projectStore.get().save).toEqual({ kind: 'saved', at: '' });
  }
});

test('FR-PRJ-21 opening another project never drops this one’s waiting save', async () => {
  const seed = samplePrjSeed(LIB);
  seed.projects[0] = { ...seed.projects[0]!, pendingSave: true };
  core.useHandlers(prjMock(seed, { emit: core.emit }).handlers);
  projectStore.reset();
  await projectStore.open(CRYPT);
  core.calls.length = 0;
  expect(await projectStore.open(`${LIB}/Maps/Harbour`)).toBe(false);
  expect(cmds()).toEqual(['project_close']);
  expect(projectStore.get().project?.name).toBe('Crypt');
  expect(projectStore.get().error?.code).toBe('unsaved');
  expect(projectStore.get()).toMatchObject({ busy: false, opening: null });
});

// ── FR-PRJ-56, 57 (#62): rename and delete of the open project ─────────────────────────────

async function openWith(patch: Record<string, unknown>) {
  const seed = samplePrjSeed(LIB);
  seed.projects[0] = { ...seed.projects[0]!, ...patch };
  core.useHandlers(prjMock(seed, { emit: core.emit }).handlers);
  projectStore.reset();
  await projectStore.open(CRYPT);
  core.calls.length = 0;
}

test('FR-PRJ-56 rename flushes through the guards first, then renames and takes the new snapshot: same project, no folder-moved state', async () => {
  const before = projectStore.get().project!;
  const order: string[] = [];
  guard((proceed, _cancel, why) => {
    // The debounced draft is flushed before the rename is sent; the guard is told it is a
    // rename, so a question is worded for it (R111: "Cancel the export and rename?").
    order.push(`guard:${why}:${cmds().includes('project_rename')}`);
    queueMicrotask(proceed);
    return false;
  });
  expect(await projectStore.rename('  Vault ')).toBeNull();
  expect(order).toEqual(['guard:rename:false']);
  expect(cmds()).toEqual(['project_rename', 'project_get']);
  expect(core.calls[0]!.input).toEqual({ path: CRYPT, name: 'Vault' });
  const after = projectStore.get();
  expect(after.project).toMatchObject({
    name: 'Vault',
    project_dir: `${LIB}/Maps/Vault`,
    project_id: before.project_id,
    head_revision: before.head_revision,
  });
  expect(folderMoved(after)).toBe(false);
  expect(after.save.kind).toBe('saved');
  expect(after.error).toBeNull();
});

test('FR-PRJ-56 the same name sends nothing; a guard that cancels renames nothing', async () => {
  expect(await projectStore.rename('Crypt')).toBeNull();
  expect(cmds()).toEqual([]);
  guard((_proceed, cancel) => {
    cancel();
    return false;
  });
  expect(await projectStore.rename('Vault')).toBeNull();
  expect(cmds()).toEqual([]);
  expect(projectStore.get().project?.name).toBe('Crypt');
});

test('FR-PRJ-56 a refused rename returns the error and leaves the project open under its old name', async () => {
  expect((await projectStore.rename('harbour'))?.code).toBe('name_taken');
  expect(projectStore.get().project?.name).toBe('Crypt');
  for (const [patch, code] of [
    [{ jobActive: true }, 'job_active'],
    [{ pendingSave: true }, 'unsaved'],
    [{ folderLocked: true }, 'locked'],
    [{ warnings: [{ code: 'folder_moved', message: 'moved' }] }, 'not_found'],
  ] as const) {
    await openWith(patch);
    expect((await projectStore.rename('Vault'))?.code, code).toBe(code);
    expect(projectStore.get().project).toMatchObject({ name: 'Crypt', project_dir: CRYPT });
    // The banner is for closing only: a refused rename shows under the name.
    expect(projectStore.get().error).toBeNull();
  }
});

test('FR-PRJ-56 if nothing is open after a failed rename, home shows', async () => {
  const base = core.handlersSnapshot();
  core.useHandlers({
    ...base,
    project_rename: () => Promise.reject({ code: 'io', message: 'the folder is gone' }),
    project_get: () => null,
  });
  expect((await projectStore.rename('Vault'))?.code).toBe('io');
  expect(projectStore.get().project).toBeNull();
});

test('FR-PRJ-57 remove (after the confirmation) asks the guards as a delete, then deletes the open project and shows home', async () => {
  const order: string[] = [];
  guard((proceed, _cancel, why) => {
    order.push(`guard:${why}:${cmds().includes('project_delete')}`);
    queueMicrotask(proceed);
    return false;
  });
  const gone: string[] = [];
  offs.push(
    projectStore.onDeleted((dir, projectId) => {
      // Told before home shows: the project is still the open one here.
      gone.push(`${dir}:${projectStore.get().project?.name}`);
      expect(projectId).toBe(projectStore.get().project?.project_id);
    }),
  );
  expect(await projectStore.remove()).toBeNull();
  expect(order).toEqual(['guard:delete:false']);
  expect(cmds()).toEqual(['project_delete']);
  expect(core.calls[0]!.input).toEqual({ path: CRYPT });
  expect(gone).toEqual([`${CRYPT}:Crypt`]);
  expect(projectStore.get().project).toBeNull();
});

test('FR-PRJ-57 a guard that cancels after the confirmation deletes nothing', async () => {
  guard((_proceed, cancel) => {
    cancel(); // "Keep exporting"
    return false;
  });
  const gone: string[] = [];
  offs.push(projectStore.onDeleted((dir) => gone.push(dir)));
  expect(await projectStore.remove()).toBeNull();
  expect(cmds()).toEqual([]);
  expect(gone).toEqual([]);
  expect(projectStore.get().project?.name).toBe('Crypt');
});

test('FR-PRJ-57 a refused delete returns the error and the project stays open', async () => {
  await openWith({ jobActive: true });
  expect((await projectStore.remove())?.code).toBe('job_active');
  expect(projectStore.get().project?.name).toBe('Crypt');
  await openWith({ folderLocked: true });
  expect((await projectStore.remove())?.code).toBe('locked');
  expect(projectStore.get().project?.project_dir).toBe(CRYPT);
});
