// MCP slice 5 (window follows), region-edit side: the `agent` badge and the agent's request,
// read-only (FR-RGN-52, FR-RGN-53, FR-MCP-29), a foreign head never re-applying the draft
// (FR-PRJ-60, FR-MCP-20), the agent pick's Undo notice (FR-GEN-38, FR-MCP-27) and the taskbar
// flash of the Agent job dialog (FR-RGN-48).
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { Tooltip } from 'radix-ui';

import type { AgentRequest, RgnIteration } from '../../api';
import type { FakeTauri } from '../../api/mocks/tauri';
import { projectStore } from '../../store/project';
import { editorFeature } from '../editor';
import { agentConfirm } from './agentQueue';
import { GeneratePanel } from './GeneratePanel';
import { IterationTracker } from './IterationTracker';
import { rgn } from './store';
import { mockControls, mockCore, polyfillRadix } from './testUtils';

// FR-MCP-26: every entry put on the window's undo stack, counted.
const undo = vi.hoisted(() => ({ pushes: 0 }));
vi.mock('../editor', async (importOriginal) => {
  const real = await importOriginal<typeof import('../editor')>();
  return {
    ...real,
    pushUndo: (e: Parameters<typeof real.pushUndo>[0]) => {
      undo.pushes++;
      real.pushUndo(e);
    },
  };
});

type Rec = Record<string, unknown>;
const Picker = editorFeature.slots.bottom!;
const REGION = { x: 400, y: 400, w: 512, h: 512 };
const REQUEST: AgentRequest = {
  final_prompt: 'A flooded crypt, as the agent sent it',
  model_id: 'fake-all-types',
  controls: { num_samples: 2, guidance: 7.5 },
};

let fake: FakeTauri;
const handlers = () =>
  (window as unknown as { __pfMockHandlers: Record<string, (i: Rec) => unknown> }).__pfMockHandlers;
const mockState = () =>
  (
    window as unknown as {
      __pfRgnMock: {
        state: () => { layers: Rec[]; revs: Rec[] };
        commit: () => void;
      };
    }
  ).__pfRgnMock;
const prompt = () => (screen.getByTestId('prm-block-prompt') as HTMLTextAreaElement).value;

/** Every row an agent's (`origin`, `request`), as pf-core's rows for agent jobs. */
function agentRows(): void {
  const h = handlers();
  const list = h.rgn_iterations_list!;
  h.rgn_iterations_list = (i) =>
    (list(i) as RgnIteration[]).map((r) => ({ ...r, origin: 'agent', request: REQUEST }));
}

async function setup(): Promise<void> {
  polyfillRadix();
  fake = mockCore({ spend: { cap: 100, threshold: 1000 } });
  projectStore.reset();
  await act(() => projectStore.open('C:/pf-test/library/Maps/map'));
  render(
    <Tooltip.Provider>
      <GeneratePanel />
      <div className="pf-bottom">
        <IterationTracker />
        <Picker />
      </div>
    </Tooltip.Provider>,
  );
  await waitFor(() => expect(rgn.get().evaluation).not.toBeNull());
  act(() => rgn.setRegion(REGION));
  await waitFor(() => expect(rgn.get().fit).not.toBeNull());
}

/** One job with two candidates, as an agent's job would land in the tracker. */
async function oneJob(text = 'first prompt'): Promise<void> {
  fireEvent.change(screen.getByTestId('prm-block-prompt'), { target: { value: text } });
  await waitFor(() => expect(rgn.get().estimate.status).toBe('ready'), { timeout: 4000 });
  fireEvent.click(screen.getByTestId('rgn-panel-submit'));
  fireEvent.click(await screen.findByTestId('rgn-confirm-ok'));
  await waitFor(() => expect(fake.callsOf('rgn_job_submit')).toHaveLength(1));
  act(() => mockControls().finish(2));
  await waitFor(() => expect(screen.getAllByTestId('rgn-tracker-item')).toHaveLength(1));
}

beforeEach(() => {
  rgn.detach();
});
afterEach(async () => {
  cleanup();
  rgn.detach();
  agentConfirm.reset();
  // The listeners unlisten asynchronously, through the fake.
  await new Promise((r) => setTimeout(r, 0));
  fake.uninstall();
});

