// MCP slice 5 (window follows): PRJ's store follows another caller's commits (FR-PRJ-60), folder
// events (FR-PRJ-61) and opens a project for a show request through the close guards
// (FR-PRJ-62, FR-MCP-21).
import { afterEach, beforeEach, expect, test } from 'vitest';

import type { ProjectSnapshot } from '../api';
import { prjMock, samplePrjSeed } from '../api/mocks/prj';
import { installTestCore } from '../api/mocks/testCore';
import { projectStore, type CloseGuard } from './project';

const core = installTestCore();
const LIB = 'C:/pf-mock/library';
const CRYPT = `${LIB}/Maps/Crypt`;
const HARBOUR = `${LIB}/Maps/Harbour`;
const offs: (() => void)[] = [];
/** What `project_get` changes (another caller's commit). */
let foreign: Partial<ProjectSnapshot> = {};

const guard = (g: CloseGuard) => offs.push(projectStore.addCloseGuard(g));
const cmds = () => core.calls.map((c) => c.cmd);
const tick = () => new Promise((r) => setTimeout(r, 0));

async function setup(pendingSave = false): Promise<void> {
  const seed = samplePrjSeed(LIB);
  if (pendingSave) seed.projects = seed.projects.map((p) => ({ ...p, pendingSave: true }));
  const h = prjMock(seed, { emit: core.emit }).handlers;
  core.useHandlers({
    ...h,
    project_get: (i) => {
      const p = h.project_get!(i) as ProjectSnapshot | null;
      return p && { ...p, ...foreign };
    },
  });
  projectStore.reset();
  await projectStore.open(CRYPT);
  core.calls.length = 0;
}

beforeEach(async () => {
  foreign = {};
  offs.push(projectStore.subscribe(() => undefined)); // starts listening
  await setup();
});

afterEach(() => {
  offs.splice(0).forEach((f) => f());
  projectStore.reset();
});

test('FR-PRJ-60 FR-MCP-20 a foreign head_revision reloads the snapshot (base image, layers, warnings)', async () => {
  const before = projectStore.get();
  const held = before.project!.head_revision;
  foreign = {
    head_revision: 'rev-agent',
    original_image_id: 'base-agent',
    layers: [
      {
        id: 'base-agent',
        kind: 'base',
        file: 'working/001 crypt 01.png',
        cx: 0,
        cy: 0,
        scale: 1,
        rotation: 0,
        opacity: 1,
        visible: true,
      },
    ],
  };
  core.emit('project:committed', { seq: 9, head_revision: 'rev-agent' });
  await tick();
  await tick();
  const after = projectStore.get();
  expect(cmds()).toContain('project_get');
  expect(after.project!.head_revision).toBe('rev-agent');
  expect(after.project!.original_image_id).toBe('base-agent');
  expect(after.project!.head_revision).not.toBe(held);
  expect(after.revision).toBeGreaterThan(before.revision);
  // Never a draft write from the reload.
  expect(cmds()).not.toContain('project_put_draft');
});

test('FR-PRJ-60 a commit on the head the window holds reads nothing (a draft save)', async () => {
  const head = projectStore.get().project!.head_revision!;
  core.emit('project:committed', { seq: 9, head_revision: head });
  core.emit('project:committed', { seq: 10 }); // older emitters: no head
  await tick();
  expect(cmds()).not.toContain('project_get');
});

test('FR-PRJ-60 a cleared open-time warning stays cleared after the reload', async () => {
  foreign = {
    head_revision: 'rev-agent',
    warnings: [{ code: 'resumable', message: 'A job was running' }],
  };
  projectStore.clearWarning('resumable');
  core.emit('project:committed', { seq: 9, head_revision: 'rev-agent' });
  await tick();
  await tick();
  expect(projectStore.get().project!.head_revision).toBe('rev-agent');
  expect(projectStore.get().project!.warnings.map((w) => w.code)).not.toContain('resumable');
});

test('FR-PRJ-60 only the window’s own restore counts as its own (the draft re-apply gate)', async () => {
  expect(projectStore.isOwnRestore('rev-agent')).toBe(false);
  const first = projectStore.get().project!.revisions[0]!.id;
  await projectStore.restore(first);
  const head = projectStore.get().project!.head_revision;
  expect(projectStore.isOwnRestore(head)).toBe(true);
  expect(projectStore.isOwnRestore('rev-agent')).toBe(false);
});

test('FR-PRJ-61 project:folder-changed re-lists that folder of the open project only', async () => {
  const id = projectStore.get().project!.project_id;
  const before = projectStore.get().folders.references ?? 0;
  core.emit('project:folder-changed', { project_id: id, folder: 'references' });
  await tick();
  expect(projectStore.get().folders.references).toBe(before + 1);
  core.emit('project:folder-changed', { project_id: 'other', folder: 'references' });
  await tick();
  expect(projectStore.get().folders.references).toBe(before + 1);
});

test('FR-PRJ-62 FR-MCP-21 show runs the close guards, then opens the project', async () => {
  const asked: string[] = [];
  guard((proceed) => {
    asked.push('flush');
    queueMicrotask(proceed);
    return false;
  });
  expect(await projectStore.show(HARBOUR)).toBe('opened');
  expect(asked).toEqual(['flush']);
  expect(cmds()).toEqual(expect.arrayContaining(['project_close', 'project_open']));
  expect(projectStore.get().project!.name).toBe('Harbour');
});

test('FR-PRJ-62 a cancelled guard question (Keep exporting) refuses: the project stays open', async () => {
  guard((_proceed, cancel) => {
    cancel();
    return false;
  });
  expect(await projectStore.show(HARBOUR)).toBe('cancelled');
  expect(cmds()).not.toContain('project_close');
  expect(projectStore.get().project!.name).toBe('Crypt');
});

test('FR-PRJ-62 a close PRJ refuses with unsaved answers unsaved and asks "Close anyway?"', async () => {
  await setup(true);
  expect(await projectStore.show(HARBOUR)).toBe('unsaved');
  expect(projectStore.get().project!.name).toBe('Crypt');
  expect(projectStore.get().error?.code).toBe('unsaved');
});

test('FR-PRJ-62 the open project (any slashes or case) is opened at once, without guards', async () => {
  let asked = 0;
  guard(() => {
    asked++;
    return true;
  });
  expect(await projectStore.show(CRYPT.replace(/\//g, '\\').toUpperCase())).toBe('opened');
  expect(asked).toBe(0);
  expect(cmds()).not.toContain('project_open');
});
