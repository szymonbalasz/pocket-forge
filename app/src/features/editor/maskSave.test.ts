// BL-51: a mask stroke waits up to 2 s for its submit, so a save writes it first (FR-PRJ-19, 23).
// The real hand-off and the real registration (`saveMaskFirst`), as the canvas wires them.
import { afterEach, beforeEach, expect, test } from 'vitest';

import { prjMock, samplePrjSeed } from '../../api/mocks/prj';
import { installTestCore } from '../../api/mocks/testCore';
import { projectStore } from '../../store/project';
import { saveMaskFirst } from './bridge';
import { MaskController } from './MaskController';
import { coreHandoff, MaskSync } from './maskHandoff';
import { UndoStack } from './undo';

const core = installTestCore();
const LIB = 'C:/pf-mock/library';
let sync: MaskSync;
let off: () => void;
let ctl: MaskController;

const order = () =>
  core
    .names()
    .filter((c) => ['edt_mask_submit', 'project_save_revision', 'project_close'].includes(c));
const refuse = () => {
  throw { code: 'locked', message: 'the file is locked' };
};
const submit = (input: Record<string, unknown>) => ({ mask_id: 'M1', rect: input.rect });

function stroke(x: number) {
  ctl.beginStroke({ x, y: 30 }, 'paint', 6, 1);
  ctl.moveStroke({ x: x + 10, y: 30 });
  ctl.endStroke();
}

beforeEach(async () => {
  const { handlers } = prjMock(samplePrjSeed(LIB), { emit: core.emit });
  core.useHandlers({ ...handlers, edt_mask_submit: submit });
  projectStore.reset();
  await projectStore.open(`${LIB}/Maps/Crypt`);
  ctl = new MaskController({
    undo: new UndoStack(),
    view: { reset: () => undefined, update: () => undefined },
    setRegion: () => undefined,
    onChange: () => sync.changed(),
  });
  sync = new MaskSync({
    projectId: projectStore.get().project!.project_id,
    handoff: coreHandoff,
    buffer: () => ctl.buffer,
    version: () => ctl.version,
    stroking: () => ctl.stroking,
    readOnly: () => false,
    onStatus: () => undefined,
  });
  ctl.applyValidated({
    inner: { x: 10, y: 20, w: 30, h: 20 },
    outer: { x: 0, y: 0, w: 50, h: 40 },
  });
  off = saveMaskFirst(() => sync);
  core.calls.length = 0;
});
afterEach(() => {
  off();
  sync.dispose();
  projectStore.reset();
});

test('FR-PRJ-23 FR-PRJ-19 a save right after a stroke submits the mask before the revision', async () => {
  stroke(14);
  await projectStore.save('masked');
  expect(order()).toEqual(['edt_mask_submit', 'project_save_revision']);
  expect(sync.pending).toBe(false);
  // Nothing painted since: the next save has nothing to write first.
  await projectStore.save('again');
  expect(order().slice(2)).toEqual(['project_save_revision']);
});

test('FR-PRJ-23 FR-PRJ-21 a mask that can’t be written makes no revision and the save shows it', async () => {
  const base = core.handlersSnapshot();
  core.useHandlers({ ...base, edt_mask_submit: refuse });
  stroke(14);
  await projectStore.save('masked');
  expect(order()).toEqual(['edt_mask_submit']);
  expect(projectStore.get().save).toMatchObject({ kind: 'failed', code: 'locked' });
  core.useHandlers(base);
  await projectStore.save('masked');
  expect(order()).toEqual(['edt_mask_submit', 'project_save_revision']);
  expect(projectStore.get().save.kind).toBe('saved');
});

test('FR-PRJ-19 R55 closing uses the same write: the mask goes first, and a failed one still closes', async () => {
  core.useHandlers({ ...core.handlersSnapshot(), edt_mask_submit: refuse });
  stroke(14);
  await projectStore.close();
  expect(order()).toEqual(['edt_mask_submit', 'project_close']);
  expect(projectStore.get().project).toBeNull();
});
