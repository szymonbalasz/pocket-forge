// FR-MCP-22 (OQ-MCP-12): the status-bar segment `mcp-status-agent`. Hidden while Agent
// connections are off (or not serving); "Agents on" with no connection; "Agent connected" while
// one or more connections are open. Its tooltip shows the connection count and the last tool with
// its time, from `mcp:status` and `mcp:activity` (the first read is `mcp_settings_get`).
import { useEffect, useSyncExternalStore } from 'react';
import { Tooltip } from 'radix-ui';

import { api, onEvent } from '../../api';

export interface AgentStatusState {
  serving: boolean;
  connections: number;
  last: { tool: string; ok: boolean; at: string } | null;
}

let state: AgentStatusState = { serving: false, connections: 0, last: null };
const listeners = new Set<() => void>();
let stop: (() => void) | null = null;

function set(patch: Partial<AgentStatusState>): void {
  state = { ...state, ...patch };
  for (const l of listeners) l();
}

export const agentStatus = {
  get: (): AgentStatusState => state,
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => listeners.delete(l);
  },
  /** Reads the state once and follows the events (idempotent; for the window's lifetime). */
  start(): void {
    if (stop) return;
    let seen = false;
    const subs = [
      onEvent('mcp:status', (p) => {
        seen = true;
        set({ serving: p.serving, connections: p.connections });
      }),
      onEvent('mcp:activity', (p) => set({ last: p })),
    ].map((p) => p.catch(() => () => undefined));
    void api.mcp.settingsGet().then(
      // An event that came first is newer than this read.
      (s) => {
        if (!seen) set({ serving: s.enabled && s.serving, connections: s.connections });
      },
      () => undefined,
    );
    stop = () => {
      for (const s of subs) void s.then((u) => u());
    };
  },
  /** Tests: stop following and forget. */
  reset(): void {
    stop?.();
    stop = null;
    state = { serving: false, connections: 0, last: null };
    for (const l of listeners) l();
  },
};

/** The segment's text; null while off (hidden). */
export function agentLabel(s: AgentStatusState): string | null {
  if (!s.serving) return null;
  return s.connections > 0 ? 'Agent connected' : 'Agents on';
}

/** The tooltip: the connection count and the last tool with its time. */
export function agentTooltip(s: AgentStatusState, now: Date = new Date()): string {
  const n = `${s.connections} ${s.connections === 1 ? 'connection' : 'connections'}`;
  if (!s.last) return `${n} · no tool called yet`;
  const at = new Date(s.last.at);
  const time = Number.isNaN(at.getTime())
    ? s.last.at
    : at.toDateString() === now.toDateString()
      ? at.toLocaleTimeString()
      : at.toLocaleString();
  return `${n} · last tool: ${s.last.tool}${s.last.ok ? '' : ' (error)'} at ${time}`;
}

export function AgentStatus() {
  useEffect(() => agentStatus.start(), []);
  const s = useSyncExternalStore(agentStatus.subscribe, agentStatus.get, agentStatus.get);
  const label = agentLabel(s);
  if (!label) return null;
  const tip = agentTooltip(s);
  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>
        <span
          className="mcp-status-agent small"
          data-testid="mcp-status-agent"
          data-state={s.connections > 0 ? 'connected' : 'on'}
          data-tooltip={tip}
          aria-label={`${label}: ${tip}`}
          tabIndex={0}
        >
          {label}
        </span>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content
          className="pf-tooltip"
          side="top"
          sideOffset={6}
          data-testid="mcp-status-agent-tooltip"
        >
          {tip}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
