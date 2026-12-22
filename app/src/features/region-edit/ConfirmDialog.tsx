// The spend confirm dialog (§7, FR-RGN-14/15/16): estimate, spend after this job, cap, threshold
// or unknown-cost warning, first-submit cap setup and the explicit "raise cap"
// field. The only blocking modal (ui-guidelines). Esc closes; Enter never confirms an
// over-threshold or unknown-cost job. GEN's New image tab shows the same dialog (FR-GEN-21)
// through `SpendConfirm`, with its own summary line.
import { useMemo, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { Checkbox, Dialog } from 'radix-ui';

import type { Spend } from '../../api';
import {
  confirmPlan,
  initialForm,
  type ConfirmForm,
  type ConfirmPlan,
} from '../../shared/spend/confirm';
import { errorText, type UiError } from '../../shared/spend/errors';
import type { SpendEstimate } from '../../shared/spend/types';
import { IconCheck } from '../../shell/icons';
import { referencesOnKeys, useReferencesBlock } from '../references';
import { amountLabel } from './format';
import { rgn, useRgn } from './store';

export function ConfirmDialog() {
  const s = useRgn((x) => x);
  return (
    <SpendConfirm
      open={s.confirmOpen}
      estimate={s.estimate.result}
      spend={s.spend}
      submitting={s.submitting}
      error={s.confirmError}
      onClose={() => rgn.closeConfirm()}
      onConfirm={(plan) => void rgn.confirm(plan)}
    />
  );
}

export interface SpendConfirmProps {
  open: boolean;
  estimate: SpendEstimate | null;
  spend: Spend | null;
  submitting: boolean;
  error: UiError | null;
  /** What is being submitted (GEN: "New image · W × H"), above the table. */
  summary?: ReactNode;
  /** GEN: a structural sketch is sent too (R84: "with a sketch and N references"). */
  withSketch?: boolean;
  /** FR-RGN-48: an agent's job, approved in the window. Titled "Agent job", Cancel focused, so
   *  Enter and Escape decline; the reference count is the request's, not the panel's ticks. */
  agent?: boolean;
  /** Keys the dialog body (the agent's request id); default: the estimate id. */
  bodyKey?: string;
  onClose(): void;
  onConfirm(plan: ConfirmPlan): void;
}

/** "with 2 references", "with a sketch", "with a sketch and 2 references" (FR-RGN-45, R84). */
export function sentWith(references: number, sketch: boolean): string {
  const refs = `${references} reference${references === 1 ? '' : 's'}`;
  if (!sketch) return `with ${refs}`;
  return references > 0 ? `with a sketch and ${refs}` : 'with a sketch';
}

/** The dialog for any job (RGN's region edit, GEN's new image). */
export function SpendConfirm(props: SpendConfirmProps) {
  const est = props.estimate;
  const open = props.open && !!est;
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !o && props.onClose()}>
      {open && est && (
        <ConfirmBody key={props.bodyKey ?? est.estimate_id} {...props} estimate={est} />
      )}
    </Dialog.Root>
  );
}

