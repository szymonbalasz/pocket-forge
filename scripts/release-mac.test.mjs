// FR-UPD-14–19 (OQ-UPD-08): the release-mac job's logic (node --test scripts/release-mac.test.mjs;
// CI's hygiene job). The build, codesign and `gh` steps run in the job itself: as a branch dry
// run when ci.yml or this script changes, and for real only on a push to main.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  WALK_MARKER,
  assetName,
  buildVersion,
  hasAllAssets,
  hasWalkMarker,
  isNewer,
  latestJson,
  mayPublish,
  releaseNotes,
  signedVersion,
} from './release-mac.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..');
const sample = JSON.parse(readFileSync(join(root, 'fixtures/updater/latest.sample.json'), 'utf8'));
const tmp = mkdtempSync(join(tmpdir(), 'pf-release-mac-'));

function run(args, env = {}) {
  const r = spawnSync(process.execPath, [join(here, 'release-mac.mjs'), ...args], {
    encoding: 'utf8',
    env: { ...process.env, GITHUB_EVENT_NAME: '', GITHUB_REF: '', ...env },
  });
  return { code: r.status, stdout: r.stdout.trim(), stderr: r.stderr };
}

/** A `.sig` file's content (base64 of minisign text) with this trusted comment. */
function sig(comment) {
  const text = `untrusted comment: signature from tauri secret key\nRUQx\ntrusted comment: ${comment}\nAAAA\n`;
  return Buffer.from(text).toString('base64');
}

test('FR-UPD-16 the version is <major>.<minor>.<run number> from tauri.conf.json', () => {
  assert.equal(buildVersion('0.1.0', 42), '0.1.42');
  assert.equal(buildVersion('2.3.9', '7'), '2.3.7');
  assert.throws(() => buildVersion('0.1.0', 0));
  assert.throws(() => buildVersion('0.1', 3));
  const conf = JSON.parse(readFileSync(join(root, 'app/src-tauri/tauri.conf.json'), 'utf8'));
  const [major, minor] = conf.version.split('.');
  assert.equal(run(['version', '123']).stdout, `${major}.${minor}.123`);
});

test('FR-UPD-16 nothing is committed: tauri.conf.json stays at the local version', () => {
  const conf = JSON.parse(readFileSync(join(root, 'app/src-tauri/tauri.conf.json'), 'utf8'));
  assert.equal(conf.version, '0.1.0');
  assert.equal(conf.bundle.createUpdaterArtifacts, undefined);
  assert.equal(conf.bundle.macOS, undefined, 'no signing identity committed');
});

test('FR-UPD-17 publish only a version strictly greater than the latest release', () => {
  assert.equal(isNewer('0.1.5', ''), true, 'no release yet: v0.0.0');
  assert.equal(isNewer('0.1.5', 'v0.1.4'), true);
  assert.equal(isNewer('0.1.5', 'v0.1.5'), false, 'a rerun of the same run');
  assert.equal(isNewer('0.1.5', 'v0.1.12'), false, 'an older run finishing late');
  assert.equal(isNewer('0.1.12', 'v0.1.9'), true, 'semver, not text order');
  const skip = run(['newer', '0.1.3', 'v0.1.3']);
  assert.equal(skip.stdout, 'false');
  assert.match(skip.stderr, /skipping 0\.1\.3/);
  assert.equal(run(['newer', '0.1.4', 'v0.1.3']).stdout, 'true');
});

test('FR-UPD-18 the signature must carry the version in its trusted comment', () => {
  const good = sig('timestamp:1797339733\tfile:Pocket Forge.app.tar.gz\tversion:0.1.4');
  assert.equal(signedVersion(good), '0.1.4');
  assert.equal(signedVersion(sig('timestamp:1797339733\tfile:x.tar.gz')), null);
  const f = join(tmp, 'a.sig');
  writeFileSync(f, good);
  assert.equal(run(['check-sig', f, '0.1.4']).code, 0);
  assert.equal(run(['check-sig', f, '0.1.5']).code, 1, 'another version');
  writeFileSync(f, sig('timestamp:1\tfile:x'));
  assert.equal(run(['check-sig', f, '0.1.4']).code, 1, 'no version');
});

test('FR-UPD-18 FR-UPD-22 a binary with the upd-walk marker is refused', () => {
  const walk = readFileSync(join(root, 'app/src-tauri/src/upd_walk.rs'), 'utf8');
  assert.ok(walk.includes(`*b"${WALK_MARKER}"`), 'the script and the walk build use one marker');
  const clean = join(tmp, 'clean.bin');
  const dirty = join(tmp, 'dirty.bin');
  writeFileSync(clean, Buffer.from('\0\x01 release build \x02'));
  writeFileSync(dirty, Buffer.concat([Buffer.from('\0\x01'), Buffer.from(WALK_MARKER), Buffer.from('\x02')]));
  assert.equal(hasWalkMarker(readFileSync(clean)), false);
  assert.equal(hasWalkMarker(readFileSync(dirty)), true);
  assert.equal(run(['check-marker', clean]).code, 0);
  assert.equal(run(['check-marker', clean, dirty]).code, 1);
});

test('FR-UPD-19 latest.json matches the committed sample (the fake seam input)', () => {
  const json = latestJson({
    version: '0.1.7',
    notes: releaseNotes('abc1234', 'Sample subject'),
    pubDate: '2026-12-15T12:00:00.000Z',
    signature: `${sample.platforms['darwin-aarch64'].signature}\n`,
    url: `https://github.com/<owner>/<repo>/releases/download/v0.1.7/${assetName('0.1.7')}`,
  });
  assert.deepEqual(json, sample);
  assert.equal(signedVersion(sample.platforms['darwin-aarch64'].signature), sample.version);
});

test('FR-UPD-19 the release notes and asset names', () => {
  assert.equal(
    releaseNotes('0123456789abcdef', 'Fix the thing'),
    '0123456 Fix the thing\n\nPersonal pre-1.0 build.',
  );
  assert.equal(assetName('0.1.9'), 'Pocket-Forge_0.1.9_aarch64.app.tar.gz');
  const all = [assetName('0.1.9'), `${assetName('0.1.9')}.sig`, 'latest.json'];
  assert.equal(hasAllAssets('0.1.9', all), true);
  assert.equal(hasAllAssets('0.1.9', all.slice(0, 2)), false, 'a half-made release');
  const names = join(tmp, 'names.txt');
  writeFileSync(names, `${all.join('\n')}\n`);
  assert.equal(run(['check-assets', '0.1.9', names]).code, 0);
  writeFileSync(names, `${all[0]}\nlatest.json\n`);
  assert.equal(run(['check-assets', '0.1.9', names]).code, 1);
});

test('FR-UPD-14 only a push to main publishes; branches, PRs and dry runs never do', () => {
  assert.equal(mayPublish({ GITHUB_EVENT_NAME: 'push', GITHUB_REF: 'refs/heads/main' }), true);
  assert.equal(
    mayPublish({ GITHUB_EVENT_NAME: 'push', GITHUB_REF: 'refs/heads/build/app-updates' }),
    false,
  );
  assert.equal(
    mayPublish({ GITHUB_EVENT_NAME: 'pull_request', GITHUB_REF: 'refs/heads/main' }),
    false,
  );
  assert.equal(
    run(['guard-publish'], { GITHUB_EVENT_NAME: 'push', GITHUB_REF: 'refs/heads/spec/x' }).code,
    1,
  );
  assert.equal(
    run(['guard-publish'], { GITHUB_EVENT_NAME: 'push', GITHUB_REF: 'refs/heads/main' }).code,
    0,
  );
});
