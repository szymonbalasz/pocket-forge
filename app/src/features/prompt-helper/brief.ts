// The project brief for the chat panel (#77, FR-PRM-52..55): loads `prm_brief_get` for the open
// project and reloads on `prm:brief-changed`. Save (`prm_brief_put`) and Save to brief
// (`prm_chat_brief_accept`) are the only ways it changes; Save to brief offers Undo, a put of
// `previous_text`, until the brief changes some other way.
import { useCallback, useEffect, useRef, useState } from 'react';

import { api, onEvent, type ChatBrief, type ChatProposal } from '../../api';

/** FR-PRM-52: the brief is 0–4000 characters (the core checks it). */
export const BRIEF_MAX = 4000;

/** Characters as the core counts them (Unicode scalar values, not UTF-16 units). */
export const briefChars = (text: string): number => [...text].length;

/** FR-PRM-53: the collapsed line: the brief's first non-empty line, or "No brief yet". */
export function briefFirstLine(text: string | undefined): string {
  const line = (text ?? '').split('\n').find((l) => l.trim());
  return line?.trim() ?? 'No brief yet';
}

/** The Undo offer after Save to brief: the brief it saved and the text Undo puts back. */
export interface BriefUndo {
  updatedAt: string;
  previous: string;
}

export interface BriefState {
  /** `null` while loading, or with no project. */
  brief: ChatBrief | null;
  /** The last Save / Save to brief / Undo that failed (`locked`, `read_only`, …). */
  problem: string | null;
  undo: BriefUndo | null;
  /** Save: true when it worked (the editor keeps its text otherwise). */
  save(text: string): Promise<boolean>;
  /** Save to brief: true when it worked. */
  accept(p: ChatProposal): Promise<boolean>;
  /** Undo after Save to brief. */
  undoAccept(): Promise<void>;
  dismissUndo(): void;
}

function messageOf(e: unknown): string {
  const x = e as { message?: string };
  return x.message ?? String(e);
}

export function useBrief(pid: string | null): BriefState {
  const [brief, setBrief] = useState<ChatBrief | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [undo, setUndo] = useState<BriefUndo | null>(null);
  const pidRef = useRef(pid);
  pidRef.current = pid;
  /** Only the latest load's answer is applied (a late one never overwrites a newer one). */
  const seq = useRef(0);

  const load = useCallback(async (id: string | null) => {
    const n = ++seq.current;
    if (!id) return setBrief(null);
    try {
      const b = await api.chat.briefGet(id);
      if (n === seq.current && pidRef.current === id) setBrief(b);
    } catch {
      // The project closed meanwhile.
    }
  }, []);

  useEffect(() => {
    setBrief(null);
    setProblem(null);
    setUndo(null);
    void load(pid);
  }, [pid, load]);

  useEffect(() => {
    const sub = onEvent('prm:brief-changed', (e) => {
      if (e.project_id === pidRef.current) void load(e.project_id);
    });
    return () =>
      void sub.then(
        (off) =>
          void Promise.resolve()
            .then(off)
            .catch(() => undefined),
        () => undefined,
      );
  }, [load]);

  // Undo is offered only for the brief Save to brief wrote.
  useEffect(() => {
    if (undo && brief && brief.updated_at !== undo.updatedAt) setUndo(null);
  }, [brief, undo]);

  const apply = (b: ChatBrief) => {
    seq.current += 1;
    setBrief(b);
    setProblem(null);
  };

  const save = async (text: string) => {
    if (!pid) return false;
    try {
      apply(await api.chat.briefPut(pid, text));
      return true;
    } catch (e) {
      setProblem(messageOf(e));
      return false;
    }
  };

  const accept = async (p: ChatProposal) => {
    if (!pid) return false;
    try {
      const before = brief?.updated_at ?? null;
      const b = await api.chat.briefAccept(pid, p.id);
      apply(b);
      // The same text as the brief changes nothing, so there is nothing to undo.
      if (b.updated_at && b.updated_at !== before)
        setUndo({ updatedAt: b.updated_at, previous: b.previous_text ?? '' });
      return true;
    } catch (e) {
      setProblem(messageOf(e));
      return false;
    }
  };

  const undoAccept = async () => {
    if (!undo) return;
    setUndo(null);
    await save(undo.previous);
  };

  return { brief, problem, undo, save, accept, undoAccept, dismissUndo: () => setUndo(null) };
}
