// The project brief in the chat panel (#77, FR-PRM-52..55) on the mocked core: the brief
// section (collapsed line, editor, count, Save / Cancel, remembered open state, read-only,
// locked), brief proposal cards (Save to brief, Copy, "Saved", the Undo offer) and the reply
// text without the card's fence.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';

import { api, type ProjectSnapshot } from '../../api';
import { baseSnapshot, type FakeTauri } from '../../api/mocks/tauri';
import type { PrmMockSeed } from '../../api/mocks/prm';
import { briefChars, briefFirstLine } from './brief';
import { BRIEF_PLACEHOLDER } from './BriefSection';
import { ChatPanel } from './ChatPanel';
import { replySegments } from './chatLogic';
import { resetDockStore } from './dock';
import { mockPrm } from './testUtils';

let fake: FakeTauri;
const PID = baseSnapshot().project_id;

afterEach(() => {
  cleanup();
  fake.uninstall();
  vi.restoreAllMocks();
});

function setup(seed: PrmMockSeed, project: ProjectSnapshot | null = baseSnapshot()): void {
  fake = mockPrm(seed);
  resetDockStore();
  const w = window as unknown as { __pfMockHandlers: Record<string, () => unknown> };
  w.__pfMockHandlers.project_get = () => project;
}

const id = (t: string) => screen.getByTestId(t);
const text = () => id('prm-chat-brief-text') as HTMLTextAreaElement;
const button = (t: string) => id(t) as HTMLButtonElement;

async function sendTurn(message: string) {
  await waitFor(() => expect(id('prm-chat-host').textContent).toBe('Region edit'));
  fireEvent.change(id('prm-chat-input'), { target: { value: message } });
  fireEvent.click(id('prm-chat-send'));
}

test('FR-PRM-53 collapsed: "Brief" and the first line, or "No brief yet"', async () => {
  expect(briefFirstLine('')).toBe('No brief yet');
  expect(briefFirstLine('\n  A crypt.  \nNext: bones.')).toBe('A crypt.');
  expect(briefChars('é🙂')).toBe(2);

  setup({ chat: { consent: true } });
  render(<ChatPanel />);
  await waitFor(() => expect(id('prm-chat-brief-toggle').textContent).toBe('▸BriefNo brief yet'));
  expect(screen.queryByTestId('prm-chat-brief-text')).toBeNull();
  cleanup();
  fake.uninstall();

  setup({ chat: { consent: true, brief: 'A dwarven mine.\nNext: the forge.' } });
  render(<ChatPanel />);
  await waitFor(() => expect(id('prm-chat-brief-toggle').textContent).toContain('A dwarven mine.'));
  expect(id('prm-chat-brief-toggle').getAttribute('aria-expanded')).toBe('false');
});

test('FR-PRM-53 Ctrl+Enter and Cmd+Return save the brief', async () => {
  setup({ chat: { consent: true } });
  render(<ChatPanel />);
  await waitFor(() => expect(id('prm-chat-brief-toggle')).toBeTruthy());
  fireEvent.click(id('prm-chat-brief-toggle'));
  let saves = 0;
  for (const modifier of [{ ctrlKey: true }, { metaKey: true }]) {
    fireEvent.change(text(), { target: { value: `A crypt ${saves}.` } });
    fireEvent.keyDown(text(), { key: 'Enter', ...modifier });
    saves += 1;
    await waitFor(() => expect(fake.callsOf('prm_brief_put')).toHaveLength(saves));
    await waitFor(() => expect(button('prm-chat-brief-save').disabled).toBe(true));
  }
});

