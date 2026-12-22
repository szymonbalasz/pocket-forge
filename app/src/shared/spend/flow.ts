// The spend flow of a generate tab, once for Region edit (RGN) and New image (GEN): when an
// estimate is asked and which answer counts (FR-RGN-12, FR-GEN-20), and confirm → submit with the
// limits and the one re-estimate (FR-RGN-13–16, FR-GEN-21/22). The state stays in the feature's
// store; the flow reads and patches it through the host. What differs between the two tabs (what
// a draft holds, what changes its cost, what a new job updates) is the host's.
import { withinConfirmed, type ConfirmPlan } from './confirm';
import type { UiError } from './errors';
import { EstimateDebouncer } from './estimate';
import type { Latest } from './latest';
import type { SpendEstimate, SpendLimits, SpendNeed } from './types';

export type EstimateStatus = 'idle' | 'waiting' | 'loading' | 'ready' | 'error';

export interface EstimateState<E extends SpendEstimate = SpendEstimate> {
  status: EstimateStatus;
  result: E | null;
  error: UiError | null;
  /** The cost signature it is for. */
  signature: string | null;
}

export const NO_ESTIMATE: EstimateState<never> = {
  status: 'idle',
  result: null,
  error: null,
  signature: null,
};

/** The part of a store's state the flow owns. */
export interface SpendState {
  estimate: EstimateState;
  spend: SpendLimits | null;
  confirmOpen: boolean;
  confirmError: UiError | null;
  submitting: boolean;
  submitError: UiError | null;
}

type EstimateOf<S extends SpendState> = NonNullable<S['estimate']['result']>;

/** What a store gives the flow. `D` is its job draft. */
export interface SpendHost<S extends SpendState, D> {
  get(): S;
  set(patch: Partial<S>): void;
  latest: Latest;
  uiError(e: unknown): UiError;
  /** The inputs that change the cost, as one string; null while no estimate is possible. */
  signature(): string | null;
  /** What estimate and submit send; null while it is incomplete. */
  draft(): D | null;
  estimate(draft: D): Promise<EstimateOf<S>>;
  /** Any failed estimate or submit, as thrown: a moved project folder is noted here (§11). */
  noteFailure(e: unknown): void;
  /** `reference_unavailable`: a file to send is gone; the tab shows which (FR-REF-21). */
  referenceUnavailable(): void;
  getSpend(): Promise<SpendLimits>;
  setSpend(limits: { cap: number; threshold: number }): Promise<SpendLimits>;
  /** The draft as it is sent, once the limits are stored (RGN: the live mask, R7). */
  beforeSubmit?(draft: D): Promise<D>;
  submit(input: {
    draft: D;
    estimate_id: string;
    confirmations: SpendNeed[];
  }): Promise<{ job_id: string }>;
  /** What else changes, in the same step, as the dialog closes on a new job. `shown` is the
   *  estimate that was confirmed. */
  submitted(jobId: string, shown: EstimateOf<S>): Partial<S>;
  /** Then: what the tab reads again. */
  afterSubmit(): Promise<unknown>;
  /** The submit failed and the dialog closed: the jobs are read again. */
  submitFailed(): void;
}

export interface SpendFlow {
  /** Call after every change: a new cost signature estimates 500 ms later. */
  schedule(): void;
  /** Forgets the signature, so the next `schedule` estimates whatever it is. */
  resetEstimate(): void;
  /** FR-RGN-12, FR-GEN-20: a failed estimate (rate limit, 5xx, io…) is asked again for the same
   *  inputs; without this the error stays until a cost-affecting input changes. */
  retryEstimate(): void;
  loadSpend(): Promise<void>;
  /** Opens the confirm, with the limits read again, unless `blocker` says why not. */
  openConfirm(blocker: string | null): Promise<void>;
  closeConfirm(): void;
  /** The dialog's OK: stores the spend settings if asked, then submits. */
  confirm(plan: ConfirmPlan): Promise<void>;
}

