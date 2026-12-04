import type { Feature } from '../../shared/feature';
import { registerSettingsSection } from '../../shared/settings';
import { McpSettings } from './McpSettings';

// MCP (mcp-endpoint spec). Slice 1 adds the Settings section Agent connections; slice 5 adds the
// status-bar segment and the window-follows handling here.
export const mcpFeature: Feature = {
  id: 'mcp',
  prefix: 'mcp',
  slots: {},
};

registerSettingsSection({
  id: 'mcp-agents',
  title: 'Agent connections',
  Component: McpSettings,
});
