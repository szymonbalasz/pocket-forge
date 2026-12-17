// The chat history (#77, FR-PRM-57–59): the list of the project's chat threads, one shown
// read-only (transcript and cards with Copy only: no Replace, no Save to brief, no Send), and
// Continue, which copies it into a new thread. The panel stays mounted under it, so a running
// turn keeps streaming into the shown thread while History is open.
import { useCallback, useEffect, useState } from 'react';

import {
  api,
  type ChatProposal,
  type ChatThread,
  type ChatThreadEntry,
  type ChatTurn,
} from '../../api';
import { BriefProposalCard } from './BriefProposalCard';
import { fixWorthShowing, HOST_LABEL, replySegments } from './chatLogic';
import { entryDivider, formatWhen, messagesLabel, threadDivider } from './historyLogic';
import './history.css';

function messageOf(e: unknown): string {
  const x = e as { message?: string };
  return x.message ?? String(e);
}

/** The date of the chat a continued thread copies (FR-PRM-59's divider): `undefined` while it
 *  loads, `null` when that chat is gone. */
export function useContinuedFromAt(
  projectId: string | null,
  from: string | undefined,
): string | null | undefined {
  const [found, setFound] = useState<{ from: string; at: string | null } | null>(null);
  useEffect(() => {
    if (!projectId || !from) return;
    let stale = false;
    api.chat.threadsList(projectId).then(
      (rows) => {
        if (!stale)
          setFound({ from, at: rows.find((r) => r.thread_id === from)?.updated_at ?? null });
      },
      () => !stale && setFound({ from, at: null }),
    );
    return () => {
      stale = true;
    };
  }, [projectId, from]);
  return found && found.from === from ? found.at : undefined;
}

