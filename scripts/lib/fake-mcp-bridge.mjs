// A stand-in for `pocket-forge --mcp-stdio` (scripts/mcp-call.test.mjs only): answers initialize
// and one tools/call per tool name — `ok`, `image`, `down` (app_not_running), `bad` (a tool error).
import { createInterface } from 'node:readline';

const out = (msg) => process.stdout.write(`${JSON.stringify(msg)}\n`);
const text = (v) => ({ type: 'text', text: JSON.stringify(v) });
createInterface({ input: process.stdin }).on('line', (line) => {
  const msg = JSON.parse(line);
  if (msg.id === undefined) return;
  if (msg.method === 'initialize') return out({ jsonrpc: '2.0', id: msg.id, result: { protocolVersion: '2025-06-18' } });
  const { name, arguments: args } = msg.params;
  const ok = (body, extra = []) =>
    out({ jsonrpc: '2.0', id: msg.id, result: { content: [text(body), ...extra], structuredContent: body, isError: false } });
  const err = (code) =>
    out({ jsonrpc: '2.0', id: msg.id, result: { content: [text({ code, message: code })], isError: true } });
  if (name === 'ok') ok({ args, data_dir: process.env.PF_DATA_DIR });
  else if (name === 'image') ok({ width: 1 }, [{ type: 'image', data: Buffer.from('jpeg!').toString('base64'), mimeType: 'image/jpeg' }]);
  else if (name === 'down') err('app_not_running');
  else err('invalid_input');
});
