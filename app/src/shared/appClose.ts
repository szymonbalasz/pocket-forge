// FR-UPD-08: the app's close guard run with a final action other than a quit (Install & restart).
// The shell runs the guards (shell/appClose.ts) and provides the run here; features never import
// the shell, so they meet here.

/** What runs once the guards passed (the project closed, or none was open). */
export type FinalAction = () => Promise<void>;

let provided: ((final: FinalAction) => Promise<void>) | null = null;

/** The shell provides its guard run. Returns the removal. */
export function provideGuardedClose(run: (final: FinalAction) => Promise<void>): () => void {
  provided = run;
  return () => {
    if (provided === run) provided = null;
  };
}

/** Runs the close guards, then `final` (only if they pass and no quit joined the run, which then
 *  ends in an exit instead). Without the shell (a bare test) `final` runs at once. */
export function closeThen(final: FinalAction): Promise<void> {
  return provided ? provided(final) : final();
}
