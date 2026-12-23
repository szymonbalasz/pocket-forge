// FR-EXP-34 (MCP slice 5): an export another caller started (an agent through the MCP endpoint)
// shows as a non-blocking line in the Export panel; Start reads busy while it runs; the panel's
// settings don't change; the window's own and menu exports never show as an agent's.
import { beforeEach, expect, test, vi } from 'vitest';

import type { ExportPlan } from '../../api';

const h = vi.hoisted(() => {
  const handlers = new Map<string, (p: unknown) => void>();
  return {
    handlers,
    emit: (event: string, payload: unknown) => handlers.get(event)?.(payload),
    exp: {
      getSettings: vi.fn(),
      setSettings: vi.fn(),
      plan: vi.fn(),
      start: vi.fn(),
      cancel: vi.fn(),
      prefetchOriginal: vi.fn(),
    },
  };
});

vi.mock('../../api', async (importOriginal) => {
  const real = await importOriginal<typeof import('../../api')>();
  return {
    ...real,
    api: { export: h.exp, project: {} },
    onEvent: async (name: string, fn: (p: unknown) => void) => {
      h.handlers.set(name, fn);
      return () => h.handlers.delete(name);
    },
  };
});

const { exportStore } = await import('./store');
const { startState, AGENT_BUSY } = await import('./view');

const plan = (p: Partial<ExportPlan> = {}): ExportPlan => ({
  width: 4200,
  height: 5600,
  scale: 1,
  formats: [{ format: 'png', available: true, reason: null }],
  path: 'exports/Crypt.png',
  exists: null,
  transparent: false,
  est_peak_mib: 60,
  warnings: [],
  ...p,
});

const done = (id: string) => ({
  export_id: id,
  path: String.raw`C:\lib\Maps\Crypt\exports\Crypt 70px.png`,
  width: 4200,
  height: 5600,
  bytes: 1234,
  format: 'png',
  fallback: null,
  record_saved: true,
});

beforeEach(async () => {
  exportStore.reset();
  for (const f of Object.values(h.exp)) f.mockReset();
  h.exp.getSettings.mockResolvedValue({
    grid: { mode: 'cells', cols: 30, rows: 40 },
    target_px_per_square: null,
    format: 'png',
    source_px_per_square: 140,
  });
  h.exp.plan.mockResolvedValue(plan());
  h.exp.prefetchOriginal.mockResolvedValue(null);
  h.exp.start.mockResolvedValue({ export_id: 'mine' });
  await exportStore.listen();
  await exportStore.bind('p1');
});

test('FR-EXP-34 an agent export shows its phase and progress, then "Agent export: <file>"', async () => {
  const form = exportStore.get().form;
  h.emit('export:progress', { export_id: 'agent1', phase: 'compose', fraction: 0.4 });
  expect(exportStore.get().agentRun).toMatchObject({
    exportId: 'agent1',
    phase: 'compose',
    fraction: 0.4,
    outcome: null,
  });
  expect(exportStore.get().run).toBeNull(); // not the panel's own run
  // FR-MCP-20: shown without a click: the section opens.
  expect(exportStore.get().expanded).toBe(true);
  expect(exportStore.agentBusy()).toBe(true);
  const plans = h.exp.plan.mock.calls.length;
  h.exp.plan.mockResolvedValue(plan({ exists: { bytes: 1234, mtime: '2026-12-04T10:00:00Z' } }));
  h.emit('export:done', done('agent1'));
  expect(exportStore.get().agentRun?.outcome).toEqual({ kind: 'done', file: 'Crypt 70px.png' });
  expect(exportStore.agentBusy()).toBe(false);
  // The file exists now: re-planned (Replace); the panel's settings are untouched.
  await vi.waitFor(() => expect(h.exp.plan.mock.calls.length).toBe(plans + 1));
  expect(exportStore.get().form).toEqual(form);
  expect(h.exp.setSettings).not.toHaveBeenCalled();
  exportStore.dismissAgentRun();
  expect(exportStore.get().agentRun).toBeNull();
});

test('FR-EXP-34 Start reads busy while an agent export runs', async () => {
  h.emit('export:progress', { export_id: 'agent1', phase: 'encode', fraction: 0.1 });
  const s = startState({
    hasProject: true,
    noImage: false,
    readOnly: null,
    original: { kind: 'ready' },
    plan: plan(),
    format: 'png',
    running: false,
    blocked: false,
    agentBusy: exportStore.agentBusy(),
  });
  expect(s).toEqual({ enabled: false, label: 'Busy', reason: AGENT_BUSY });
  await exportStore.start();
  expect(h.exp.start).not.toHaveBeenCalled();
});

test('FR-EXP-34 an agent export’s error or cancel shows on the line', () => {
  h.emit('export:failed', { export_id: 'agent1', code: 'locked', detail: null });
  expect(exportStore.get().agentRun?.outcome).toMatchObject({ kind: 'failed', code: 'locked' });
  h.emit('export:canceled', { export_id: 'agent2' });
  expect(exportStore.get().agentRun).toMatchObject({
    exportId: 'agent2',
    outcome: { kind: 'canceled' },
  });
});

test('FR-EXP-34 the panel’s own export (before its id is known) is never an agent’s', async () => {
  let answer!: (v: { export_id: string }) => void;
  h.exp.start.mockReturnValue(new Promise((r) => (answer = r)));
  await vi.waitFor(() => expect(exportStore.get().plan).not.toBeNull());
  const starting = exportStore.start();
  h.emit('export:progress', { export_id: 'mine', phase: 'compose', fraction: 0.2 });
  answer({ export_id: 'mine' });
  await starting;
  h.emit('export:done', done('mine'));
  expect(exportStore.get().agentRun).toBeNull();
  expect(exportStore.get().done?.export_id).toBe('mine');
});

test('FR-EXP-34 a menu export’s early events (before its id is known) are never an agent’s', () => {
  exportStore.menuStarting(true);
  h.emit('export:progress', { export_id: 'menu1', phase: 'compose', fraction: 0.2 });
  exportStore.menuStarting(false);
  exportStore.ignore('menu1');
  h.emit('export:done', done('menu1'));
  expect(exportStore.get().agentRun).toBeNull();
});

test('FR-EXP-34 with no project open nothing shows', async () => {
  await exportStore.bind(null);
  h.emit('export:progress', { export_id: 'agent1', phase: 'compose', fraction: 0.2 });
  expect(exportStore.get().agentRun).toBeNull();
});
