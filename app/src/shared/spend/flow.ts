// The spend flow of a generate tab, once for Region edit (RGN) and New image (GEN): when an
// estimate is asked and which answer counts (FR-RGN-12, FR-GEN-20). The state stays in the
// feature's store; the flow reads and patches it through the host. What differs between the two
// tabs (what a draft holds, what changes its cost) is the host's.
import type { UiError } from './errors';
import { EstimateDebouncer } from './estimate';
import type { Latest } from './latest';
import type { SpendEstimate, SpendLimits } from './types';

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
  /** The open confirm closes when its estimate goes away (FR-RGN-14). Off, it is only hidden
   *  until the next estimate. */
  confirmFollowsEstimate: boolean;
  /** Any failed estimate or submit, as thrown: a moved project folder is noted here (§11). */
  noteFailure(e: unknown): void;
  /** `reference_unavailable`: a file to send is gone; the tab shows which (FR-REF-21). */
  referenceUnavailable(): void;
}

export interface SpendFlow {
  /** Call after every change: a new cost signature estimates 500 ms later. */
  schedule(): void;
  /** Estimates again for the same inputs. */
  forceEstimate(): void;
  /** Forgets the signature, so the next `schedule` estimates whatever it is. */
  resetEstimate(): void;
  /** The signature last scheduled. */
  signature(): string | null;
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
      ...(host.confirmFollowsEstimate && s.confirmOpen && !s.submitting
        ? { confirmOpen: false, confirmError: null }
        : {}),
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
      if (!latest.isCurrent('estimate', t)) return;
      host.noteFailure(e);
      const error = host.uiError(e);
      set({ estimate: { status: 'error', result: null, error, signature: sig } });
      if (error.code === 'reference_unavailable') host.referenceUnavailable();
    }
  }

  return {
    schedule,
    forceEstimate: () => debouncer.force(),
    resetEstimate: () => debouncer.reset(),
    signature: () => debouncer.signature,
  };
}
