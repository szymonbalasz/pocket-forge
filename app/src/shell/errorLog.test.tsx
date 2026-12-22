// FR-UPD-29, 32: what the UI reports to the log, on the mocked core.
import { act, Component, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { ApiError } from '../api';
import { installFakeTauri, type FakeTauri } from '../api/mocks/tauri';
import { describe as told, installErrorLog } from './errorLog';

type Handler = (input: unknown) => unknown;

let fake: FakeTauri;
let handlers: Record<string, Handler>;
/** Listeners go on this, not on the test page, so they end with the test. */
let page: EventTarget;

beforeEach(() => {
  fake = installFakeTauri();
  handlers = (window as unknown as { __pfMockHandlers: Record<string, Handler> }).__pfMockHandlers;
  handlers.diag_ui_error = () => ({ logged: true });
  page = new EventTarget();
  vi.spyOn(console, 'error').mockImplementation(() => undefined);
});

afterEach(() => fake.uninstall());

const install = () => installErrorLog(page as Window);
const sent = () => fake.callsOf('diag_ui_error');
const settle = () => new Promise((r) => setTimeout(r, 0));
const uncaught = (error: unknown, message = '') =>
  page.dispatchEvent(Object.assign(new Event('error'), { error, message }));
const rejected = (reason: unknown) =>
  page.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason }));

test('FR-UPD-29 uncaught errors and unhandled rejections are reported, each once', async () => {
  install();
  const boom = new TypeError('boom');
  uncaught(boom);
  uncaught(boom);
  rejected(new Error('late'));
  await settle();
  expect(sent()).toMatchObject([
    { kind: 'error', message: 'TypeError: boom' },
    { kind: 'unhandled_rejection', message: 'Error: late' },
  ]);
  expect(sent()[0]!.stack).toBeTruthy();
});

test('FR-UPD-29 the ResizeObserver notice is not an error', async () => {
  install();
  uncaught(null, 'ResizeObserver loop completed with undelivered notifications.');
  uncaught(null, 'Script error.');
  await settle();
  expect(sent()).toEqual([{ kind: 'error', message: 'Script error.' }]);
});

test('FR-UPD-29 React render errors are reported with and without an error boundary', async () => {
  class Boundary extends Component<{ children: ReactNode }, { failed: boolean }> {
    override state = { failed: false };
    static getDerivedStateFromError = () => ({ failed: true });
    override render() {
      return this.state.failed ? 'failed' : this.props.children;
    }
  }
  const Broken = ({ text }: { text: string }) => {
    throw new Error(text);
  };
  const options = install();
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const caught = createRoot(document.createElement('div'), options);
  await act(async () =>
    caught.render(
      <Boundary>
        <Broken text="caught" />
      </Boundary>,
    ),
  );
  vi.unstubAllGlobals();
  // Outside `act`, which throws an uncaught error itself instead of handing it to the option.
  createRoot(document.createElement('div'), options).render(<Broken text="bare" />);
  await vi.waitFor(() => expect(sent()).toHaveLength(2));
  expect(sent()).toMatchObject([
    { kind: 'react', message: 'Error: caught' },
    { kind: 'react', message: 'Error: bare' },
  ]);
  expect(sent()[0]!.component_stack).toContain('Broken');
  expect(console.error).toHaveBeenCalledTimes(2);
});

test('FR-UPD-29 a failed report causes no other, and the cap stops the reports', async () => {
  const loose = vi.fn();
  process.on('unhandledRejection', loose);
  install();
  handlers.diag_ui_error = () => Promise.reject({ code: 'internal', message: 'no' });
  uncaught(new Error('one'));
  await settle();
  expect(loose).not.toHaveBeenCalled();
  process.off('unhandledRejection', loose);
  handlers.diag_ui_error = () => ({ logged: false });
  uncaught(new Error('two'));
  await settle();
  uncaught(new Error('three'));
  await settle();
  expect(sent().map((e) => e.message)).toEqual(['Error: one', 'Error: two']);
});

test('FR-UPD-32 a provider’s own text and values that aren’t errors stay out', () => {
  const failure = new ApiError({
    code: 'provider',
    message: 'provider failure: refused: a mossy floor',
    detail: { provider: { code: 'provider_failure', hint: 'refused: a mossy floor' } },
  });
  // WebView2's stack starts with the message.
  failure.stack = `ApiError: ${failure.message}\n    at x (index.js:1:2)`;
  expect(told(failure)).toEqual({
    message: 'ApiError provider: provider_failure',
    stack: 'ApiError: …\n    at x (index.js:1:2)',
  });
  expect(told(new ApiError({ code: 'locked', message: 'the file is locked' })).message).toBe(
    'ApiError locked: The file is locked',
  );
  expect(told('a mossy floor')).toEqual({ message: 'not an Error (string)' });
  expect(told(null)).toEqual({ message: 'not an Error (null)' });
  expect(told({ text: 'a mossy floor' })).toEqual({ message: 'not an Error (object)' });
});
