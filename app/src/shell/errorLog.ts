// FR-UPD-29: errors nothing in the UI handled go to the app's log: uncaught errors, unhandled
// promise rejections, and what React caught in a render (with or without an error boundary). The
// core cuts long text, hides quoted data and caps the session (`diag_ui_error`).
import { ApiError, api, hasCore, type UiError } from '../api';

type Told = Pick<UiError, 'message' | 'stack'>;

/** What may be said about a thrown value (FR-UPD-32): an error's message and stack. */
export function describe(thrown: unknown): Told {
  if (thrown instanceof ApiError) {
    // A provider's own text can repeat the prompt: the code only.
    const inner = (thrown.detail as { provider?: { code?: unknown } } | undefined)?.provider?.code;
    const message = thrown.code === 'provider' ? String(inner ?? 'provider error') : thrown.message;
    return { message: `ApiError ${thrown.code}: ${message}`, ...stackOf(thrown) };
  }
  if (thrown instanceof Error)
    return { message: `${thrown.name}: ${thrown.message}`, ...stackOf(thrown) };
  // Any other value could be the user's own text: its type only.
  return { message: `not an Error (${thrown === null ? 'null' : typeof thrown})` };
}

/** The stack without the message: WebView2 puts it on the first line, WebKit doesn't. */
function stackOf(e: Error): { stack?: string } {
  const stack = e.message ? e.stack?.split(e.message).join('…') : e.stack;
  return stack ? { stack } : {};
}

/** Installs the listeners and returns `createRoot`'s error options. */
export function installErrorLog(target: Window = window) {
  const seen = new Set<string>();
  let stopped = !hasCore();

  const report = (kind: UiError['kind'], told: Told, componentStack?: string) => {
    if (stopped) return;
    // A broken frame can throw the same error many times a second: once is enough.
    const key = JSON.stringify([kind, told.message, told.stack]);
    if (seen.has(key)) return;
    seen.add(key);
    api.diag
      .uiError({ kind, ...told, ...(componentStack ? { component_stack: componentStack } : {}) })
      .then(
        ({ logged }) => {
          stopped = !logged;
        },
        // Dropped: reporting a failed report would go round in circles.
        () => undefined,
      );
  };

  target.addEventListener('error', (e: ErrorEvent) => {
    // The browser's own notice, not a fault: the observer just runs again in the next frame.
    if (!e.error && e.message.startsWith('ResizeObserver loop')) return;
    report('error', e.error ? describe(e.error) : { message: e.message });
  });
  target.addEventListener('unhandledrejection', (e: PromiseRejectionEvent) =>
    report('unhandled_rejection', describe(e.reason)),
  );

  const fromReact = (error: unknown, info: { componentStack?: string | undefined }) => {
    console.error(error);
    report('react', describe(error), info.componentStack);
  };
  return { onCaughtError: fromReact, onUncaughtError: fromReact };
}
