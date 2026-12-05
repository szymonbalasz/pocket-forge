// FR-MCP-22: the status-bar segment `mcp-status-agent`, from `mcp_settings_get`, `mcp:status` and
// `mcp:activity`.
import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, test } from 'vitest';
import { Tooltip } from 'radix-ui';

import type { McpSettings as Settings } from '../../api';
import { installFakeTauri, type FakeTauri } from '../../api/mocks/tauri';
import { AgentStatus, agentStatus, agentTooltip } from './AgentStatus';
import { mcpFeature } from './index';

let fake: FakeTauri;
let state: Settings;
const seg = () => screen.queryByTestId('mcp-status-agent');

beforeEach(() => {
  agentStatus.reset();
  fake = installFakeTauri();
  state = { enabled: true, serving: true, connections: 0, setup_command: 'claude mcp add …' };
  const w = window as unknown as { __pfMockHandlers: Record<string, (i: unknown) => unknown> };
  w.__pfMockHandlers.mcp_settings_get = () => ({ ...state });
});

afterEach(async () => {
  cleanup();
  agentStatus.reset();
  await new Promise((r) => setTimeout(r, 0));
  fake.uninstall();
});

async function mount() {
  render(
    <Tooltip.Provider>
      <AgentStatus />
    </Tooltip.Provider>,
  );
  await waitFor(() => expect(fake.callsOf('mcp_settings_get')).toHaveLength(1));
  await waitFor(() => expect(fake.callsOf('plugin:event|listen').length).toBeGreaterThanOrEqual(2));
}

test('FR-MCP-22 the segment is registered in the status bar', () => {
  expect(mcpFeature.status?.map((s) => s.id)).toEqual(['agent']);
});

test('FR-MCP-22 hidden while off; "Agents on" with no connection; "Agent connected" with one or more', async () => {
  state = { ...state, enabled: false, serving: false };
  await mount();
  expect(seg()).toBeNull();
  act(() => fake.emit('mcp:status', { serving: true, connections: 0 }));
  expect(seg()?.textContent).toBe('Agents on');
  act(() => fake.emit('mcp:status', { serving: true, connections: 2 }));
  expect(seg()?.textContent).toBe('Agent connected');
  expect(seg()?.dataset.state).toBe('connected');
  act(() => fake.emit('mcp:status', { serving: false, connections: 0 }));
  expect(seg()).toBeNull();
});

test('FR-MCP-22 the first read shows the state before any event', async () => {
  state = { ...state, connections: 1 };
  await mount();
  await waitFor(() => expect(seg()?.textContent).toBe('Agent connected'));
});

test('FR-MCP-22 the tooltip shows the connection count and the last tool with its time', async () => {
  await mount();
  await waitFor(() => expect(seg()).not.toBeNull());
  expect(seg()?.dataset.tooltip).toBe('0 connections · no tool called yet');
  const at = new Date(2026, 11, 4, 17, 20, 5).toISOString();
  act(() => fake.emit('mcp:status', { serving: true, connections: 1 }));
  act(() => fake.emit('mcp:activity', { tool: 'app_status', ok: true, at }));
  const tip = seg()!.dataset.tooltip!;
  expect(tip).toMatch(/^1 connection · last tool: app_status at /);
  expect(tip).toContain(new Date(at).toLocaleTimeString());
  act(() => fake.emit('mcp:activity', { tool: 'image_view', ok: false, at }));
  expect(seg()!.dataset.tooltip).toMatch(/last tool: image_view \(error\) at /);
});

test('FR-MCP-22 a tool called on another day shows its date too', () => {
  const t = agentTooltip(
    {
      serving: true,
      connections: 3,
      last: { tool: 'project_list', ok: true, at: '2026-12-01T09:00:00Z' },
    },
    new Date('2026-12-04T12:00:00Z'),
  );
  expect(t).toBe(
    `3 connections · last tool: project_list at ${new Date('2026-12-01T09:00:00Z').toLocaleString()}`,
  );
});
