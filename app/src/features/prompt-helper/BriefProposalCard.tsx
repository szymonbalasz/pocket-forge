// A brief proposal card (#77, FR-PRM-55): the whole proposed brief, with Save to brief and
// Copy. Save to brief replaces the brief (the Undo offer is in the brief section) and the card
// then reads "Saved" with the time. Nothing changes the brief without that click. Without
// `onSave` (a read-only chat in History, FR-PRM-58) the card has Copy only.
import { useState } from 'react';

import type { ChatProposal } from '../../api';

export function BriefProposalCard(props: {
  proposal: ChatProposal;
  readOnly?: boolean;
  onSave?: (p: ChatProposal) => Promise<void>;
}) {
  const p = props.proposal;
  const [copied, setCopied] = useState(false);
  const [saving, setSaving] = useState(false);
  return (
    <div
      className="prm-chat-proposal is-brief"
      data-testid="prm-chat-brief-proposal"
      data-record-id={p.id}
    >
      <span className="small muted">Proposed brief</span>
      <pre className="prm-chat-code">
        <code>{p.text}</code>
      </pre>
      <div className="prm-chat-actions">
        {props.onSave && (
          <button
            type="button"
            className="primary"
            data-testid="prm-chat-brief-proposal-save"
            disabled={props.readOnly || saving}
            onClick={() => {
              setSaving(true);
              void props.onSave?.(p).finally(() => setSaving(false));
            }}
          >
            Save to brief
          </button>
        )}
        <button
          type="button"
          data-testid="prm-chat-brief-proposal-copy"
          onClick={() =>
            void navigator.clipboard?.writeText(p.text).then(
              () => setCopied(true),
              () => undefined,
            )
          }
        >
          {copied ? 'Copied' : 'Copy'}
        </button>
        {p.saved_at && (
          <span className="muted small">Saved {new Date(p.saved_at).toLocaleTimeString()}</span>
        )}
      </div>
    </div>
  );
}