describe('window follows (MCP slice 5)', { timeout: 20_000 }, () => {
  test('FR-MCP-23 FR-RGN-52 FR-RGN-53 FR-MCP-29 an agent chip shows the badge; its tooltip the request read-only; the draft is untouched; Retry fills the panel', async () => {
    await setup();
    agentRows();
    await oneJob();
    act(() => rgn.setPrompt('the owner is typing'));
    await waitFor(() => expect(screen.getByTestId('rgn-tracker-agent-badge')).toBeTruthy());
    const puts = fake.callsOf('project_put_draft').length;

    fireEvent.focus(screen.getByTestId('rgn-tracker-agent-badge'));
    const block = (await screen.findAllByTestId('rgn-tracker-agent-prompt'))[0]!;
    expect(block.textContent).toContain('Final prompt (as sent)');
    expect(block.textContent).toContain(REQUEST.final_prompt);
    expect(block.textContent).toContain('fake-all-types');
    expect(block.textContent).toContain('guidance');
    expect(block.textContent).toContain('7.5');
    // Read-only: no field in it, and nothing reaches the panel or the draft.
    expect(block.querySelector('input, textarea, button')).toBeNull();
    expect(prompt()).toBe('the owner is typing');
    expect(fake.callsOf('project_put_draft').length).toBe(puts);

    // FR-MCP-24 / FR-RGN-21: Retry takes the job over (here, the job the mock recorded).
    act(() => mockControls().fail());
    fireEvent.click(await screen.findByTestId('rgn-job-retry'));
    fireEvent.click(screen.getByTestId('rgn-job-retry-ask-confirm'));
    await waitFor(() => expect(prompt()).toBe('first prompt'));
  });

  test('FR-MCP-29 walk-mcp L8 hovering the agent chip’s body (not only its badge) shows the request', async () => {
    await setup();
    agentRows();
    await oneJob();
    const chip = (await screen.findAllByTestId('rgn-tracker-item'))[0]!;
    expect(screen.queryByTestId('rgn-tracker-agent-prompt')).toBeNull();
    // The chip keeps its job state (the tooltip trigger doesn't take data-state over).
    const state = chip.getAttribute('data-state');
    fireEvent.pointerMove(chip.querySelector('.rgn-tracker-n')!, { pointerType: 'mouse' });
    const block = (
      await screen.findAllByTestId('rgn-tracker-agent-prompt', {}, { timeout: 3000 })
    )[0]!;
    expect(block.textContent).toContain(REQUEST.final_prompt);
    expect(chip.getAttribute('data-state')).toBe(state);
    expect(['closed', 'delayed-open', 'instant-open']).not.toContain(state);
  });

  test('FR-RGN-53 FR-MCP-29 an owner chip shows no badge and no request block', async () => {
    await setup();
    await oneJob();
    expect(screen.queryByTestId('rgn-tracker-agent-badge')).toBeNull();
    expect(screen.queryByTestId('rgn-tracker-agent-prompt')).toBeNull();
  });

  test('FR-PRJ-60 FR-MCP-20 a foreign head with reason restore never re-applies the draft', async () => {
    await setup();
    fireEvent.change(screen.getByTestId('prm-block-prompt'), {
      target: { value: 'flooded crypt' },
    });
    // Another caller's restore (r0's draft is empty): the panel keeps what the owner typed.
    await act(async () => {
      await handlers().project_restore_revision!({ rev_id: 'r0' });
    });
    await waitFor(() => expect(rgn.get().headRevision).not.toBe('r0'));
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(prompt()).toBe('flooded crypt');
    // The window's own restore still does (FR-PRJ-23).
    await act(() => projectStore.restore('r0'));
    await waitFor(() => expect(prompt()).toBe(''));
  });

  test('FR-GEN-38 FR-MCP-27 FR-MCP-26 an agent pick over patch layers shows the notice with Undo, which restores the held revision', async () => {
    await setup();
    await oneJob();
    // The owner accepts candidate 1: a patch layer in the stack.
    await waitFor(() => expect(rgn.get().candidates.length).toBeGreaterThan(0));
    await act(() => rgn.accept(rgn.get().candidates[0]!.id));
    await waitFor(() => expect(rgn.get().layers.some((l) => l.kind === 'patch')).toBe(true));
    const held = rgn.get().headRevision;
    const depth = undo.pushes;

    // The agent picks a new image (drop_patches: true): a new base, no patch layers.
    act(() => {
      const s = mockState().state();
      const base = { ...s.layers[0], id: 'base-agent', kind: 'base' };
      s.layers = [base];
      s.revs.push({
        id: 'rev-agent-pick',
        seq: s.revs.length + 1,
        layers: [base],
        reason: 'accept',
      });
      mockState().commit();
    });
    // (PRJ's snapshot reload on this head is covered in store/projectFollow.test.ts.)
    const undoButton = await screen.findByTestId('gen-pick-undo');
    expect(screen.getByTestId('rgn-tracker-notice').textContent).toMatch(
      /An agent picked a new image\. 1 patch layer kept in history\./,
    );

    // FR-MCP-26: agent actions don't go on the window's undo stack.
    expect(undo.pushes).toBe(depth);
    fireEvent.click(undoButton);
    await waitFor(() =>
      expect(fake.callsOf('project_restore_revision')).toEqual([{ rev_id: held }]),
    );
    await waitFor(() => expect(rgn.get().layers.some((l) => l.kind === 'patch')).toBe(true));
    expect(screen.queryByTestId('gen-pick-undo')).toBeNull();
    // Its Undo isn't on the stack either.
    expect(undo.pushes).toBe(depth);
  });

  test('FR-GEN-38 the owner’s own pick and a pick over no patch layers show no agent notice', async () => {
    await setup();
    await oneJob();
    act(() => {
      const s = mockState().state();
      const base = { ...s.layers[0], id: 'base-agent', kind: 'base' };
      s.layers = [base];
      s.revs.push({ id: 'rev-agent-pick', seq: 1, layers: [base], reason: 'accept' });
      mockState().commit();
    });
    await waitFor(() => expect(rgn.get().headRevision).toBe('rev-agent-pick'));
    expect(screen.queryByTestId('gen-pick-undo')).toBeNull();
  });

  test('FR-RGN-48 an Agent job request flashes the taskbar button', async () => {
    fake = mockCore();
    agentConfirm.start();
    await act(() => new Promise((r) => setTimeout(r, 0)));
    fake.emit('rgn:confirm-requested', {
      request_id: 'a1',
      kind: 'rgn',
      expires_at: new Date(Date.now() + 120_000).toISOString(),
      timeout_ms: 120_000,
      estimate: {
        estimate_id: 'e1',
        cost: { amount: 8, unit: 'CU' },
        candidate_count: 2,
        spend: 0,
        cap: 100,
        threshold: 5,
        needs: ['threshold'],
        over_cap: false,
        references: 0,
        reference_notices: [],
      },
      output: null,
      sketch: false,
    });
    await waitFor(() =>
      expect(fake.calls.map((c) => c.cmd)).toContain('plugin:window|request_user_attention'),
    );
    expect(agentConfirm.get().queue).toHaveLength(1);
  });
});
