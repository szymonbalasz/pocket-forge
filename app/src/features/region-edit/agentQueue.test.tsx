// The Agent job dialog and its queue (FR-RGN-48/49, FR-GEN-39, FR-MCP-41).
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { Dialog } from 'radix-ui';
import { afterEach, beforeEach, expect, test } from 'vitest';

import type { AgentConfirmRequest } from '../../api';
import { installFakeTauri, type FakeTauri } from '../../api/mocks/tauri';
import { AgentConfirm } from './AgentConfirm';
import { agentConfirm } from './agentQueue';
import { rgn } from './store';
import { polyfillRadix } from './testUtils';

type Rec = Record<string, unknown>;
let fake: FakeTauri;
let spend: { spend: number; cap: number | null; threshold: number | null };

function request(id: string, patch: Partial<AgentConfirmRequest> = {}): AgentConfirmRequest {
  return {
    request_id: id,
    kind: 'rgn',
    expires_at: new Date(Date.now() + 120_000).toISOString(),
    timeout_ms: 120_000,
    estimate: {
      estimate_id: `est-${id}`,
      cost: { amount: 8, unit: 'CU' },
      candidate_count: 2,
      spend: 0,
      cap: 100,
      threshold: 5,
      needs: ['threshold'],
      over_cap: false,
      references: 3,
      reference_notices: [],
    },
    output: null,
    sketch: false,
    ...patch,
  };
}

beforeEach(() => {
  polyfillRadix();
  rgn.detach();
  agentConfirm.reset();
  fake = installFakeTauri();
  spend = { spend: 0, cap: 100, threshold: 5 };
  const h = (window as unknown as { __pfMockHandlers: Record<string, (i: Rec) => unknown> })
    .__pfMockHandlers;
  h.rgn_confirm_answer = () => ({});
  h.rgn_spend_get = () => spend;
  h.rgn_spend_set = (i) => {
    spend = { ...spend, ...(i as typeof spend) };
    return spend;
  };
});
afterEach(async () => {
  cleanup();
  agentConfirm.reset();
  rgn.detach();
  // The listeners unlisten asynchronously, through the fake.
  await new Promise((r) => setTimeout(r, 0));
  fake.uninstall();
});

async function mount() {
  render(<AgentConfirm />);
  // The listeners are registered asynchronously.
  await waitFor(() => expect(fake.callsOf('plugin:event|listen').length).toBeGreaterThanOrEqual(2));
}

const dialog = () => screen.queryByTestId('rgn-confirm');

test('FR-RGN-48 the agent job dialog: titled, marked, Cancel focused, the request’s reference count', async () => {
  await mount();
  expect(dialog()).toBeNull();
  act(() => fake.emit('rgn:confirm-requested', request('r1')));
  const dlg = await screen.findByTestId('rgn-confirm');
  expect(within(dlg).getByText('Agent job')).toBeTruthy();
  expect(within(dlg).getByTestId('rgn-confirm-agent').textContent).toBe('Requested by an agent');
  expect(document.activeElement).toBe(within(dlg).getByTestId('rgn-confirm-cancel'));
  expect(dlg.textContent).toContain('3 references');
});

test('FR-RGN-48 walk-mcp L4 the core’s needs decide the second confirmation, not the window’s stale threshold', async () => {
  // The window's copy says threshold 20 (above the cost of 8); the core assessed threshold 5.
  spend = { spend: 0, cap: 100, threshold: 20 };
  await rgn.reloadSpend();
  await mount();
  act(() => fake.emit('rgn:confirm-requested', request('r1')));
  const dlg = await screen.findByTestId('rgn-confirm');
  expect(dlg.getAttribute('data-over-threshold')).toBe('true');
  expect(within(dlg).getByTestId('rgn-confirm-warning').textContent).toContain('threshold of');
  expect(dlg.textContent).not.toContain('20');
  const ok = within(dlg).getByTestId('rgn-confirm-ok') as HTMLButtonElement;
  expect(ok.disabled).toBe(true);
  fireEvent.click(within(dlg).getByTestId('rgn-confirm-second'));
  expect(ok.disabled).toBe(false);
  fireEvent.click(ok);
  await waitFor(() =>
    expect(fake.callsOf('rgn_confirm_answer')).toEqual([{ request_id: 'r1', outcome: 'approved' }]),
  );
});

test('FR-RGN-48 Enter never approves; Escape declines', async () => {
  await mount();
  // Within the threshold: an owner's dialog would confirm on Enter.
  act(() =>
    fake.emit(
      'rgn:confirm-requested',
      request('r1', {
        estimate: { ...request('r1').estimate, cost: { amount: 1, unit: 'CU' }, needs: [] },
      }),
    ),
  );
  const dlg = await screen.findByTestId('rgn-confirm');
  fireEvent.keyDown(within(dlg).getByTestId('rgn-confirm-ok'), { key: 'Enter' });
  fireEvent.submit(dlg.querySelector('form')!);
  expect(fake.callsOf('rgn_confirm_answer')).toHaveLength(0);
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
  await waitFor(() =>
    expect(fake.callsOf('rgn_confirm_answer')).toEqual([{ request_id: 'r1', outcome: 'declined' }]),
  );
  await waitFor(() => expect(dialog()).toBeNull());
});