test('FR-PRM-53 expanded: textarea, count, Save and Cancel; the open state is remembered', async () => {
  setup({ chat: { consent: true } });
  render(<ChatPanel />);
  await waitFor(() => expect(id('prm-chat-brief-toggle')).toBeTruthy());
  fireEvent.click(id('prm-chat-brief-toggle'));
  expect(fake.callsOf('prm_chat_settings_put')).toEqual([{ dock: { brief_open: true } }]);
  expect(text().placeholder).toBe(BRIEF_PLACEHOLDER);
  expect(id('prm-chat-brief-count').textContent).toBe('0 / 4000');
  expect(button('prm-chat-brief-save').disabled).toBe(true);

  fireEvent.change(text(), { target: { value: 'A crypt.' } });
  expect(id('prm-chat-brief-count').textContent).toBe('8 / 4000');
  fireEvent.click(id('prm-chat-brief-cancel'));
  expect(text().value).toBe('');
  expect(fake.callsOf('prm_brief_put')).toHaveLength(0);

  fireEvent.change(text(), { target: { value: 'A crypt.' } });
  fireEvent.click(id('prm-chat-brief-save'));
  await waitFor(() =>
    expect(fake.callsOf('prm_brief_put')).toEqual([{ project_id: PID, text: 'A crypt.' }]),
  );
  await waitFor(() => expect(button('prm-chat-brief-save').disabled).toBe(true));

  // Over 4000 characters: counted, and Save is disabled.
  fireEvent.change(text(), { target: { value: 'x'.repeat(4001) } });
  expect(id('prm-chat-brief-count').textContent).toBe('4001 / 4000');
  expect(button('prm-chat-brief-save').disabled).toBe(true);

  fireEvent.click(id('prm-chat-brief-toggle'));
  expect(fake.callsOf('prm_chat_settings_put').at(-1)).toEqual({ dock: { brief_open: false } });
  cleanup();
  fake.uninstall();

  // Remembered: the next panel opens expanded.
  setup({ chat: { consent: true, briefOpen: true } });
  render(<ChatPanel />);
  await waitFor(() => expect(id('prm-chat-brief-text')).toBeTruthy());
});

test('FR-PRM-52 read-only: shown, not editable; locked: refused and the editor keeps the text', async () => {
  setup({ chat: { consent: true, brief: 'Mine.', briefOpen: true } }, {
    ...baseSnapshot(),
    read_only: 'original_changed',
  } as ProjectSnapshot);
  render(<ChatPanel />);
  await waitFor(() => expect(text().value).toBe('Mine.'));
  expect(text().readOnly).toBe(true);
  expect(button('prm-chat-brief-save').disabled).toBe(true);
  expect(screen.getByText(/Read-only project: the brief can.t change/)).toBeTruthy();
  cleanup();
  fake.uninstall();

  setup({ chat: { consent: true, briefOpen: true, briefLocked: true } });
  render(<ChatPanel />);
  await waitFor(() => expect(text()).toBeTruthy());
  fireEvent.change(text(), { target: { value: 'A plan.' } });
  fireEvent.click(id('prm-chat-brief-save'));
  await waitFor(() => expect(id('prm-chat-brief-error').textContent).toContain('locked'));
  expect(text().value).toBe('A plan.');
});

