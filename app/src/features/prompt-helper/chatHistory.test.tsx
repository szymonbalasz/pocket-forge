// The chat history in the panel on the mocked core (#77, FR-PRM-57–60): the list, the
// read-only view with Copy only, Back, Continue and its divider, the fresh-session strip, and a
// turn that keeps streaming while History is open.
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';

import { api, type ChatThread, type ChatThreadEntry } from '../../api';
import { baseSnapshot, type FakeTauri } from '../../api/mocks/tauri';
import type { PrmMockSeed } from '../../api/mocks/prm';
import { ChatPanel } from './ChatPanel';
import { resetDockStore } from './dock';
import { continuedText, entryDivider, formatWhen, threadDivider } from './historyLogic';
import { mockPrm } from './testUtils';

let fake: FakeTauri;
const PID = baseSnapshot().project_id;

afterEach(() => {
  cleanup();
  fake.uninstall();
  vi.restoreAllMocks();
});

function setup(seed: PrmMockSeed): void {
  fake = mockPrm(seed);
  resetDockStore();
  const w = window as unknown as { __pfMockHandlers: Record<string, () => unknown> };
  w.__pfMockHandlers.project_get = () => baseSnapshot();
}

const id = (t: string) => screen.getByTestId(t);

async function say(text: string, proposals: number) {
  await waitFor(() => expect(id('prm-chat-input')).toBeTruthy());
  fireEvent.change(id('prm-chat-input'), { target: { value: text } });
  fireEvent.click(id('prm-chat-send'));
  await waitFor(() => expect(screen.getAllByTestId('prm-chat-proposal')).toHaveLength(proposals), {
    timeout: 5000,
  });
}

/** A first chat ("first ideas"), then New chat and a second one ("second"). */
async function twoChats() {
  await api.chat.contextPublish(PID, 'rgn', {});
  render(<ChatPanel />);
  await waitFor(() => expect(id('prm-chat-host').textContent).toBe('Region edit'));
  await say('first ideas', 1);
  fireEvent.click(id('prm-chat-new'));
  await waitFor(() => expect(id('prm-chat-divider').textContent).toBe('New chat'));
  await say('second', 1);
}

const items = () => screen.getAllByTestId('prm-chat-history-item');

test('FR-PRM-57 FR-PRM-58 History lists the chats; an old one opens read-only with Copy only; Back returns', async () => {
  setup({ chat: { consent: true } });
  const writeText = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  await twoChats();
  fireEvent.click(id('prm-chat-history'));
  await waitFor(() => expect(items()).toHaveLength(2));
  expect(fake.callsOf('prm_chat_threads_list')).toContainEqual({ project_id: PID });
  // Newest first; the shown one is "Current".
  expect(items()[0]!.textContent).toContain('second');
  expect(within(items()[0]!).getByTestId('prm-chat-history-current').textContent).toBe('Current');
  // A New chat has no list divider (only `started_after` / `continued_from` have one).
  expect(items()[0]!.textContent).not.toContain('New chat');
  expect(items()[1]!.textContent).toContain('first ideas');
  expect(items()[1]!.textContent).toContain('2 messages');
  expect(within(items()[1]!).queryByTestId('prm-chat-history-current')).toBeNull();
  // No composer, no transcript while History is open.
  expect(screen.queryByTestId('prm-chat-input')).toBeNull();
  expect(screen.queryByTestId('prm-chat-transcript')).toBeNull();

  const oldId = items()[1]!.getAttribute('data-record-id')!;
  fireEvent.click(items()[1]!);
  await waitFor(() => expect(id('prm-chat-history-view')).toBeTruthy());
  expect(fake.callsOf('prm_chat_thread_read')).toEqual([{ project_id: PID, thread_id: oldId }]);
  const view = id('prm-chat-history-view');
  expect(view.textContent).toContain('first ideas');
  expect(within(view).getAllByTestId('prm-chat-proposal')).toHaveLength(1);
  expect(screen.queryByTestId('prm-chat-proposal-replace')).toBeNull();
  expect(screen.queryByTestId('prm-chat-send')).toBeNull();
  fireEvent.click(within(view).getByTestId('prm-chat-proposal-copy'));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith('first ideas'));
  expect(id('prm-chat-history-continue')).toBeTruthy();

  // All chats → the list again; the current entry → back to the shown thread.
  fireEvent.click(id('prm-chat-history-all'));
  await waitFor(() => expect(items()).toHaveLength(2));
  fireEvent.click(items()[0]!);
  await waitFor(() => expect(id('prm-chat-transcript').textContent).toContain('second'));
  // Back from the view, too.
  fireEvent.click(id('prm-chat-history'));
  await waitFor(() => expect(items()).toHaveLength(2));
  fireEvent.click(id('prm-chat-history-back'));
  await waitFor(() => expect(id('prm-chat-input')).toBeTruthy());
  expect(fake.callsOf('prm_chat_thread_continue')).toHaveLength(0);
});

