/** Stale-answer guard: the last request of each kind wins. Take a token when asking; an answer
 *  whose token is no longer current is dropped. */
export interface Latest {
  next(kind: string): number;
  isCurrent(kind: string, token: number): boolean;
  /** Drops every answer still under way (the project was let go). */
  dropAll(): void;
}

export function createLatest(): Latest {
  const tokens: Record<string, number> = {};
  const next = (k: string) => (tokens[k] = (tokens[k] ?? 0) + 1);
  return {
    next,
    isCurrent: (k, t) => tokens[k] === t,
    dropAll: () => {
      for (const k of Object.keys(tokens)) next(k);
    },
  };
}
