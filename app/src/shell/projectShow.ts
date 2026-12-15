// FR-PRJ-62, FR-MCP-21: an agent asks the window to open a project (`project:show-requested`).
// The window opens it through its own close guards, as switching projects does (pending draft
// and mask saves flushed, the export and unsaved questions asked), and answers with
// `project_show_answer`. One window dialog at a time (FR-MCP-25): a request waits while any
// dialog is open or another agent request holds the window, inside its 30 s, which count from
// the request; the core answers `timeout` after that, so a later answer is dropped.
import { api, onEvent, type ShowAnswer } from '../api';
import { dialogOpen, holdWindow, subscribeDialogs, windowHeld } from '../shared/dialogs';
import { projectStore, type ShowResult } from '../store/project';
import { closingDown } from './appClose';

/** The core's wait (FR-PRJ-62). */
export const SHOW_TIMEOUT_MS = 30_000;
/** The name a running show request holds the window under (the Agent job dialog waits). */
export const SHOW_HOLD = 'project-show';

interface Waiting {
  request_id: string;
  path: string;
  /** When the core stops waiting (30 s after the request arrived). */
  deadline: number;
  timer: ReturnType<typeof setTimeout>;
}

let queue: Waiting[] = [];
/** The running request: it ends at its answer or at its deadline, whichever comes first. */
let running: { request_id: string; expired: boolean } | null = null;
let offDialogs: (() => void) | null = null;

function answerOf(requestId: string, r: ShowResult): ShowAnswer {
  if (r === 'opened') return { request_id: requestId, outcome: 'opened' };
  // `failed` (the open itself failed after the old project closed): the agent didn't get it.
  const reason = r === 'unsaved' ? 'unsaved' : 'owner_cancelled';
  return { request_id: requestId, outcome: 'refused', reason };
}

async function answer(a: ShowAnswer): Promise<void> {
  try {
    await api.project.showAnswer(a);
  } catch {
    // `unknown_id`: the request timed out meanwhile; nothing to answer any more.
  }
}

function drop(requestId: string): void {
  const w = queue.find((x) => x.request_id === requestId);
  if (!w) return;
  clearTimeout(w.timer);
  queue = queue.filter((x) => x !== w);
  sync();
}

/** Starts the oldest request once the window is free. */
function next(): void {
  if (running) return;
  if (closingDown() && queue.length > 0) {
    // FR-UPD-09: the update's guards passed and it is installing: nothing opens any more.
    for (const w of queue) {
      clearTimeout(w.timer);
      refuse(w.request_id);
    }
    queue = [];
    sync();
    return;
  }
  const head = queue[0];
  if (!head) return;
  if (dialogOpen() || windowHeld(SHOW_HOLD)) return;
  clearTimeout(head.timer);
  queue = queue.slice(1);
  const run = { request_id: head.request_id, expired: false };
  running = run;
  holdWindow(SHOW_HOLD, true);
  const end = () => {
    if (running !== run) return;
    running = null;
    sync();
  };
  // Still inside its 30 s: a guard question left open past them no longer holds the window, and
  // a late answer to it doesn't open the project (the agent got `timeout`).
  const expiry = setTimeout(
    () => {
      run.expired = true;
      end();
    },
    Math.max(0, head.deadline - Date.now()),
  );
  void projectStore
    .show(head.path, () => !run.expired)
    .then(
      (r) => (run.expired ? undefined : answer(answerOf(head.request_id, r))),
      () => (run.expired ? undefined : answer(answerOf(head.request_id, 'failed'))),
    )
    .finally(() => {
      clearTimeout(expiry);
      end();
    });
}

/** Holds the window while a request runs (never while it waits: a waiting Agent job dialog
 *  would then wait for it, and it for the dialog); watches dialogs only while one waits. */
function sync(): void {
  holdWindow(SHOW_HOLD, running !== null);
  if (queue.length > 0 && !offDialogs) offDialogs = subscribeDialogs(next);
  if (queue.length === 0 && offDialogs) {
    offDialogs();
    offDialogs = null;
  }
  next();
}

/** FR-UPD-09: an agent request after the update's guards passed: `owner_cancelled`. */
function refuse(requestId: string): void {
  void answer({ request_id: requestId, outcome: 'refused', reason: 'owner_cancelled' });
}

function push(requestId: string, path: string): void {
  if (queue.some((w) => w.request_id === requestId)) return;
  if (closingDown()) {
    refuse(requestId);
    return;
  }
  // The core stops waiting 30 s after the request: one still queued then is dropped.
  const timer = setTimeout(() => drop(requestId), SHOW_TIMEOUT_MS);
  queue = [
    ...queue,
    { request_id: requestId, path, deadline: Date.now() + SHOW_TIMEOUT_MS, timer },
  ];
  sync();
}

/** Listens for show requests for the window's lifetime. Returns the removal. */
export function installProjectShow(): () => void {
  const listening = onEvent('project:show-requested', (p) => push(p.request_id, p.path));
  return () => {
    void listening.then(
      (off) => off(),
      () => undefined,
    );
    resetProjectShow();
  };
}

/** Tests: forget every request. */
export function resetProjectShow(): void {
  for (const w of queue) clearTimeout(w.timer);
  queue = [];
  running = null;
  offDialogs?.();
  offDialogs = null;
  holdWindow(SHOW_HOLD, false);
}
