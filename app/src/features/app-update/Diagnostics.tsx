// Settings → App, below the update row, in every build: Copy diagnostics and Open log folder
// (FR-UPD-30, 31). The core makes the text and opens the folder.
import { useState } from 'react';

import { api } from '../../api';

/** Writes text that is still on its way. WebKit lets a page write to the clipboard only during
 *  the click, so the clipboard gets the promise and waits for it. */
export async function copyWhenReady(text: Promise<string>): Promise<void> {
  if (typeof ClipboardItem !== 'undefined') {
    const blob = text.then((t) => new Blob([t], { type: 'text/plain' }));
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob })]);
      return;
    } catch {
      // The text itself failed (thrown again below), or this webview takes no promise.
    }
  }
  await navigator.clipboard.writeText(await text);
}

export function Diagnostics() {
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = (what: string, action: Promise<unknown>, done: boolean) =>
    void action.then(
      () => {
        setCopied(done);
        setError(null);
      },
      (e: { message?: string } | undefined) => {
        setCopied(false);
        setError(`${what}: ${e?.message ?? String(e)}`);
      },
    );

  return (
    <div className="upd-diag" data-testid="upd-diag">
      <div className="prv-actions">
        <button
          type="button"
          data-testid="upd-diag-copy"
          onClick={() =>
            run('Couldn’t copy', copyWhenReady(api.diag.report().then((r) => r.text)), true)
          }
        >
          {copied ? 'Copied' : 'Copy diagnostics'}
        </button>
        <button
          type="button"
          data-testid="upd-diag-open"
          onClick={() => run('Couldn’t open the log folder', api.diag.openLogs(), false)}
        >
          Open log folder
        </button>
      </div>
      <p className="prv-meta small" data-testid="upd-diag-hint">
        The last 200 log lines, without prompts, chat or keys. Project and file names are included.
      </p>
      {error && (
        <p className="error small" role="alert" data-testid="upd-diag-error">
          {error}
        </p>
      )}
    </div>
  );
}
