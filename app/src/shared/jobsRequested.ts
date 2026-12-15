// FR-UPD-09: "a job is mid-submit" (`requested`) across features. RGN and GEN report whether one
// of theirs is (a submit under way, or a job the core reports in `requested`); the app-update row
// disables Install & restart while any is. Features never import each other's internals, so they
// meet here.

const sources = new Map<string, boolean>();
const listeners = new Set<() => void>();

/** A feature says whether a job of its is in `requested` now. */
export function reportJobRequested(source: string, requested: boolean): void {
  if ((sources.get(source) ?? false) === requested) return;
  sources.set(source, requested);
  for (const l of listeners) l();
}

/** True while any job in any project is in `requested`. */
export function jobRequested(): boolean {
  for (const on of sources.values()) if (on) return true;
  return false;
}

/** Subscribes to changes. Returns the unsubscribe function. */
export function subscribeJobRequested(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Tests: forget every report. */
export function resetJobRequested(): void {
  sources.clear();
  for (const l of listeners) l();
}