export function createSpendFlow<S extends SpendState, D>(host: SpendHost<S, D>): SpendFlow {
  const { latest } = host;
  // `Partial<S>` can't be checked against a literal while S is open; the fields are SpendState's.
  const set = (patch: Partial<SpendState>) => host.set(patch as Partial<S>);
  const debouncer = new EstimateDebouncer((sig) => void runEstimate(sig));

  function schedule(): void {
    const sig = host.signature();
    if (sig === debouncer.signature && sig !== null) return;
    debouncer.update(sig);
    const s = host.get();
    set({
      estimate: sig === null ? NO_ESTIMATE : { ...NO_ESTIMATE, status: 'waiting', signature: sig },
      // The confirm showed the estimate that is gone now (offline, a reference changed…): it
      // closes rather than coming back by itself with another cost (FR-RGN-14, FR-GEN-21).
      ...(s.confirmOpen && !s.submitting ? { confirmOpen: false, confirmError: null } : {}),
    });
  }

  async function runEstimate(sig: string): Promise<void> {
    const draft = host.draft();
    if (!draft) return;
    const t = latest.next('estimate');
    set({ estimate: { ...NO_ESTIMATE, status: 'loading', signature: sig } });
    try {
      const result = await host.estimate(draft);
      if (!latest.isCurrent('estimate', t) || debouncer.signature !== sig) return;
      set({
        estimate: { status: 'ready', result, error: null, signature: sig },
        spend: { spend: result.spend, cap: result.cap, threshold: result.threshold },
      });
    } catch (e) {
      // Late, as an answer is: the inputs changed, or no estimate is possible any more.
      if (!latest.isCurrent('estimate', t) || debouncer.signature !== sig) return;
      host.noteFailure(e);
      const error = host.uiError(e);
      set({ estimate: { status: 'error', result: null, error, signature: sig } });
      if (error.code === 'reference_unavailable') host.referenceUnavailable();
    }
  }

  async function loadSpend(): Promise<void> {
    try {
      set({ spend: await host.getSpend() });
    } catch {
      // The confirm asks again (FR-RGN-16).
    }
  }

  async function openConfirm(blocker: string | null): Promise<void> {
    if (blocker) return;
    await loadSpend();
    if (!host.get().estimate.result) return; // it went away meanwhile
    set({ confirmOpen: true, confirmError: null, submitError: null });
  }

  /** Submits under the confirmed plan. BL-36: the estimate may have expired while the dialog was
   *  open. Then it is asked again, once, and submitted only while it stays within what was
   *  confirmed (FR-RGN-13). Null = the confirm shows again with the new estimate. */
  async function submitConfirmed(
    draft: D,
    estimateId: string,
    plan: ConfirmPlan,
  ): Promise<string | null> {
    const submit = async (id: string) =>
      (await host.submit({ draft, estimate_id: id, confirmations: plan.confirmations })).job_id;
    try {
      return await submit(estimateId);
    } catch (e) {
      if (host.uiError(e).code !== 'estimate_stale') throw e;
    }
    const fresh = await host.estimate(draft);
    set({
      estimate: { status: 'ready', result: fresh, error: null, signature: debouncer.signature },
      spend: { spend: fresh.spend, cap: fresh.cap, threshold: fresh.threshold },
    });
    if (withinConfirmed(fresh, plan)) return submit(fresh.estimate_id);
    set({
      submitting: false,
      confirmError: {
        code: 'estimate_changed',
        message: 'The estimate changed while this dialog was open. Check it and confirm again.',
      },
    });
    return null;
  }

  async function confirm(plan: ConfirmPlan): Promise<void> {
    const s = host.get();
    if (s.submitting || !s.confirmOpen) return; // a second OK: one confirm is one job
    const draft = host.draft();
    const shown = s.estimate.result as EstimateOf<S> | null;
    if (!draft || !shown || !plan.canConfirm) return;
    set({ submitting: true, confirmError: null });
    try {
      if (plan.saveSpend) set({ spend: await host.setSpend(plan.saveSpend) });
      const sent = host.beforeSubmit ? await host.beforeSubmit(draft) : draft;
      const jobId = await submitConfirmed(sent, shown.estimate_id, plan);
      if (jobId === null) return;
      host.set({ ...host.submitted(jobId, shown), submitting: false, confirmOpen: false });
      await host.afterSubmit();
    } catch (e) {
      const err = host.uiError(e);
      if (err.code === 'over_spend_cap' || err.code === 'confirmation_missing') {
        await loadSpend();
        // Shown in the dialog, unless its estimate went away while the submit ran.
        const open = host.get().estimate.result !== null;
        set({
          submitting: false,
          confirmOpen: open,
          ...(open ? { confirmError: err } : { submitError: err }),
        });
        return;
      }
      set({ submitting: false, confirmOpen: false, submitError: err });
      host.noteFailure(e);
      // Stale a second time: no further retry; the user submits again (FR-RGN-13).
      if (err.code === 'estimate_stale') debouncer.force();
      if (err.code === 'reference_unavailable') host.referenceUnavailable();
      host.submitFailed();
    }
  }

  return {
    schedule,
    resetEstimate: () => debouncer.reset(),
    retryEstimate() {
      if (host.get().estimate.status !== 'error') return;
      debouncer.reset();
      schedule();
    },
    loadSpend,
    openConfirm,
    closeConfirm: () => set({ confirmOpen: false, confirmError: null }),
    confirm,
  };
}
