// App updates (app-updates §7, §13): the Settings row's state machine, the launch check, the
// status segment and the progress modal, on the mocked core. The guard run itself is tested in
// shell/appClose.test.ts.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import { installFakeTauri, type FakeTauri } from '../../api/mocks/tauri';
import { reportJobRequested, resetJobRequested } from '../../shared/jobsRequested';
import { onSettingsRequested, settingsSections } from '../../shared/settings';
import { LAUNCH_CHECK_MS, progressText, updateStore, versionLabel } from './store';
import { UpdateSettings, WAIT_FOR_SUBMIT } from './UpdateSettings';
import { UpdateStatus } from './UpdateStatus';
import { appUpdateFeature } from './index';

type Handler = (input: unknown) => unknown;

let fake: FakeTauri;
let handlers: Record<string, Handler>;

const AVAILABLE = { status: 'available', current: '0.1.4', version: '0.1.5', notes: 'abc1234 x' };
const fail =
  (code: string, message = code) =>
  () =>
    Promise.reject({ code, message });

function setup(info: { updates: boolean; commit?: string | null; version?: string }): void {
  handlers.app_info = () => ({
    version: info.version ?? '0.1.4',
    commit: info.commit === undefined ? 'abc1234' : info.commit,
    updates: info.updates,
    provider_mode: 'fake',
    data_dir: 'C:/pf-test/data',
    library_overridden: true,
    warnings: [],
  });
}

const row = () => screen.getByTestId('upd-row');
const phase = () => row().getAttribute('data-phase');

beforeEach(() => {
  fake = installFakeTauri();
  handlers = (window as unknown as { __pfMockHandlers: Record<string, Handler> }).__pfMockHandlers;
  updateStore.reset();
  resetJobRequested();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  updateStore.reset();
  resetJobRequested();
  fake.uninstall();
});

describe('Settings → App', () => {
  test('FR-UPD-03 the section shows the version and commit', async () => {
    expect(settingsSections().find((s) => s.id === 'upd-app')?.title).toBe('App');
    expect(appUpdateFeature.prefix).toBe('upd');
    setup({ updates: true });
    render(<UpdateSettings />);
    await waitFor(() =>
      expect(screen.getByTestId('upd-row-version').textContent).toBe('Version 0.1.4 (abc1234)'),
    );
  });

  test('FR-UPD-03 OQ-UPD-04 a local build (no commit, updates off) shows the version only', async () => {
    setup({ updates: false, commit: null, version: '0.1.0' });
    render(<UpdateSettings />);
    await waitFor(() =>
      expect(screen.getByTestId('upd-row-version').textContent).toBe('Version 0.1.0 (local build)'),
    );
    expect(phase()).toBe('off');
    expect(screen.queryByTestId('upd-row-check')).toBeNull();
    expect(row().querySelectorAll('button')).toHaveLength(0);
    expect(versionLabel(null)).toBe('Version …');
  });

  test('FR-UPD-04 the row: idle → checking → up to date → Check again → available', async () => {
    setup({ updates: true });
    let answer!: (v: unknown) => void;
    handlers.app_update_check = () => new Promise((r) => (answer = r));
    render(<UpdateSettings />);
    await waitFor(() => expect(phase()).toBe('idle'));
    fireEvent.click(screen.getByTestId('upd-row-check'));
    await waitFor(() =>
      expect(screen.getByTestId('upd-row-checking').textContent).toBe('Checking…'),
    );
    await act(async () => answer({ status: 'up_to_date', current: '0.1.4' }));
    expect(screen.getByTestId('upd-row-up-to-date').textContent).toBe('Up to date');
    expect(screen.getByTestId('upd-row-check').textContent).toBe('Check again');
    handlers.app_update_check = () => AVAILABLE;
    fireEvent.click(screen.getByTestId('upd-row-check'));
    await waitFor(() =>
      expect(screen.getByTestId('upd-row-available').textContent).toBe(
        'Update available 0.1.4 → 0.1.5',
      ),
    );
    expect(screen.getByTestId('upd-row-install').textContent).toBe('Install & restart');
    expect(screen.getByTestId('upd-row-hint').textContent).toBe(
      'Running jobs pause and resume when you open their project again.',
    );
  });

  test('FR-UPD-06 each error shows in the row with Retry, which checks again', async () => {
    setup({ updates: true });
    const cases: [string, RegExp][] = [
      ['offline', /Can’t reach the update server/],
      ['no_release', /^No update found on GitHub right now\. Try again later\.$/],
      ['bad_release', /isn’t valid/],
    ];
    render(<UpdateSettings />);
    await waitFor(() => expect(phase()).toBe('idle'));
    for (const [code, text] of cases) {
      handlers.app_update_check = fail(code);
      fireEvent.click(screen.queryByTestId('upd-row-retry') ?? screen.getByTestId('upd-row-check'));
      await waitFor(() => expect(screen.getByTestId('upd-row-error').dataset.code).toBe(code));
      expect(screen.getByTestId('upd-row-error').textContent).toMatch(text);
    }
    handlers.app_update_check = () => ({ status: 'up_to_date', current: '0.1.4' });
    fireEvent.click(screen.getByTestId('upd-row-retry'));
    await waitFor(() => expect(phase()).toBe('up_to_date'));
  });

  test('FR-UPD-09 Install & restart is disabled while a job is requested', async () => {
    setup({ updates: true });
    handlers.app_update_check = () => AVAILABLE;
    render(<UpdateSettings />);
    await waitFor(() => expect(phase()).toBe('idle'));
    fireEvent.click(screen.getByTestId('upd-row-check'));
    const install = await screen.findByTestId('upd-row-install');
    expect((install as HTMLButtonElement).disabled).toBe(false);
    act(() => reportJobRequested('rgn', true));
    expect((install as HTMLButtonElement).disabled).toBe(true);
    expect(install.getAttribute('title')).toBe(WAIT_FOR_SUBMIT);
    act(() => reportJobRequested('gen', true));
    act(() => reportJobRequested('rgn', false));
    // GEN still submits.
    expect((install as HTMLButtonElement).disabled).toBe(true);
    act(() => reportJobRequested('gen', false));
    expect((install as HTMLButtonElement).disabled).toBe(false);
    expect(install.getAttribute('title')).toBeNull();
  });

  test('FR-UPD-07 Install shows the progress modal; an install error comes back with Retry', async () => {
    setup({ updates: true });
    handlers.app_update_check = () => AVAILABLE;
    let reject!: (e: unknown) => void;
    handlers.app_update_install = () => new Promise((_, rj) => (reject = rj));
    render(
      <>
        <UpdateSettings />
        <UpdateStatus />
      </>,
    );
    await waitFor(() => expect(phase()).toBe('idle'));
    fireEvent.click(screen.getByTestId('upd-row-check'));
    fireEvent.click(await screen.findByTestId('upd-row-install'));
    await waitFor(() =>
      expect(screen.getByTestId('upd-progress-text').textContent).toBe('Updating to 0.1.5…'),
    );
    expect(screen.queryByRole('button', { name: /cancel/i })).toBeNull();
    act(() => fake.emit('app:update-progress', { downloaded: 450, total: 1000 }));
    expect(screen.getByTestId('upd-progress-text').textContent).toBe('Updating to 0.1.5… 45 %');
    await act(async () => reject({ code: 'bad_signature', message: 'x' }));
    expect(screen.queryByTestId('upd-progress')).toBeNull();
    expect(screen.getByTestId('upd-row-error').dataset.code).toBe('bad_signature');
    // Retry installs again (through the guards).
    handlers.app_update_install = fail('install_failed', 'The previous app is in /tmp/x.');
    fireEvent.click(screen.getByTestId('upd-row-retry'));
    await waitFor(() =>
      expect(screen.getByTestId('upd-row-error').textContent).toBe(
        'The previous app is in /tmp/x.',
      ),
    );
    expect(fake.callsOf('app_update_install')).toHaveLength(2);
  });

  test('FR-UPD-07 the progress text', () => {
    const s = { ...updateStore.get(), found: { ...AVAILABLE, status: 'available' as const } };
    expect(progressText({ ...s, progress: null })).toBe('Updating to 0.1.5…');
    expect(progressText({ ...s, progress: { downloaded: 5, total: null } })).toBe(
      'Updating to 0.1.5…',
    );
    expect(progressText({ ...s, progress: { downloaded: 999, total: 1000 } })).toBe(
      'Updating to 0.1.5… 99 %',
    );
  });
});

