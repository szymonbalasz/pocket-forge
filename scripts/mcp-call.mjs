#!/usr/bin/env node
// `corepack pnpm mcp:call <tool> [args]` (FR-MCP-50): one MCP tool call through the bridge
// (`pocket-forge --mcp-stdio`) against this worktree's dev build, with PF_DATA_DIR from
// .env.local. Prints the JSON result; image content goes to .pf-dev/mcp-out/<n>-<tool>.jpg.
// Exit codes: 0 ok, 1 tool error (or a protocol error), 2 app_not_running.
//
// args: a JSON object ('{"section":"maps"}'), `@file.json`, or key=value pairs (section=maps;
// a value is parsed as JSON when it can be). The last two avoid shell quoting on Windows.
//
// The bridge runs from a copy of the debug exe (.pf-dev/mcp-bridge/): a running bridge locks
// its exe, and the worktree's target\debug must stay rebuildable (mcp-endpoint §7, §11).
// Test seams: PF_MCP_BRIDGE (a bridge exe, or a .mjs run with node), PF_MCP_OUT (image folder).
import { spawn } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';

import { readEnvLocal, root } from './lib/env.mjs';

const EXIT = { ok: 0, toolError: 1, notRunning: 2 };

function usage(message) {
  if (message) console.error(message);
  console.error("usage: corepack pnpm mcp:call <tool> ['{json}' | @file.json | key=value ...]");
  process.exit(EXIT.toolError);
}

export function parseArgs(parts) {
  if (parts.length === 0) return {};
  if (parts.length === 1 && parts[0].trim().startsWith('{')) return JSON.parse(parts[0]);
  if (parts.length === 1 && parts[0].startsWith('@')) return JSON.parse(readFileSync(parts[0].slice(1), 'utf8'));
  const out = {};
  for (const p of parts) {
    const i = p.indexOf('=');
    if (i <= 0) throw new Error(`not key=value: ${p}`);
    const raw = p.slice(i + 1);
    let value = raw;
    try {
      value = JSON.parse(raw);
    } catch {
      // A plain string.
    }
    out[p.slice(0, i)] = value;
  }
  return out;
}

/** R136, the one rule (pf-core `refresh_bridge_copy`, which the dev app runs at start): the
 *  copy is stale when missing, of another size, or older than the build. */
export function staleCopy(built, copy) {
  if (!existsSync(copy)) return true;
  const [b, c] = [statSync(built), statSync(copy)];
  return c.size !== b.size || c.mtimeMs < b.mtimeMs;
}

/** The bridge command: PF_MCP_BRIDGE, else a fresh copy of the debug exe. */
function bridgeCommand() {
  const override = process.env.PF_MCP_BRIDGE;
  if (override) {
    return override.endsWith('.mjs') ? [process.execPath, [override]] : [override, []];
  }
  const exeName = process.platform === 'win32' ? 'pocket-forge.exe' : 'pocket-forge';
  const built = join(root, 'target', 'debug', exeName);
  const copy = join(root, '.pf-dev', 'mcp-bridge', exeName);
  if (!existsSync(built)) {
    if (!existsSync(copy)) usage(`No dev build at ${built}. Run corepack pnpm dev (or cargo build -p pocket-forge) first.`);
  } else if (staleCopy(built, copy)) {
    mkdirSync(dirname(copy), { recursive: true });
    try {
      copyFileSync(built, copy);
    } catch (e) {
      // A bridge still runs from the copy (a Claude session): use it as it is.
      if (!existsSync(copy)) throw e;
      console.error(`mcp:call: kept the old bridge copy (${e.code ?? e.message})`);
    }
  }
  return [copy, []];
}

function nextImagePath(tool) {
  const out = process.env.PF_MCP_OUT || join(root, '.pf-dev', 'mcp-out');
  mkdirSync(out, { recursive: true });
  const n = readdirSync(out).filter((f) => /^\d+-/.test(f)).length + 1;
  return join(out, `${n}-${tool}.jpg`);
}

async function main() {
  const [tool, ...rest] = process.argv.slice(2);
  if (!tool) usage();
  let args;
  try {
    args = parseArgs(rest);
  } catch (e) {
    usage(`Bad arguments: ${e.message}. PowerShell drops the quotes in JSON: use key=value or @file.json.`);
  }
  const local = readEnvLocal();
  const dataDir = local.PF_DATA_DIR || process.env.PF_DATA_DIR;
  if (!dataDir) usage('No PF_DATA_DIR: run corepack pnpm env:init in this worktree.');

  const [cmd, cmdArgs] = bridgeCommand();
  const child = spawn(cmd, [...cmdArgs, '--mcp-stdio'], {
    env: { ...process.env, PF_DATA_DIR: dataDir },
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  const send = (msg) => child.stdin.write(`${JSON.stringify(msg)}\n`);
  const replies = new Map();
  const waiters = new Map();
  createInterface({ input: child.stdout }).on('line', (line) => {
    if (!line.trim()) return;
    const msg = JSON.parse(line);
    const w = waiters.get(msg.id);
    if (w) w(msg);
    else replies.set(msg.id, msg);
  });
  const reply = (id) =>
    new Promise((resolve, reject) => {
      if (replies.has(id)) return resolve(replies.get(id));
      waiters.set(id, resolve);
      child.once('exit', (code) => reject(new Error(`the bridge exited (${code}) before answering`)));
    });

  send({
    jsonrpc: '2.0',
    id: 1,
    method: 'initialize',
    params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'mcp-call', version: '1' } },
  });
  await reply(1);
  send({ jsonrpc: '2.0', method: 'notifications/initialized' });
  send({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: tool, arguments: args } });
  const msg = await reply(2);
  child.stdin.end();

  if (msg.error) {
    console.error(`protocol error ${msg.error.code}: ${msg.error.message}`);
    return EXIT.toolError;
  }
  const result = msg.result;
  for (const c of result.content ?? []) {
    if (c.type === 'image') {
      const path = nextImagePath(tool);
      writeFileSync(path, Buffer.from(c.data, 'base64'));
      console.log(`image: ${path}`);
    }
  }
  const text = (result.content ?? []).find((c) => c.type === 'text')?.text ?? '{}';
  const body = result.structuredContent ?? JSON.parse(text);
  console.log(JSON.stringify(body, null, 2));
  if (!result.isError) return EXIT.ok;
  return body.code === 'app_not_running' ? EXIT.notRunning : EXIT.toolError;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().then(
    (code) => process.exit(code),
    (e) => {
      console.error(`mcp:call: ${e.message}`);
      process.exit(EXIT.toolError);
    },
  );
}
