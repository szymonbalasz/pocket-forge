// The presets (FR-PRE-01..04), shared by the preset row, the save dialog and the new-project
// dialog: loaded once with `pre_list`, replaced by each `pre:changed` (a save or a delete).
import { useEffect, useSyncExternalStore } from 'react';

import {
  api,
  hasCore,
  onEvent,
  type Preset,
  type PresetKind,
  type PresetList,
  type PresetValues,
} from '../../api';

export interface PresetsState {
  list: PresetList | null;
  error: { code: string; message: string } | null;
}

let state: PresetsState = { list: null, error: null };
const listeners = new Set<() => void>();
let loading: Promise<void> | null = null;
let watching = false;

function set(next: PresetsState): void {
  state = next;
  for (const l of listeners) l();
}

/** Loads the list (once; after a failure the next call asks again). Never rejects. */
export function loadPresets(): Promise<void> {
  if (!hasCore()) return Promise.resolve();
  if (!watching) {
    watching = true;
    onEvent('pre:changed', (list) => set({ list, error: null })).catch(() => undefined);
  }
  loading ??= api.presets.list().then(
    (list) => set({ list, error: null }),
    (e: { code?: string; message?: string }) => {
      loading = null;
      set({ ...state, error: { code: e.code ?? 'error', message: e.message ?? String(e) } });
    },
  );
  return loading;
}

export const presets = {
  get: (): PresetsState => state,
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => listeners.delete(l);
  },
  /** The preset, or null when it was deleted (or the list isn't loaded). */
  find: (id: string): Preset | null => state.list?.presets.find((p) => p.id === id) ?? null,

  save: (input: { id?: string; kind: PresetKind; name: string; values: PresetValues }) =>
    api.presets.save(input),
  remove: (id: string) => api.presets.delete(id),

  /** FR-PRE-15: what the next new project of this kind starts with. The project is made already,
   *  so a failed write only costs the preselection. `pre_set_last` emits nothing. */
  async setLast(kind: PresetKind, presetId: string | null): Promise<void> {
    try {
      await api.presets.setLast(kind, presetId);
    } catch {
      return;
    }
    const { list } = state;
    if (list)
      set({ ...state, list: { ...list, last: { ...list.last, [kind]: presetId ?? 'none' } } });
  },

  /** Test seam: forget the loaded list and the event subscription. */
  reset(): void {
    state = { list: null, error: null };
    loading = null;
    watching = false;
  },
};

/** The presets; loads them on first use. */
export function usePresets(): PresetsState {
  useEffect(() => {
    void loadPresets();
  }, []);
  return useSyncExternalStore(presets.subscribe, presets.get, presets.get);
}
