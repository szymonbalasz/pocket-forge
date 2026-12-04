// One window dialog at a time (FR-MCP-25, FR-RGN-49, FR-PRJ-62): an agent's request (the Agent
// job confirm, a show request with its guard questions) waits while any other dialog is open or
// another request holds the window. Dialogs are found in the document (Radix dialogs and alert
// dialogs, rendered in portals under `body`); a request that asks its questions as banners
// (PRJ's "Close anyway?", EXP's "Cancel the export and close?") holds the window by name instead.

/** Window requests holding the window (or waiting for it), by name. */
const holds = new Set<string>();
const holdListeners = new Set<() => void>();

/** A window dialog is open (`exceptAgent`: not counting the Agent job dialog itself). Popovers
 *  also carry `role="dialog"` but don't count. */
export function dialogOpen(doc: Document = document, exceptAgent = false): boolean {
  const sel = exceptAgent
    ? '[role="dialog"]:not([data-agent-confirm]), [role="alertdialog"]'
    : '[role="dialog"], [role="alertdialog"]';
  return Array.from(doc.querySelectorAll(sel)).some(
    (el) => !el.closest('[data-radix-popper-content-wrapper]'),
  );
}

/** Marks the request `name` as holding the window (or no longer). */
export function holdWindow(name: string, held: boolean): void {
  if (holds.has(name) === held) return;
  if (held) holds.add(name);
  else holds.delete(name);
  for (const l of holdListeners) l();
}

/** Another request than `self` holds the window. */
export function windowHeld(self: string): boolean {
  return [...holds].some((h) => h !== self);
}

/** Calls `onChange` whenever a dialog may have opened or closed, or a hold changed. */
export function subscribeDialogs(onChange: () => void): () => void {
  holdListeners.add(onChange);
  const mo = typeof MutationObserver === 'undefined' ? null : new MutationObserver(onChange);
  if (typeof document !== 'undefined')
    mo?.observe(document.body, { childList: true, subtree: true });
  return () => {
    holdListeners.delete(onChange);
    mo?.disconnect();
  };
}

/** Tests: forget every hold. */
export function resetDialogHolds(): void {
  holds.clear();
}