describe('launch check', () => {
  test('FR-UPD-05 one silent check 10 s after start; an update shows the status segment', async () => {
    vi.useFakeTimers();
    setup({ updates: true });
    handlers.app_update_check = () => AVAILABLE;
    let opened = 0;
    const off = onSettingsRequested(() => opened++);
    render(<UpdateStatus />);
    await act(async () => vi.advanceTimersByTimeAsync(LAUNCH_CHECK_MS - 100));
    expect(fake.callsOf('app_update_check')).toHaveLength(0);
    expect(screen.queryByTestId('upd-status-available')).toBeNull();
    await act(async () => vi.advanceTimersByTimeAsync(200));
    expect(fake.callsOf('app_update_check')).toHaveLength(1);
    const seg = screen.getByTestId('upd-status-available');
    expect(seg.textContent).toBe('Update available');
    expect(fake.callsOf('app_update_install')).toHaveLength(0);
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(seg);
    expect(opened).toBe(1);
    off();
    await act(async () => vi.advanceTimersByTimeAsync(60_000));
    expect(fake.callsOf('app_update_check')).toHaveLength(1);
  });

  test('FR-UPD-05 a failing launch check stays silent: only the row shows it', async () => {
    vi.useFakeTimers();
    setup({ updates: true });
    handlers.app_update_check = fail('offline');
    render(<UpdateStatus />);
    await act(async () => vi.advanceTimersByTimeAsync(LAUNCH_CHECK_MS + 10));
    expect(fake.callsOf('app_update_check')).toHaveLength(1);
    expect(screen.queryByTestId('upd-status-available')).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
    vi.useRealTimers();
    render(<UpdateSettings />);
    expect(screen.getByTestId('upd-row-error').dataset.code).toBe('offline');
  });

  test('FR-UPD-02 a build without updates never checks', async () => {
    vi.useFakeTimers();
    setup({ updates: false });
    render(<UpdateStatus />);
    await act(async () => vi.advanceTimersByTimeAsync(LAUNCH_CHECK_MS * 3));
    expect(fake.callsOf('app_update_check')).toHaveLength(0);
  });
});
