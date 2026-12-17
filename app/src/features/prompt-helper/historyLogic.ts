// Pure helpers for the chat history (#77, FR-PRM-57–59).
import type { ChatThread, ChatThreadEntry } from '../../api';
import { dividerText } from './chatLogic';

/** A thread's date and time in the list and the divider ("Dec 17, 2026, 2:05 PM"). */
export function formatWhen(iso: string): string {
  return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

/** FR-PRM-59: the divider of a continued thread; `at` is the chosen thread's last change, or
 *  null when that thread is gone. */
export function continuedText(at: string | null): string {
  return at ? `Continued from the chat of ${formatWhen(at)}` : 'Continued from an earlier chat';
}

/** The divider of the shown thread: a continued one names the chat it copies (`continuedAt`:
 *  `undefined` while that chat's date loads, then nothing is shown); otherwise #61's. */
export function threadDivider(t: ChatThread, continuedAt: string | null | undefined) {
  if (t.continued_from) return continuedAt === undefined ? null : continuedText(continuedAt);
  return dividerText(t);
}

/** FR-PRM-58: a list row's divider text (`started_after` / `continued_from`), or null. */
export function entryDivider(e: ChatThreadEntry, all: readonly ChatThreadEntry[]): string | null {
  if (e.continued_from)
    return continuedText(all.find((x) => x.thread_id === e.continued_from)?.updated_at ?? null);
  return e.started_after ? dividerText({ started_after: e.started_after } as ChatThread) : null;
}

export const messagesLabel = (n: number) => `${n} message${n === 1 ? '' : 's'}`;
