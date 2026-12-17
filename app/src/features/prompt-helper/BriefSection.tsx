// The brief section of the chat panel (#77, FR-PRM-53), above the transcript. Collapsed it shows
// "Brief" and the brief's first line (or "No brief yet"); expanded, a textarea, a character
// count and Save / Cancel. Save is the only manual way the brief changes; an unsaved edit is
// never sent (FR-PRM-54). Collapsed or expanded is remembered per machine with the dock
// (`prompt_chat.dock.brief_open`). It also holds the Undo offer after Save to brief (FR-PRM-55).
import { useEffect, useRef, useState } from 'react';

import { api } from '../../api';
import { BRIEF_MAX, briefChars, briefFirstLine, type BriefState } from './brief';

export const BRIEF_PLACEHOLDER = "What is this map for? Style, plan, what's done, what's next.";

export function BriefSection(props: {
  state: BriefState;
  /** The remembered state (`prompt_chat.dock.brief_open`); absent = collapsed. */
  initialOpen: boolean;
}) {
  const { brief, problem, undo } = props.state;
  const [open, setOpen] = useState(props.initialOpen);
  const saved = brief?.text ?? '';
  const [draft, setDraft] = useState(saved);
  const [saving, setSaving] = useState(false);
  /** The saved text the draft started from: a change elsewhere replaces an untouched draft. */
  const base = useRef(saved);
  useEffect(() => {
    if (draft === base.current) setDraft(saved);
    base.current = saved;
    // Only a new saved text moves the draft; typing never does.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [saved]);

  const readOnly = !!brief?.read_only;
  const chars = briefChars(draft);
  const over = chars > BRIEF_MAX;
  const dirty = draft !== saved;

  const toggle = () => {
    const next = !open;
    setOpen(next);
    void api.chat.settingsPut({ dock: { brief_open: next } }).catch(() => undefined);
  };

  const save = async () => {
    if (!dirty || over || readOnly || saving) return;
    setSaving(true);
    try {
      await props.state.save(draft);
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="prm-chat-brief" data-testid="prm-chat-brief" aria-label="Project brief">
      <button
        type="button"
        className="prm-chat-brief-toggle"
        data-testid="prm-chat-brief-toggle"
        aria-expanded={open}
        onClick={toggle}
      >
        <span className="prm-chat-brief-caret" aria-hidden>
          {open ? '▾' : '▸'}
        </span>
        <strong>Brief</strong>
        {!open && <span className="prm-chat-brief-line muted">{briefFirstLine(saved)}</span>}
      </button>
      {open && (
        <div className="prm-chat-brief-body">
          <textarea
            data-testid="prm-chat-brief-text"
            aria-label="Project brief"
            rows={5}
            value={draft}
            readOnly={readOnly}
            placeholder={BRIEF_PLACEHOLDER}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && e.ctrlKey) {
                e.preventDefault();
                void save();
              }
            }}
          />
          <div className="prm-chat-actions">
            <span
              className={`small ${over ? 'prm-chat-warn' : 'muted'}`}
              data-testid="prm-chat-brief-count"
            >
              {chars} / {BRIEF_MAX}
            </span>
            {readOnly && (
              <span className="prm-chat-warn small">
                Read-only project: the brief can&apos;t change.
              </span>
            )}
            <button
              type="button"
              data-testid="prm-chat-brief-cancel"
              disabled={!dirty || saving}
              onClick={() => setDraft(saved)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="primary"
              data-testid="prm-chat-brief-save"
              disabled={!dirty || over || readOnly || saving}
              onClick={() => void save()}
            >
              Save
            </button>
          </div>
        </div>
      )}
      {brief?.corrupt_set_aside && (
        <p className="prm-chat-warn small" role="status" data-testid="prm-chat-brief-corrupt">
          The brief file couldn&apos;t be read. It was set aside and the brief starts empty.
        </p>
      )}
      {problem && (
        <p className="prm-chat-error small" role="alert" data-testid="prm-chat-brief-error">
          {problem}
        </p>
      )}
      {undo && (
        <p className="small muted prm-chat-brief-toast" role="status">
          Saved to the brief.{' '}
          <button
            type="button"
            className="link small"
            data-testid="prm-chat-brief-undo"
            onClick={() => void props.state.undoAccept()}
          >
            Undo
          </button>{' '}
          <button
            type="button"
            className="link small"
            aria-label="Dismiss"
            onClick={props.state.dismissUndo}
          >
            ×
          </button>
        </p>
      )}
    </section>
  );
}
