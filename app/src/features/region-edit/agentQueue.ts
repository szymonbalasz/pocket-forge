// The agent confirm queue (FR-RGN-48/49, FR-MCP-25/41): an agent's job that needs the owner's
// confirmation arrives as `rgn:confirm-requested`; the window shows RGN's confirm dialog titled
// "Agent job" and answers with `rgn_confirm_answer`. One window dialog at a time: requests queue
// behind each other and behind any open dialog, each inside its own timeout, which counts from
// the request. `rgn:confirm-closed` (answered or timed out) drops a request. No domain logic:
// the core decides what was approved.
import { useSyncExternalStore } from 'react';

import { api, ApiError, onEvent, requestAttention, type AgentConfirmRequest } from '../../api';
import {
  dialogOpen,
  holdWindow,
  subscribeDialogs as watchDialogs,
  windowHeld,
} from '../../shared/dialogs';
import type { ConfirmPlan } from '../../shared/spend/confirm';
import type { UiError } from '../../shared/spend/errors';
import { rgn } from './store';

export interface AgentConfirmState {
  /** Waiting requests, oldest first; the first one is shown when no other dialog is open. */
  queue: AgentConfirmRequest[];
  /** An answer (and a set-cap write) is in flight. */
  busy: boolean;
  error: UiError | null;
}

let state: AgentConfirmState = { queue: [], busy: false, error: null };
const listeners = new Set<() => void>();
const timers = new Map<string, ReturnType<typeof setTimeout>>();
let unsubscribe: (() => void) | null = null;

/** The name this queue holds the window under (FR-MCP-25: a show request waits for it). */
export const AGENT_CONFIRM_HOLD = 'agent-confirm';

function set(patch: Partial<AgentConfirmState>): void {
  state = { ...state, ...patch };
  holdWindow(AGENT_CONFIRM_HOLD, state.queue.length > 0);
  for (const l of listeners) l();
}

function drop(requestId: string): void {
  const t = timers.get(requestId);
  if (t !== undefined) clearTimeout(t);
  timers.delete(requestId);
  if (!state.queue.some((r) => r.request_id === requestId)) return;
  const head = state.queue[0]?.request_id === requestId;
  set({
    queue: state.queue.filter((r) => r.request_id !== requestId),
    ...(head ? { error: null, busy: false } : {}),
  });
}

function push(req: AgentConfirmRequest): void {
  if (state.queue.some((r) => r.request_id === req.request_id)) return;
  // The core closes it at its timeout; this only covers a lost `rgn:confirm-closed`. The event
  // arrives at request time, so `timeout_ms` alone (never `expires_at`, which is on the core's
  // clock seam, e.g. `PF_FAKE_NOW` in walks).
  timers.set(
    req.request_id,
    setTimeout(() => drop(req.request_id), req.timeout_ms + 1000),
  );
  set({ queue: [...state.queue, req] });
  // FR-RGN-48: the taskbar button flashes.
  void requestAttention();
}

async function answer(outcome: 'approved' | 'declined', plan?: ConfirmPlan): Promise<void> {
  const req = state.queue[0];
  if (!req || state.busy) return;
  set({ busy: true, error: null });
  try {
    // FR-RGN-16 / FR-MCP-41: the set-cap dialog writes the limits first; the core records the
    // approval after that write, so the write doesn't void it.
    if (outcome === 'approved' && plan?.saveSpend) {
      await api.region.setSpend(plan.saveSpend);
      void rgn.reloadSpend();
    }
    await api.region.confirmAnswer(req.request_id, outcome);
    drop(req.request_id);
  } catch (e) {
    const err = e instanceof ApiError ? e : new ApiError({ code: 'ipc', message: String(e) });
    if (err.code === 'unknown_id') {
      // Timed out (or answered) meanwhile: nothing to approve any more.
      drop(req.request_id);
      return;
    }
    if (state.queue[0]?.request_id === req.request_id)
      set({ busy: false, error: { code: err.code, message: err.message } });
  }
}

export const agentConfirm = {
  get: (): AgentConfirmState => state,
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => listeners.delete(l);
  },
  /** Starts listening for agent requests (idempotent; the window keeps it for its lifetime). */
  start(): void {
    if (unsubscribe) return;
    const subs = [
      onEvent('rgn:confirm-requested', push),
      onEvent('rgn:confirm-closed', (p) => drop(p.request_id)),
    ].map((p) => p.catch(() => () => undefined));
    unsubscribe = () => {
      for (const s of subs) void s.then((u) => u());
    };
  },
  /** Approve the shown request (`plan` from the dialog: a set-cap write first). */
  approve: (plan: ConfirmPlan) => answer('approved', plan),
  /** Decline the shown request (Decline, Escape, Enter on the focused Decline). */
  decline: () => answer('declined'),
  /** Tests: stop listening and forget every request. */
  reset(): void {
    unsubscribe?.();
    unsubscribe = null;
    for (const t of timers.values()) clearTimeout(t);
    timers.clear();
    state = { queue: [], busy: false, error: null };
    holdWindow(AGENT_CONFIRM_HOLD, false);
    for (const l of listeners) l();
  },
};

export function useAgentConfirm<T>(select: (s: AgentConfirmState) => T): T {
  return useSyncExternalStore(
    agentConfirm.subscribe,
    () => select(state),
    () => select(state),
  );
}

/** Any window dialog other than the agent confirm is open, or another agent request (a show
 *  request asking its guard questions, FR-PRJ-62) holds the window. */
export function otherDialogOpen(doc: Document = document): boolean {
  return dialogOpen(doc, true) || windowHeld(AGENT_CONFIRM_HOLD);
}

/** FR-RGN-49: the "Requested by an agent" dialog waits while another dialog is open. Watches the
 *  document and the holds, so it follows any dialog, whoever opened it. */
export const subscribeDialogs = watchDialogs;

/** "New image · W × H" (or the ratio) for a New image job (FR-GEN-21, FR-GEN-39). */
export function newImageLine(output: {
  w?: number | null;
  h?: number | null;
  aspect?: string | null;
}) {
  if (output.w && output.h) return `${output.w} × ${output.h}`;
  return output.aspect ?? '';
}
