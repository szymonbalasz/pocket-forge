// mcp-endpoint §7: the Agent connections status line.
import type { McpSettings } from '../../api';

/** Off · On, no agent · N connected · Another window serves agents · Couldn't start (reason). */
export function statusLine(s: McpSettings): string {
  if (!s.enabled) return 'Off';
  if (s.reason === 'other_instance') return 'Another Pocket Forge window serves agents';
  if (s.reason === 'start_failed') return `Couldn't start (${s.detail ?? 'unknown reason'})`;
  if (!s.serving) return 'Off';
  if (s.connections === 0) return 'On, no agent';
  return `${s.connections} connected`;
}