test('FR-PRM-55 a brief proposal: card with Save to brief and Copy, "Saved", Undo', async () => {
  setup({ chat: { consent: true, case: 'brief_proposal', brief: 'Old plan.' } });
  await api.chat.contextPublish(PID, 'rgn', { final_prompt: 'a kitchen' });
  const writeText = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
  render(<ChatPanel />);
  await sendTurn('a dwarven mine');
  await waitFor(() => expect(screen.getAllByTestId('prm-chat-brief-proposal')).toHaveLength(1));
  // It doesn't count toward the prompt cards, and its fence isn't shown again in the text.
  expect(screen.getAllByTestId('prm-chat-proposal')).toHaveLength(1);
  expect(document.querySelectorAll('.prm-chat-code')).toHaveLength(2);
  const card = id('prm-chat-brief-proposal');
  const brief = 'Plan: a dwarven mine\nDone: nothing yet.\nNext: follow the plan.';
  expect(card.querySelector('code')!.textContent).toBe(brief);
  expect(card.getAttribute('data-record-id')).toBeTruthy();
  // Nothing changed the brief without the click.
  expect(id('prm-chat-brief-toggle').textContent).toContain('Old plan.');

  fireEvent.click(id('prm-chat-brief-proposal-copy'));
  await waitFor(() => expect(id('prm-chat-brief-proposal-copy').textContent).toBe('Copied'));
  expect(writeText).toHaveBeenCalledWith(brief);

  fireEvent.click(id('prm-chat-brief-proposal-save'));
  await waitFor(() =>
    expect(within(id('prm-chat-brief-proposal')).getByText(/^Saved \d/)).toBeTruthy(),
  );
  expect(screen.getByText(/^Saved to the brief/)).toBeTruthy();
  expect(fake.callsOf('prm_chat_brief_accept')).toEqual([
    { project_id: PID, proposal_id: card.getAttribute('data-record-id') },
  ]);
  await waitFor(() =>
    expect(id('prm-chat-brief-toggle').textContent).toContain('Plan: a dwarven mine'),
  );

  fireEvent.click(id('prm-chat-brief-undo'));
  await waitFor(() => expect(id('prm-chat-brief-toggle').textContent).toContain('Old plan.'));
  expect(fake.callsOf('prm_brief_put').at(-1)).toEqual({ project_id: PID, text: 'Old plan.' });
  expect(screen.queryByTestId('prm-chat-brief-undo')).toBeNull();
});

test('FR-PRM-55 read-only project: Save to brief is disabled', async () => {
  setup({ chat: { consent: true, case: 'brief_proposal' } }, {
    ...baseSnapshot(),
    read_only: 'original_changed',
  } as ProjectSnapshot);
  await api.chat.contextPublish(PID, 'rgn', {});
  render(<ChatPanel />);
  await sendTurn('plan');
  await waitFor(() => expect(id('prm-chat-brief-proposal')).toBeTruthy());
  expect(button('prm-chat-brief-proposal-save').disabled).toBe(true);
});

test('FR-PRM-55 the reply hides only the fence that became the brief card', () => {
  const reply =
    'Idea.\n```prompt\na\n```\n```brief\n\n```\n```brief\nplan\n```\n```brief\nlater\n```';
  const shown = (card: boolean) =>
    replySegments(reply, 1, card)
      .filter((s) => s.kind === 'code')
      .map((s) => s.text);
  expect(shown(true)).toEqual(['', 'later']);
  expect(shown(false)).toEqual(['', 'plan', 'later']);
});

test('FR-PRM-53 a project switch: the section stays expanded and an unsaved draft is dropped', async () => {
  setup({ chat: { consent: true } });
  render(<ChatPanel />);
  await waitFor(() => expect(id('prm-chat-brief-toggle')).toBeTruthy());
  fireEvent.click(id('prm-chat-brief-toggle'));
  fireEvent.change(text(), { target: { value: 'unsaved idea for A' } });

  // The main window opens project B: the section remounts expanded, without A's draft.
  const other = { ...baseSnapshot(), project_id: '01JPROJECTB000000000000000' };
  const w = window as unknown as { __pfMockHandlers: Record<string, () => unknown> };
  w.__pfMockHandlers.project_get = () => other;
  act(() => fake.emit('prm:chat-context', { project_id: other.project_id, host: null }));
  await waitFor(() =>
    expect(fake.callsOf('prm_brief_get').at(-1)).toEqual({ project_id: other.project_id }),
  );
  await waitFor(() => expect(text().value).toBe(''));
  expect(id('prm-chat-brief-toggle').getAttribute('aria-expanded')).toBe('true');
  expect(button('prm-chat-brief-save').disabled).toBe(true);
  expect(fake.callsOf('prm_brief_put')).toHaveLength(0);
});
