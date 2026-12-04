// Settings → Agent connections (mcp-endpoint §7, FR-MCP-02, 06, 08): the on/off toggle, the
// status line, and the one-time setup command with Copy.
import { useEffect, useState } from 'react';

import { api, onEvent, type McpSettings as Settings } from '../../api';
import { statusLine } from './logic';

export function McpSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    void api.mcp
      .settingsGet()
      .then(setSettings, (e: { message?: string }) => setError(e.message ?? String(e)));
    // R119: the status follows the endpoint (connections come and go, the toggle elsewhere).
    const sub = onEvent('mcp:status', (p) => setSettings((s) => (s ? { ...s, ...p } : s)));
    return () =>
      void sub.then(
        (off) =>
          void Promise.resolve()
            .then(off)
            .catch(() => undefined),
        () => undefined,
      );
  }, []);

  if (error) return <p className="prv-meta">{error}</p>;
  if (!settings) return <p className="prv-meta">Loading…</p>;

  const toggle = (enabled: boolean) =>
    void api.mcp.settingsSet(enabled).then(
      (s) => {
        setSettings(s);
        setError(null);
      },
      (e: { message?: string }) => setError(e.message ?? String(e)),
    );
  const copy = () =>
    void navigator.clipboard.writeText(settings.setup_command).then(
      () => setCopied(true),
      () => setCopied(false),
    );

  return (
    <div className="rgn-settings mcp-settings">
      <label className="prm-chat-check">
        <input
          type="checkbox"
          data-testid="mcp-settings-toggle"
          checked={settings.enabled}
          onChange={(e) => toggle(e.target.checked)}
        />
        On
      </label>
      <p className="prv-meta" data-testid="mcp-settings-status">
        {statusLine(settings)}
      </p>
      <p className="prv-meta">
        Lets an agent (Claude Code in another folder) use this window. Set it up once:
      </p>
      <code data-testid="mcp-settings-command">{settings.setup_command}</code>
      <div className="prv-actions">
        <button type="button" data-testid="mcp-settings-copy" onClick={copy}>
          {copied ? 'Copied' : 'Copy'}
        </button>
      </div>
    </div>
  );
}
