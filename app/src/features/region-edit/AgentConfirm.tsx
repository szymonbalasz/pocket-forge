// The Agent job dialog (FR-RGN-48/49, FR-GEN-39): RGN's spend confirm for an agent's job. It shows
// the head of the agent confirm queue, one at a time, and only while no other window dialog is
// open. Decline, Escape and Enter on the focused Decline answer `declined`. Mounted for the
// window's lifetime (with or without an open project).
import { useEffect, useState } from 'react';

import {
  agentConfirm,
  newImageLine,
  otherDialogOpen,
  subscribeDialogs,
  useAgentConfirm,
} from './agentQueue';
import { SpendConfirm } from './ConfirmDialog';
import { useRgn } from './store';

/** True while a window dialog other than this one is open; watched only while `active`. */
function useOtherDialogOpen(active: boolean): boolean {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!active) return undefined;
    setOpen(otherDialogOpen());
    return subscribeDialogs(() => setOpen(otherDialogOpen()));
  }, [active]);
  return active && open;
}

export function AgentConfirm() {
  useEffect(() => agentConfirm.start(), []);
  const head = useAgentConfirm((s) => s.queue[0] ?? null);
  const busy = useAgentConfirm((s) => s.busy);
  const error = useAgentConfirm((s) => s.error);
  const spend = useRgn((s) => s.spend);
  const blocked = useOtherDialogOpen(!!head);
  const show = !!head && !blocked;
  return (
    <SpendConfirm
      open={show}
      agent
      bodyKey={head?.request_id}
      estimate={head?.estimate ?? null}
      spend={spend}
      submitting={busy}
      error={error}
      summary={
        head?.output && (
          <p className="gen-confirm-summary tabular" data-testid="rgn-confirm-agent-summary">
            New image · {newImageLine(head.output)}
          </p>
        )
      }
      withSketch={head?.sketch ?? false}
      onClose={() => void agentConfirm.decline()}
      onConfirm={(plan) => void agentConfirm.approve(plan)}
    />
  );
}
