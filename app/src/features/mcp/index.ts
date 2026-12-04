import type { Feature } from '../../shared/feature';
import { registerSettingsSection } from '../../shared/settings';
import { AgentStatus } from './AgentStatus';
import { McpSettings } from './McpSettings';

// MCP (mcp-endpoint spec). Slice 1 adds the Settings section Agent connections; slice 5 adds the
// status-bar segment and the window-follows handling here.
export const mcpFeature: Feature = {
  id: 'mcp',
  prefix: 'mcp',
  slots: {},
  // FR-MCP-22: before the provider chip (90); hides first when the bar is too narrow.
  status: [{ id: 'agent', priority: 85, drop: 1, Component: AgentStatus }],
};

registerSettingsSection({
  id: 'mcp-agents',
  title: 'Agent connections',
  Component: McpSettings,
});