test('FR-PRM-59 FR-PRM-35 Continue copies the chat into the shown thread with its divider and the replay note', async () => {
  setup({ chat: { consent: true } });
  await twoChats();
  fireEvent.click(id('prm-chat-history'));
  await waitFor(() => expect(items()).toHaveLength(2));
  const oldRow = items()[1]!;
  const oldId = oldRow.getAttribute('data-record-id')!;
  fireEvent.click(oldRow);
  await waitFor(() => expect(id('prm-chat-history-continue')).toBeTruthy());
  fireEvent.click(id('prm-chat-history-continue'));
  await waitFor(() => expect(id('prm-chat-transcript').textContent).toContain('first ideas'));
  expect(fake.callsOf('prm_chat_thread_continue')).toEqual([{ project_id: PID, thread_id: oldId }]);
  expect(id('prm-chat-transcript').textContent).not.toContain('second');
  await waitFor(() =>
    expect(id('prm-chat-divider').textContent).toMatch(/^Continued from the chat of /),
  );
  // The next turn starts a fresh session: the earlier messages go again as text.
  expect(id('prm-chat-fresh-session').textContent).toBe(
    'New session: earlier messages re-sent as text.',
  );
  // The copies keep their cards (Replace is live again in the shown thread).
  expect(screen.getAllByTestId('prm-chat-proposal-replace')).toHaveLength(1);
  // History now shows three chats; the continued one is Current and names its source.
  fireEvent.click(id('prm-chat-history'));
  await waitFor(() => expect(items()).toHaveLength(3));
  expect(within(items()[0]!).getByTestId('prm-chat-history-current')).toBeTruthy();
  expect(items()[0]!.textContent).toContain('Continued from the chat of');
});

test('FR-PRM-58 a running turn keeps streaming while History is open; Continue waits for it', async () => {
  setup({ chat: { consent: true } });
  await twoChats();
  await api.chat.fakeSetCase('slow(5)');
  fireEvent.change(id('prm-chat-input'), { target: { value: 'third' } });
  fireEvent.click(id('prm-chat-send'));
  await waitFor(() => expect(id('prm-chat-stop')).toBeTruthy());
  fireEvent.click(id('prm-chat-history'));
  await waitFor(() => expect(items()).toHaveLength(2));
  fireEvent.click(items()[1]!);
  await waitFor(() => expect(id('prm-chat-history-continue')).toBeTruthy());
  expect((id('prm-chat-history-continue') as HTMLButtonElement).disabled).toBe(true);
  // The reply ends while History is open: Continue is free again, and Back shows it whole.
  await waitFor(
    () => expect((id('prm-chat-history-continue') as HTMLButtonElement).disabled).toBe(false),
    { timeout: 5000 },
  );
  fireEvent.click(id('prm-chat-history-back'));
  await waitFor(() =>
    expect(id('prm-chat-transcript').textContent).toContain('You wrote: "third"'),
  );
  expect(screen.getAllByTestId('prm-chat-proposal')).toHaveLength(2);
  expect(fake.callsOf('prm_chat_cancel')).toHaveLength(0);
});

test('FR-PRM-58 FR-PRM-59 the divider texts', () => {
  const at = '2026-12-17T14:05:00.000Z';
  expect(continuedText(at)).toBe(`Continued from the chat of ${formatWhen(at)}`);
  expect(continuedText(null)).toBe('Continued from an earlier chat');
  const row = (p: Partial<ChatThreadEntry>): ChatThreadEntry => ({
    thread_id: 'a',
    created_at: at,
    updated_at: at,
    turns: 2,
    title: 't',
    shown: false,
    ...p,
  });
  const rows = [row({ thread_id: 'b', continued_from: 'a' }), row({})];
  expect(entryDivider(rows[0]!, rows)).toBe(continuedText(at));
  expect(entryDivider(row({ continued_from: 'gone' }), rows)).toBe(continuedText(null));
  expect(
    entryDivider(row({ started_after: { reason: 'picked', revision_id: 'r', seq: 3 } }), rows),
  ).toBe('New chat after picking r3');
  expect(entryDivider(row({}), rows)).toBeNull();
  const t = { id: 'b', turns: [], continued_from: 'a' } as unknown as ChatThread;
  expect(threadDivider(t, undefined)).toBeNull();
  expect(threadDivider(t, at)).toBe(continuedText(at));
  expect(threadDivider({ ...t, continued_from: undefined, previous_thread_id: 'x' }, null)).toBe(
    'New chat',
  );
});

test('FR-PRM-58 FR-PRM-55 an old chat shows its brief card with Copy only; the brief block is not repeated as text', async () => {
  setup({ chat: { consent: true, case: 'brief_proposal' } });
  const writeText = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  await twoChats();
  fireEvent.click(id('prm-chat-history'));
  await waitFor(() => expect(items()).toHaveLength(2));
  fireEvent.click(items()[1]!);
  await waitFor(() => expect(id('prm-chat-history-view')).toBeTruthy());
  const view = id('prm-chat-history-view');
  // One prompt card and one brief card, counted apart: the prompt fence is the card, not text.
  expect(within(view).getAllByTestId('prm-chat-proposal')).toHaveLength(1);
  const card = within(view).getByTestId('prm-chat-brief-proposal');
  expect(within(view).queryAllByTestId('prm-chat-brief-proposal')).toHaveLength(1);
  // The brief fence is hidden (only the card shows it); no prompt fence is left as code.
  expect(view.querySelector('pre[data-lang="brief"]')).toBeNull();
  expect(view.querySelector('pre[data-lang="prompt"]')).toBeNull();
  expect(view.textContent!.split('Plan: first ideas')).toHaveLength(2);
  // Copy only: no Save to brief in a read-only chat.
  expect(within(card).queryByTestId('prm-chat-brief-proposal-save')).toBeNull();
  fireEvent.click(within(card).getByTestId('prm-chat-brief-proposal-copy'));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith(
      'Plan: first ideas\nDone: nothing yet.\nNext: follow the plan.',
    ),
  );
  expect(fake.callsOf('prm_chat_brief_accept')).toHaveLength(0);
});