test('FR-RGN-48 approve answers approved after the second confirmation', async () => {
  await mount();
  act(() => fake.emit('rgn:confirm-requested', request('r1')));
  const dlg = await screen.findByTestId('rgn-confirm');
  fireEvent.click(within(dlg).getByTestId('rgn-confirm-ok'));
  expect(fake.callsOf('rgn_confirm_answer')).toHaveLength(0);
  fireEvent.click(within(dlg).getByTestId('rgn-confirm-second'));
  fireEvent.click(within(dlg).getByTestId('rgn-confirm-ok'));
  await waitFor(() =>
    expect(fake.callsOf('rgn_confirm_answer')).toEqual([{ request_id: 'r1', outcome: 'approved' }]),
  );
  await waitFor(() => expect(dialog()).toBeNull());
  expect(fake.callsOf('rgn_spend_set')).toHaveLength(0);
});

test('FR-MCP-41 a set-cap approval writes the spend limits before it answers', async () => {
  spend = { spend: 0, cap: null, threshold: null };
  await mount();
  const est = {
    ...request('r1').estimate,
    cap: null,
    threshold: null,
    needs: ['set_cap' as const],
  };
  act(() => fake.emit('rgn:confirm-requested', request('r1', { estimate: est })));
  const dlg = await screen.findByTestId('rgn-confirm');
  expect(document.activeElement).toBe(within(dlg).getByTestId('rgn-confirm-cancel'));
  fireEvent.change(within(dlg).getByTestId('rgn-confirm-cap'), { target: { value: '50' } });
  fireEvent.change(within(dlg).getByTestId('rgn-confirm-threshold'), { target: { value: '10' } });
  fireEvent.click(within(dlg).getByTestId('rgn-confirm-ok'));
  await waitFor(() => expect(fake.callsOf('rgn_confirm_answer')).toHaveLength(1));
  const order = fake.calls
    .map((c) => c.cmd)
    .filter((c) => c === 'rgn_spend_set' || c === 'rgn_confirm_answer');
  expect(order).toEqual(['rgn_spend_set', 'rgn_confirm_answer']);
  expect(fake.callsOf('rgn_spend_set')[0]).toEqual({ cap: 50, threshold: 10 });
});

test('FR-RGN-49 FR-GEN-39 one dialog at a time: requests queue in order; a closed one leaves the queue; the New image line', async () => {
  await mount();
  act(() => {
    fake.emit('rgn:confirm-requested', request('r1'));
    fake.emit(
      'rgn:confirm-requested',
      request('r2', { kind: 'gen', output: { w: 1520, h: 2032 } as never, sketch: true }),
    );
    fake.emit('rgn:confirm-requested', request('r3'));
  });
  await screen.findByTestId('rgn-confirm');
  expect(screen.getAllByTestId('rgn-confirm')).toHaveLength(1);
  expect(agentConfirm.get().queue.map((r) => r.request_id)).toEqual(['r1', 'r2', 'r3']);

  // r3 times out in the core while it waits: it leaves the queue unseen.
  act(() => fake.emit('rgn:confirm-closed', { request_id: 'r3', outcome: 'timeout' }));
  expect(agentConfirm.get().queue.map((r) => r.request_id)).toEqual(['r1', 'r2']);

  fireEvent.click(screen.getByTestId('rgn-confirm-cancel'));
  await waitFor(() => expect(agentConfirm.get().queue.map((r) => r.request_id)).toEqual(['r2']));
  // FR-GEN-39: the next one is a New image job, with its size and sketch lines.
  await waitFor(() => expect(screen.getByTestId('rgn-confirm-agent-summary')).toBeTruthy());
  const dlg = screen.getByTestId('rgn-confirm');
  expect(screen.getByTestId('rgn-confirm-agent-summary').textContent).toBe(
    'New image · 1520 × 2032',
  );
  expect(dlg.textContent).toContain('with a sketch and 3 references');

  // The shown one times out: its dialog closes.
  act(() => fake.emit('rgn:confirm-closed', { request_id: 'r2', outcome: 'timeout' }));
  await waitFor(() => expect(dialog()).toBeNull());
});

test('FR-RGN-49 the agent dialog waits while another dialog is open', async () => {
  function Other({ open }: { open: boolean }) {
    return (
      <Dialog.Root open={open}>
        <Dialog.Portal>
          <Dialog.Content data-testid="other-dialog" aria-describedby={undefined}>
            <Dialog.Title>Other</Dialog.Title>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    );
  }
  const { rerender } = render(
    <>
      <Other open />
      <AgentConfirm />
    </>,
  );
  await waitFor(() => expect(fake.callsOf('plugin:event|listen').length).toBeGreaterThanOrEqual(2));
  act(() => fake.emit('rgn:confirm-requested', request('r1')));
  expect(agentConfirm.get().queue).toHaveLength(1);
  expect(dialog()).toBeNull();
  rerender(
    <>
      <Other open={false} />
      <AgentConfirm />
    </>,
  );
  await screen.findByTestId('rgn-confirm');
});

test('FR-RGN-48 an answer to a request that closed meanwhile drops it quietly', async () => {
  (
    window as unknown as { __pfMockHandlers: Record<string, () => unknown> }
  ).__pfMockHandlers.rgn_confirm_answer = () =>
    Promise.reject({
      code: 'unknown_id',
      message: 'that confirm request is closed',
      field: 'request_id',
    });
  await mount();
  act(() => fake.emit('rgn:confirm-requested', request('r1')));
  const dlg = await screen.findByTestId('rgn-confirm');
  fireEvent.click(within(dlg).getByTestId('rgn-confirm-cancel'));
  await waitFor(() => expect(dialog()).toBeNull());
  expect(agentConfirm.get()).toMatchObject({ queue: [], error: null, busy: false });
});
