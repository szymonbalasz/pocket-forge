// App updates (app-updates spec §7): the Settings row's state machine, the launch check and
// Install & restart. No domain logic: the two Tauri commands do the work (FR-UPD-04, 07), and the
// close guards run first through shared/appClose.ts (FR-UPD-08).
import { useSyncExternalStore } from 'react';

import {
  ApiError,
  api,
  appUpdateCheck,
  appUpdateInstall,
  onEvent,
  type AppInfo,
  type UpdateCheck,
} from '../../api';
import { closeThen } from '../../shared/appClose';
import { requestSettings, requestSettingsClose } from '../../shared/settings';

/** FR-UPD-05: the one silent check runs this long after the window is ready. */
export const LAUNCH_CHECK_MS = 10_000;

/** §7 row states. `off`: this build doesn't update (the version only). */
export type Phase = 'off' | 'idle' | 'checking' | 'up_to_date' | 'available' | 'updating' | 'error';

export interface UpdError {
  code: string;
  message: string;
  /** What Retry does again. */
  from: 'check' | 'install';
}

export interface UpdState {
  /** `app_info` (version, commit, updates); null until read. */
  info: Pick<AppInfo, 'version' | 'commit' | 'updates'> | null;
  phase: Phase;
  /** The update found (`available`, and while `updating`). */
  found: Extract<UpdateCheck, { status: 'available' }> | null;
  error: UpdError | null;
  /** `app:update-progress` while updating. */
  progress: { downloaded: number; total: number | null } | null;
}

const initial: UpdState = { info: null, phase: 'off', found: null, error: null, progress: null };

let state: UpdState = initial;
const listeners = new Set<() => void>();
let started = false;
let launchTimer: ReturnType<typeof setTimeout> | null = null;
let offProgress: (() => void) | null = null;

function set(patch: Partial<UpdState>): void {
  state = { ...state, ...patch };
  for (const l of listeners) l();
}

/** FR-UPD-03 (OQ-UPD-04): "Version 0.1.N (abc1234)", or "(local build)" with no commit. */
export function versionLabel(info: UpdState['info']): string {
  if (!info) return 'Version …';
  return `Version ${info.version} (${info.commit ?? 'local build'})`;
}

/** FR-UPD-06: the row's text for an error code. */
export function errorText(e: { code: string; message: string }): string {
  switch (e.code) {
    case 'offline':
      return 'Can’t reach the update server. Check the connection and try again.';
    case 'no_release':
      return 'No update found on GitHub right now. Try again later.';
    case 'bad_release':
      return 'The update information isn’t valid. Nothing was installed.';
    case 'bad_signature':
      return 'The update’s signature doesn’t match. Nothing was installed.';
    case 'not_available':
      return 'No update was found yet. Check for updates first.';
    case 'disabled':
      return 'This build doesn’t update itself.';
    default:
      return e.message || 'The update didn’t install. The app is unchanged.';
  }
}

const toError = (e: unknown, from: UpdError['from']): UpdError =>
  e instanceof ApiError
    ? { code: e.code, message: e.message, from }
    : { code: 'install_failed', message: String(e), from };

/** FR-UPD-04: checks once. `silent` (the launch check, FR-UPD-05): never interrupts an update
 *  in progress; a failure shows only in the row. */
/** Read fresh after an await (an install may have started meanwhile). */
const updating = (): boolean => state.phase === 'updating';

async function check(silent = false): Promise<void> {
  if (!state.info?.updates || updating()) return;
  if (!silent || state.phase === 'idle') set({ phase: 'checking', error: null });
  try {
    const r = await appUpdateCheck();
    if (updating()) return;
    if (r.status === 'available') set({ phase: 'available', found: r, error: null });
    else set({ phase: 'up_to_date', found: null, error: null });
  } catch (e) {
    if (updating()) return;
    set({ phase: 'error', found: null, error: toError(e, 'check') });
  }
}

/** FR-UPD-07: what runs once the close guards passed: the modal, then the install (the app
 *  restarts on success; an error comes back to the row with Retry). */
async function installNow(): Promise<void> {
  set({ phase: 'updating', progress: null, error: null });
  try {
    await appUpdateInstall();
  } catch (e) {
    set({ phase: 'error', progress: null, error: toError(e, 'install') });
    // FR-UPD-06: the error shows in the row, so Settings opens again.
    requestSettings();
  }
}

/** Install & restart: Settings closes, so a guard's question (unsaved, the export) is in view;
 *  then the guards, and the install only if they pass. */
function guardedInstall(): Promise<void> {
  requestSettingsClose();
  return closeThen(installNow);
}

export const updateStore = {
  get: (): UpdState => state,
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => listeners.delete(l);
  },

  /** Reads `app_info` once; schedules the launch check when this build updates (idempotent). */
  start(): void {
    if (started) return;
    started = true;
    void api.appInfo().then(
      (info) => {
        const updates = info.updates === true;
        set({
          info: { version: info.version, commit: info.commit ?? null, updates },
          phase: updates ? 'idle' : 'off',
        });
        if (!updates) return;
        launchTimer = setTimeout(() => {
          launchTimer = null;
          void check(true);
        }, LAUNCH_CHECK_MS);
      },
      () => undefined,
    );
    void onEvent('app:update-progress', (p) => {
      if (state.phase === 'updating') set({ progress: p });
    }).then(
      (off) => {
        if (started) offProgress = off;
        else off();
      },
      () => undefined,
    );
  },

  /** Check for updates / Check again (FR-UPD-04). */
  check: (): Promise<void> => check(false),

  /** Install & restart (FR-UPD-07): the close guards first; the install only if they pass. */
  install(): Promise<void> {
    if (state.phase !== 'available') return Promise.resolve();
    return guardedInstall();
  },

  /** Retry after an error: a failed install installs again (the guards first), anything else
   *  checks again. */
  retry(): Promise<void> {
    const e = state.error;
    if (e?.from === 'install' && e.code !== 'not_available' && state.found) return guardedInstall();
    return check(false);
  },

  /** Tests: forget everything. */
  reset(): void {
    if (launchTimer) clearTimeout(launchTimer);
    launchTimer = null;
    offProgress?.();
    offProgress = null;
    started = false;
    state = initial;
    for (const l of listeners) l();
  },
};

export function useUpdateState(): UpdState {
  return useSyncExternalStore(updateStore.subscribe, updateStore.get, updateStore.get);
}

/** FR-UPD-07: "Updating to 0.1.M… 45 %" (no % before the size is known). */
export function progressText(s: UpdState): string {
  const to = s.found ? ` to ${s.found.version}` : '';
  const p = s.progress;
  if (!p || !p.total) return `Updating${to}…`;
  const pct = Math.min(100, Math.floor((p.downloaded / p.total) * 100));
  return `Updating${to}… ${pct} %`;
}
