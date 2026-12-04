// FR-MCP-50: `mcp:call` against a stand-in bridge (node --test scripts/mcp-call.test.mjs; CI's
// hygiene job). The real bridge is covered by pf-mcp's tests and the dev-build smoke.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseArgs } from './mcp-call.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const out = mkdtempSync(join(tmpdir(), 'pf-mcp-call-'));

function call(...args) {
  const r = spawnSync(process.execPath, [join(here, 'mcp-call.mjs'), ...args], {
    encoding: 'utf8',
    env: {
      ...process.env,
      PF_MCP_BRIDGE: join(here, 'lib', 'fake-mcp-bridge.mjs'),
      PF_MCP_OUT: out,
      PF_DATA_DIR: out,
    },
  });
  return { code: r.status, stdout: r.stdout, stderr: r.stderr };
}

test('FR-MCP-50 a tool call prints the JSON result and exits 0', () => {
  const r = call('ok', '{"section":"maps"}');
  assert.equal(r.code, 0, r.stderr);
  assert.deepEqual(JSON.parse(r.stdout).args, { section: 'maps' });
});

test('FR-MCP-50 key=value arguments avoid shell quoting', () => {
  const r = call('ok', 'section=maps', 'max_px=512');
  assert.equal(r.code, 0, r.stderr);
  assert.deepEqual(JSON.parse(r.stdout).args, { section: 'maps', max_px: 512 });
  assert.deepEqual(parseArgs(['flag=true', 'name=Crypt']), { flag: true, name: 'Crypt' });
});

test('FR-MCP-50 image content is written to mcp-out and its path printed', () => {
  const r = call('image');
  assert.equal(r.code, 0, r.stderr);
  const files = readdirSync(out).filter((f) => f.endsWith('-image.jpg'));
  assert.equal(files.length, 1);
  assert.match(r.stdout, /image: .*1-image\.jpg/);
  assert.equal(readFileSync(join(out, files[0]), 'utf8'), 'jpeg!');
});

test('FR-MCP-50 exit 2 for app_not_running, 1 for any other tool error', () => {
  assert.equal(call('down').code, 2);
  assert.equal(call('bad').code, 1);
});