function ConfirmBody(props: SpendConfirmProps & { estimate: SpendEstimate }) {
  const s = { spend: props.spend, submitting: props.submitting, confirmError: props.error };
  const est = props.estimate;
  const agent = !!props.agent;
  // walk-61 L3: the live spend settings win over the estimate's copy. An estimate reused after
  // the first submit stored the limits still has none (and `set_cap`); asking again was wrong.
  // An agent's job (FR-RGN-48, walk-mcp L4): the core's own estimate in the request, assessed
  // when it asked; the window's copy can be stale.
  const stored = agent
    ? { cap: est.cap, threshold: est.threshold }
    : { cap: s.spend?.cap ?? est.cap, threshold: s.spend?.threshold ?? est.threshold };
  const live = agent ? est : { ...est, ...stored, spend: s.spend?.spend ?? est.spend };
  const [form, setForm] = useState<ConfirmForm>(() => initialForm(live, stored.threshold));
  // FR-RGN-45: the count follows the block's selection, not the (reused) estimate.
  const refsBlock = useReferencesBlock();
  const onKeys = useMemo(() => (agent ? null : referencesOnKeys(refsBlock)), [agent, refsBlock]);
  const plan = useMemo(
    () => confirmPlan(live, stored, form, onKeys, agent),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [est, s.spend, form, onKeys],
  );
  const okRef = useRef<HTMLButtonElement>(null);
  const capRef = useRef<HTMLInputElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  const confirm = () => {
    if (plan.canConfirm && !s.submitting) props.onConfirm(plan);
  };
  // FR-RGN-48: Enter never approves an agent's job.
  const enterConfirms = plan.enterConfirms && !agent;
  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    // Enter in a field: only a job within the threshold, with a known cost, confirms.
    if (enterConfirms) confirm();
  };
  const unit = plan.unit;
  const money = (n: number | null) => (n === null ? '—' : amountLabel(n, unit));

  return (
    <Dialog.Portal>
      <Dialog.Overlay className="rgn-overlay" />
      <Dialog.Content
        className="rgn-dialog"
        data-testid="rgn-confirm"
        data-over-cap={plan.overCap ? 'true' : 'false'}
        data-over-threshold={plan.overThreshold ? 'true' : 'false'}
        data-unknown-cost={plan.unknownCost ? 'true' : 'false'}
        data-setup={plan.setup ? 'true' : 'false'}
        data-agent-confirm={agent ? 'true' : undefined}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          // Default focus: the field to fill, else Cancel when a second confirmation is
          // needed (so Enter can't confirm), else OK. An agent's job: always Cancel (#64).
          (agent
            ? cancelRef
            : plan.setup || plan.overCap
              ? capRef
              : plan.needsSecond
                ? cancelRef
                : okRef
          ).current?.focus();
        }}
      >
        <Dialog.Title className="rgn-dialog-title">
          {agent ? 'Agent job' : 'Submit this job?'}
        </Dialog.Title>
        {agent && (
          <p className="rgn-dialog-agent small" data-testid="rgn-confirm-agent">
            Requested by an agent
          </p>
        )}
        <Dialog.Description className="muted small">
          Spend is checked against your session cap before anything is sent.
        </Dialog.Description>
        {props.summary}
        <form onSubmit={onSubmit}>
          <dl className="rgn-dialog-table tabular">
            <dt>Estimate</dt>
            <dd data-testid="rgn-confirm-estimate">
              {plan.cost === 'unknown' ? 'unknown' : amountLabel(plan.cost, unit)}
              {(plan.references > 0 || props.withSketch) && (
                <span data-testid="rgn-confirm-references">
                  {' '}
                  {sentWith(plan.references, !!props.withSketch)}
                </span>
              )}
            </dd>
            <dt>Session spend after this job</dt>
            <dd data-testid="rgn-confirm-spend">
              {money(plan.spendAfter)}
              {plan.unknownCost ? ' + unknown' : ''}
            </dd>
            <dt>Spend cap</dt>
            <dd>{money(plan.cap)}</dd>
            <dt>Per-job threshold</dt>
            <dd>{money(plan.threshold)}</dd>
          </dl>

          {plan.setup && (
            <fieldset className="rgn-dialog-setup">
              <legend>Set your spend limits (asked once, stored on this machine)</legend>
              <label>
                Session spend cap ({unit})
                <input
                  ref={capRef}
                  type="number"
                  min={0}
                  className="tabular"
                  data-testid="rgn-confirm-cap"
                  value={form.cap}
                  onChange={(e) => setForm({ ...form, cap: e.target.value })}
                />
              </label>
              <label>
                Ask twice above ({unit} per job)
                <input
                  type="number"
                  min={0}
                  className="tabular"
                  data-testid="rgn-confirm-threshold"
                  value={form.threshold}
                  onChange={(e) => setForm({ ...form, threshold: e.target.value })}
                />
              </label>
            </fieldset>
          )}

          {!plan.setup && (plan.overCap || form.cap !== String(stored.cap ?? '')) && (
            <div className="rgn-dialog-warn" data-testid="rgn-confirm-over-cap">
              {plan.overCap && (
                <p>
                  This job would bring the session to {money(plan.spendAfter)}, over the cap of{' '}
                  {money(plan.cap)}.
                </p>
              )}
              <label>
                Raise cap to ({unit})
                <input
                  ref={capRef}
                  type="number"
                  min={0}
                  className="tabular"
                  data-testid="rgn-confirm-cap"
                  value={form.cap}
                  onChange={(e) => setForm({ ...form, cap: e.target.value })}
                />
              </label>
            </div>
          )}

          {plan.needsSecond && (
            <div className="rgn-dialog-warn" data-testid="rgn-confirm-warning">
              <p>
                {plan.unknownCost
                  ? 'The provider can’t tell what this job costs. It could be more than you expect.'
                  : `This job costs more than your per-job threshold of ${money(plan.threshold)}.`}
              </p>
              <label className="rgn-check">
                <Checkbox.Root
                  className="rgn-checkbox"
                  data-testid="rgn-confirm-second"
                  checked={form.second}
                  onCheckedChange={(v) => setForm({ ...form, second: v === true })}
                >
                  <Checkbox.Indicator>
                    <IconCheck size={12} />
                  </Checkbox.Indicator>
                </Checkbox.Root>
                {plan.unknownCost ? 'Yes, submit with an unknown cost' : 'Yes, spend this much'}
              </label>
            </div>
          )}

          {s.confirmError && (
            <p className="error small" data-testid="rgn-confirm-error">
              {errorText(s.confirmError.code, s.confirmError.message)}
            </p>
          )}
          {plan.blocker && <p className="muted small">{plan.blocker}</p>}

          <div className="rgn-dialog-buttons">
            <Dialog.Close asChild>
              <button type="button" ref={cancelRef} data-testid="rgn-confirm-cancel">
                {agent ? 'Decline' : 'Cancel'}
              </button>
            </Dialog.Close>
            <button
              type="button"
              ref={okRef}
              className="primary"
              data-testid="rgn-confirm-ok"
              disabled={!plan.canConfirm || s.submitting}
              onClick={confirm}
              onKeyDown={(e) => {
                // Enter on the focused button must not confirm a job that needs asking twice.
                if (e.key === 'Enter' && !enterConfirms) e.preventDefault();
              }}
            >
              {s.submitting ? 'Submitting…' : agent ? 'Approve' : 'Submit'}
            </button>
          </div>
        </form>
      </Dialog.Content>
    </Dialog.Portal>
  );
}