export function ChatHistory(props: {
  projectId: string;
  /** A send or a reply is running: Continue waits (the core refuses it with `busy`). */
  busy: boolean;
  /** Back to the shown thread. */
  onBack(): void;
  /** Continue started a new thread: the panel shows it. */
  onContinued(): void;
}) {
  const { projectId } = props;
  const [rows, setRows] = useState<ChatThreadEntry[] | null>(null);
  const [open, setOpen] = useState<ChatThread | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [continuing, setContinuing] = useState(false);

  const loadList = useCallback(async () => {
    try {
      setRows(await api.chat.threadsList(projectId));
    } catch (e) {
      setProblem(messageOf(e));
    }
  }, [projectId]);
  useEffect(() => {
    void loadList();
  }, [loadList]);

  const show = async (id: string) => {
    setProblem(null);
    try {
      setOpen(await api.chat.threadRead(projectId, id));
    } catch (e) {
      setProblem(messageOf(e));
      void loadList();
    }
  };

  const shownId = rows?.find((r) => r.shown)?.thread_id ?? null;
  const doContinue = async () => {
    if (!open || continuing) return;
    setContinuing(true);
    setProblem(null);
    try {
      await api.chat.threadContinue(projectId, open.id);
      props.onContinued();
    } catch (e) {
      setProblem(messageOf(e));
      setContinuing(false);
    }
  };

  const openRow = open ? rows?.find((r) => r.thread_id === open.id) : undefined;
  const openDivider = open
    ? threadDivider(
        open,
        open.continued_from
          ? (rows?.find((r) => r.thread_id === open.continued_from)?.updated_at ?? null)
          : null,
      )
    : null;

  return (
    <section className="prm-chat-history" aria-label="Chat history">
      <div className="prm-chat-history-bar">
        <button type="button" data-testid="prm-chat-history-back" onClick={props.onBack}>
          ‹ Back
        </button>
        {open && (
          <button
            type="button"
            className="link"
            data-testid="prm-chat-history-all"
            onClick={() => setOpen(null)}
          >
            All chats
          </button>
        )}
        {open && open.id !== shownId && (
          <button
            type="button"
            className="primary prm-chat-history-continue"
            data-testid="prm-chat-history-continue"
            title={
              props.busy
                ? 'Wait for the reply to finish, or stop it'
                : 'Start a new chat holding a copy of this one'
            }
            disabled={props.busy || continuing}
            onClick={() => void doContinue()}
          >
            Continue
          </button>
        )}
      </div>
      {problem && (
        <p className="prm-chat-error" role="alert" data-testid="prm-chat-history-error">
          {problem}
        </p>
      )}
      {open ? (
        <ol
          className="prm-chat-transcript"
          aria-label={`Chat of ${formatWhen(openRow?.updated_at ?? open.updated_at)}`}
          data-testid="prm-chat-history-view"
          data-record-id={open.id}
        >
          {openDivider && <li className="prm-chat-divider">{openDivider}</li>}
          {open.turns.length === 0 && (
            <li className="prm-chat-empty">Nothing was said in this chat.</li>
          )}
          {open.turns.map((t) => (
            <ReadOnlyTurn key={t.id} turn={t} />
          ))}
        </ol>
      ) : (
        <ol className="prm-chat-history-list" data-testid="prm-chat-history-list">
          {rows === null && <li className="muted small">Loading…</li>}
          {rows?.map((r) => {
            const divider = entryDivider(r, rows);
            return (
              <li key={r.thread_id}>
                <button
                  type="button"
                  className={`prm-chat-history-item${r.shown ? ' is-current' : ''}`}
                  data-testid="prm-chat-history-item"
                  data-record-id={r.thread_id}
                  onClick={() => (r.shown ? props.onBack() : void show(r.thread_id))}
                >
                  <span className="prm-chat-history-meta small muted">
                    {formatWhen(r.updated_at)} · {messagesLabel(r.turns)}
                    {r.shown && (
                      <span className="prm-chat-tag" data-testid="prm-chat-history-current">
                        Current
                      </span>
                    )}
                  </span>
                  <span className="prm-chat-history-title">{r.title}</span>
                  {divider && <span className="small muted">{divider}</span>}
                </button>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}

/** One turn of a read-only chat: the text, its context summary, cards with Copy only, and how
 *  a reply ended (no Retry, no Resend). */
function ReadOnlyTurn({ turn: t }: { turn: ChatTurn }) {
  if (t.role === 'user')
    return (
      <li className="prm-chat-turn is-user" data-record-id={t.id}>
        <span className="prm-chat-tag">{HOST_LABEL[t.host]}</span>
        <p className="prm-chat-text">{t.text}</p>
        {t.context && <span className="prm-chat-summary small muted">{t.context.summary}</span>}
      </li>
    );
  // #77 (FR-PRM-55): prompt cards and the brief card are counted apart, as in the live panel.
  const prompts = (t.proposals ?? []).filter((p) => p.kind !== 'brief');
  const briefCard = t.proposals?.find((p) => p.kind === 'brief');
  return (
    <li className="prm-chat-turn is-reply" data-record-id={t.id}>
      {replySegments(t.text, prompts.length, !!briefCard).map((s, i) =>
        s.kind === 'code' ? (
          <pre key={i} className="prm-chat-code" data-lang={s.lang || undefined}>
            <code>{s.text}</code>
          </pre>
        ) : (
          <p key={i} className="prm-chat-text">
            {s.text}
          </p>
        ),
      )}
      {prompts.map((p) => (
        <CopyCard key={p.id} proposal={p} />
      ))}
      {briefCard && <BriefProposalCard proposal={briefCard} />}
      {t.state === 'canceled' && <p className="muted small">Stopped.</p>}
      {t.state === 'interrupted' && <p className="muted small">Interrupted.</p>}
      {t.state === 'failed' && t.error && (
        <div className="prm-chat-error">
          <p>{t.error.message}</p>
          {fixWorthShowing(t.error.fix) && <p className="muted small">{t.error.fix}</p>}
        </div>
      )}
    </li>
  );
}

/** A proposal card in a read-only chat: Copy only (FR-PRM-58). */
function CopyCard({ proposal: p }: { proposal: ChatProposal }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="prm-chat-proposal" data-testid="prm-chat-proposal" data-record-id={p.id}>
      <pre className="prm-chat-code">
        <code>{p.text}</code>
      </pre>
      <div className="prm-chat-actions">
        <button
          type="button"
          data-testid="prm-chat-proposal-copy"
          onClick={() =>
            void navigator.clipboard?.writeText(p.text).then(
              () => setCopied(true),
              () => undefined,
            )
          }
        >
          {copied ? 'Copied' : 'Copy'}
        </button>
      </div>
    </div>
  );
}
