// Settings → Agent connections (mcp-endpoint §7, FR-MCP-02, 06, 08) on the mocked core.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

import type { McpSettings as Settings } from '../../api';
import { installFakeTauri, type FakeTauri } from '../../api/mocks/tauri';
import { settingsSections } from '../../shared/settings';
import { statusLine } from './logic';
import { McpSettings } from './McpSettings';
import './index';

const COMMAND =
  'claude mcp add forge-dev --scope user -e PF_DATA_DIR=<worktree>/.pf-dev/data -- "<worktree>/.pf-dev/mcp-bridge/pocket-forge.exe" --mcp-stdio';

let fake: FakeTauri;
let state: Settings;

beforeEach(() => {
  fake = installFakeTauri();
  state = { enabled: false, serving: false, connections: 0, setup_command: COMMAND };
  const w = window as unknown as { __pfMockHandlers: Record<string, (i: unknown) => unknown> };
  w.__pfMockHandlers.mcp_settings_get = () => ({ ...state });
  w.__pfMockHandlers.mcp_settings_set = (input) => {
    const on = (input as { enabled: boolean }).enabled;
    state = { ...state, enabled: on, serving: on };
    return { ...state };
  };
});

afterEach(() => {
  cleanup();
  fake.uninstall();
});

const status = () => screen.getByTestId('mcp-settings-status').textContent;

describe('Agent connections', () => {
  test('FR-MCP-02 the section is registered, off by default, and the toggle switches it', async () => {
    expect(settingsSections().find((s) => s.id === 'mcp-agents')?.title).toBe('Agent connections');
    render(<McpSettings />);
    await waitFor(() => expect(status()).toBe('Off'));
    const toggle = screen.getByTestId('mcp-settings-toggle') as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    fireEvent.click(toggle);
    await waitFor(() => expect(status()).toBe('On, no agent'));
    expect(fake.callsOf('mcp_settings_set')).toEqual([{ enabled: true }]);
    // R119: mcp:status keeps the line current.
    act(() => fake.emit('mcp:status', { serving: true, connections: 2 }));
    expect(status()).toBe('2 connected');
    fireEvent.click(toggle);
    await waitFor(() => expect(status()).toBe('Off'));
    expect(fake.callsOf('mcp_settings_set').at(-1)).toEqual({ enabled: false });
  });

  test('FR-MCP-08 the setup command shows with a Copy button', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(<McpSettings />);
    await waitFor(() =>
      expect(screen.getByTestId('mcp-settings-command').textContent).toBe(COMMAND),
    );
    fireEvent.click(screen.getByTestId('mcp-settings-copy'));
    await waitFor(() => expect(screen.getByTestId('mcp-settings-copy').textContent).toBe('Copied'));
    expect(writeText).toHaveBeenCalledWith(COMMAND);
  });

  test('FR-MCP-06 the status line names another window and a failed start', () => {
    const on = { enabled: true, serving: false, connections: 0, setup_command: '' };
    expect(statusLine({ ...on, reason: 'other_instance' })).toBe(
      'Another Pocket Forge window serves agents',
    );
    expect(statusLine({ ...on, reason: 'start_failed', detail: 'port in use' })).toBe(
      "Couldn't start (port in use)",
    );
    expect(statusLine({ ...on, serving: true, connections: 1 })).toBe('1 connected');
    expect(statusLine({ ...on, enabled: false })).toBe('Off');
  });
});
