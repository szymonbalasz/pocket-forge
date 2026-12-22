// Settings → App: Copy diagnostics and Open log folder (FR-UPD-30, 31), on the mocked core.
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { installFakeTauri, type FakeTauri } from '../../api/mocks/tauri';
import { updateStore } from './store';
import { UpdateSettings } from './UpdateSettings';

type Handler = (input: unknown) => unknown;

let fake: FakeTauri;
let handlers: Record<string, Handler>;
let clipboard: { writeText: ReturnType<typeof vi.fn>; write: ReturnType<typeof vi.fn> };

const TEXT = 'Pocket Forge diagnostics\nVersion: 0.1.4 (abc1234)\n';

beforeEach(() => {
  fake = installFakeTauri();
  handlers = (window as unknown as { __pfMockHandlers: Record<string, Handler> }).__pfMockHandlers;
  handlers.app_info = () => ({ version: '0.1.0', commit: null, updates: false, warnings: [] });
  handlers.diag_report = () => ({ text: TEXT });
  handlers.diag_open_logs = () => ({});
  clipboard = { writeText: vi.fn(async () => undefined), write: vi.fn(async () => undefined) };
  Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true });
  updateStore.reset();
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  updateStore.reset();
  fake.uninstall();
});

const copy = () => screen.getByTestId('upd-diag-copy');

test('FR-UPD-30 Copy diagnostics puts the text on the clipboard, also in a build without updates', async () => {
  render(<UpdateSettings />);
  expect(copy().textContent).toBe('Copy diagnostics');
  expect(screen.getByTestId('upd-diag-hint').textContent).toBe(
    'The last 200 log lines, without prompts, chat or keys. Project and file names are included.',
  );
  fireEvent.click(copy());
  await waitFor(() => expect(copy().textContent).toBe('Copied'));
  expect(clipboard.writeText).toHaveBeenCalledWith(TEXT);
  expect(screen.queryByTestId('upd-diag-error')).toBeNull();
  // The version row itself stays without buttons (FR-UPD-03).
  expect(screen.getByTestId('upd-row').querySelectorAll('button')).toHaveLength(0);
});

test('FR-UPD-30 the clipboard gets the text during the click, before the core has answered', async () => {
  const items: Record<string, Promise<Blob>>[] = [];
  vi.stubGlobal(
    'ClipboardItem',
    class {
      constructor(data: Record<string, Promise<Blob>>) {
        items.push(data);
      }
    },
  );
  let answer!: (v: unknown) => void;
  handlers.diag_report = () => new Promise((r) => (answer = r));
  render(<UpdateSettings />);
  fireEvent.click(copy());
  expect(clipboard.write).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(answer).toBeDefined());
  answer({ text: TEXT });
  const blob = await items[0]!['text/plain']!;
  expect(blob.size).toBe(TEXT.length);
  await waitFor(() => expect(copy().textContent).toBe('Copied'));
  expect(clipboard.writeText).not.toHaveBeenCalled();
});

test('FR-UPD-30 a webview that takes no promise gets the text itself', async () => {
  vi.stubGlobal('ClipboardItem', class {});
  clipboard.write.mockRejectedValue(new Error('NotAllowedError'));
  render(<UpdateSettings />);
  fireEvent.click(copy());
  await waitFor(() => expect(clipboard.writeText).toHaveBeenCalledWith(TEXT));
});

test('FR-UPD-30 a failed copy shows the error; the next good one clears it', async () => {
  clipboard.writeText.mockRejectedValueOnce(new Error('no clipboard'));
  render(<UpdateSettings />);
  fireEvent.click(copy());
  await waitFor(() =>
    expect(screen.getByTestId('upd-diag-error').textContent).toBe('Couldn’t copy: no clipboard'),
  );
  expect(copy().textContent).toBe('Copy diagnostics');
  fireEvent.click(copy());
  await waitFor(() => expect(copy().textContent).toBe('Copied'));
  expect(screen.queryByTestId('upd-diag-error')).toBeNull();
});

test('FR-UPD-31 Open log folder sends no path; a failure shows', async () => {
  render(<UpdateSettings />);
  const open = screen.getByTestId('upd-diag-open');
  expect(open.textContent).toBe('Open log folder');
  fireEvent.click(open);
  await waitFor(() => expect(fake.callsOf('diag_open_logs')).toEqual([{}]));
  expect(screen.queryByTestId('upd-diag-error')).toBeNull();
  handlers.diag_open_logs = () => Promise.reject({ code: 'io', message: 'the log folder: denied' });
  fireEvent.click(open);
  await waitFor(() =>
    expect(screen.getByTestId('upd-diag-error').textContent).toBe(
      'Couldn’t open the log folder: The log folder: denied',
    ),
  );
});
