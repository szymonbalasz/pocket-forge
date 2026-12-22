// FR-UPD-14–19 (OQ-UPD-08) and FR-UPD-23–26: the logic of the release-mac job and of
// promote-release.yml, and what those two workflow files must not do (node --test scripts/release-mac.test.mjs;
// CI's hygiene job). The build, codesign and `gh` steps run in the job itself: as a branch dry
// run when ci.yml or this script changes, and for real only on a push to main.
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  WALK_MARKER,
  assetName,
  assetNames,
  buildVersion,
  hasAllAssets,
  hasWalkMarker,
  isNewer,
  latestJson,
  mayPublish,
  plainText,
  plan,
  planPromote,
  planWithdraw,
  publishedVersions,
  releaseNotes,
  signedVersion,
  tagOf,
  walkProblem,
} from './release-mac.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..');
const sample = JSON.parse(readFileSync(join(root, 'fixtures/updater/latest.sample.json'), 'utf8'));
const tmp = mkdtempSync(join(tmpdir(), 'pf-release-mac-'));

function run(args, env = {}) {
  const r = spawnSync(process.execPath, [join(here, 'release-mac.mjs'), ...args], {
    encoding: 'utf8',
    env: { ...process.env, GITHUB_EVENT_NAME: '', GITHUB_REF: '', GITHUB_STEP_SUMMARY: '', GITHUB_OUTPUT: '', ...env },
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

/** One `gh release list --json tagName,isDraft,isPrerelease,isLatest` entry. */
const rel = (tagName, kind) => ({
  tagName,
  isDraft: kind === 'draft',
  isPrerelease: kind === 'held',
  isLatest: kind === 'latest',
});

/** 0.1.12 and 0.1.11 are held, 0.1.10 is the latest, 0.1.9 and 0.1.8 were promoted before it. */
const releases = [
  rel('v0.1.8', 'promoted'),
  rel('v0.1.13', 'draft'),
  rel('v0.1.12', 'held'),
  rel('v0.1.11', 'held'),
  rel('v0.1.10', 'latest'),
  rel('v0.1.9', 'promoted'),
  rel('nightly', 'promoted'),
];
const COMMIT = '0123456789abcdef0123456789abcdef01234567';
const passed = [{ status: 'completed', conclusion: 'success' }];
/** Everything a promotion of the held 0.1.12 needs. */
const good = {
  version: '0.1.12',
  releases,
  assets: assetNames('0.1.12'),
  commit: COMMIT,
  onMain: true,
  walkRuns: passed,
};

test('FR-UPD-17 publish only a version strictly greater than every published one', () => {
  assert.equal(isNewer('0.1.5', []), true, 'no release yet: v0.0.0');
  assert.equal(isNewer('0.1.5', [rel('v0.1.4', 'latest')]), true);
  assert.equal(isNewer('0.1.5', [rel('v0.1.5', 'latest')]), false, 'a rerun of the same run');
  assert.equal(isNewer('0.1.5', [rel('v0.1.12', 'latest')]), false, 'an older run finishing late');
  assert.equal(isNewer('0.1.12', [rel('v0.1.9', 'latest')]), true, 'semver, not text order');
  assert.deepEqual(
    publishedVersions(releases).map((r) => r.tagName),
    ['v0.1.12', 'v0.1.11', 'v0.1.10', 'v0.1.9', 'v0.1.8'],
  );
});

test('FR-UPD-17 a held version above the latest counts, a draft does not', () => {
  assert.equal(isNewer('0.1.11', releases), false, 'above the latest, below a held version');
  assert.equal(isNewer('0.1.12', releases), false, 'already held');
  assert.equal(isNewer('0.1.13', releases), true, 'only a leftover draft has this version');
  const f = join(tmp, 'releases.json');
  writeFileSync(f, JSON.stringify(releases));
  const skip = run(['newer', '0.1.12', f]);
  assert.equal(skip.stdout, 'false');
  assert.match(skip.stderr, /highest published version is v0\.1\.12; skipping 0\.1\.12/);
  assert.equal(run(['newer', '0.1.13', f]).stdout, 'true');
  writeFileSync(f, '');
  assert.notEqual(run(['newer', '0.1.13', f]).code, 0, 'an unreadable list is not "no releases"');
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

test('FR-UPD-19 the release job holds every version and never marks one latest', () => {
  const ci = readFileSync(join(root, '.github/workflows/ci.yml'), 'utf8');
  const create = /gh release create [\s\S]*?--notes/.exec(ci)[0];
  assert.match(create, /--draft --prerelease\b(?!=false)/);
  const edits = ci.split('\n').filter((l) => l.includes('gh release edit'));
  assert.equal(edits.length, 1);
  assert.match(edits[0], /--draft=false --prerelease --latest=false$/);
  assert.doesNotMatch(ci, /--latest(?!=false)/);
});

test('FR-UPD-23 a held version that passes every check may be promoted', () => {
  assert.deepEqual(planPromote(good), { tag: 'v0.1.12', refusals: [], overridden: null });
  assert.deepEqual(planPromote({ ...good, version: 'v0.1.12' }).refusals, []);
  const first = { ...good, releases: [rel('v0.1.12', 'held')] };
  assert.deepEqual(planPromote(first).refusals, [], 'no latest release yet');
});

test('FR-UPD-23 promote refuses a version that is not held', () => {
  const why = (version) => planPromote({ ...good, version }).refusals;
  assert.deepEqual(why('0.1.99'), ['there is no release v0.1.99']);
  assert.deepEqual(why('0.1.13'), ['v0.1.13 is an unfinished draft, not a published version']);
  assert.deepEqual(why('0.1.10'), ['v0.1.10 is not held: it is already the latest']);
  assert.deepEqual(why('0.1.9'), ['v0.1.9 is not held: it was promoted before']);
});

test('FR-UPD-23 promote refuses missing assets, a commit off main and a lower version', () => {
  const why = (change) => planPromote({ ...good, ...change }).refusals;
  assert.deepEqual(why({ assets: assetNames('0.1.12').slice(0, 2) }), [
    'v0.1.12 is missing latest.json',
  ]);
  assert.deepEqual(why({ onMain: false }), ['its commit 0123456 is not on main']);
  assert.deepEqual(why({ commit: '' }), ['the tag v0.1.12 points to no commit']);
  const older = [rel('v0.1.12', 'held'), rel('v0.1.20', 'latest')];
  assert.deepEqual(why({ releases: older }), [
    'v0.1.12 is not higher than the latest release, v0.1.20',
  ]);
  assert.equal(
    why({ assets: [], onMain: false, releases: older, walkRuns: null }).length,
    4,
    'every failed check is listed',
  );
});

test('FR-UPD-24 the walkthrough check needs one successful run on the commit', () => {
  assert.equal(walkProblem(passed), null);
  const failed = { status: 'completed', conclusion: 'failure' };
  assert.equal(walkProblem([failed, ...passed]), null, 'a rerun that passed');
  assert.match(walkProblem(null), /^no walkthrough: .*no walk\.yml/);
  assert.match(walkProblem([]), /^no walkthrough: walk\.yml has not run/);
  const running = { status: 'in_progress', conclusion: null };
  assert.match(walkProblem([failed, running]), /is failure, in_progress$/);
  assert.match(planPromote({ ...good, walkRuns: null }).refusals[0], /^no walkthrough/);
});

test('FR-UPD-24 a written reason overrides the walkthrough check and nothing else', () => {
  const walk = { ...good, walkRuns: null };
  const ok = planPromote({ ...walk, overrideReason: 'walked by hand' });
  assert.deepEqual(ok.refusals, []);
  assert.match(ok.overridden, /^no walkthrough/);
  assert.equal(planPromote({ ...walk, overrideReason: ' \n ' }).refusals.length, 1, 'blank');
  const bad = planPromote({ ...walk, assets: [], onMain: false, overrideReason: 'please' });
  assert.equal(bad.refusals.length, 2);
  assert.equal(planPromote({ ...good, overrideReason: 'not needed' }).overridden, null);
});

test('FR-UPD-25 withdraw goes back to the highest lower promoted version', () => {
  assert.deepEqual(planWithdraw({ version: '0.1.10', releases }), {
    tag: 'v0.1.10',
    previous: 'v0.1.9',
    refusals: [],
  });
});

test('FR-UPD-25 withdraw refuses all but the latest, and when there is no previous one', () => {
  const why = (version, list = releases) => planWithdraw({ version, releases: list }).refusals;
  assert.deepEqual(why('0.1.9'), ['v0.1.9 is not the latest release: the latest is v0.1.10']);
  assert.deepEqual(why('0.1.12'), ['v0.1.12 is not the latest release: the latest is v0.1.10']);
  assert.deepEqual(why('0.1.1', []), [
    'v0.1.1 is not the latest release: there is no latest release',
  ]);
  const only = [rel('v0.1.10', 'latest'), rel('v0.1.9', 'held'), rel('v0.1.8', 'draft')];
  assert.deepEqual(why('0.1.10', only), [
    'there is no promoted version before v0.1.10 to go back to',
  ]);
});

const inputs = {
  ACTION: 'promote',
  VERSION: '0.1.12',
  OVERRIDE_REASON: '',
  DRY_RUN: 'false',
  GITHUB_REF: 'refs/heads/main',
};

test('FR-UPD-26 only a real, unrefused run on main may change releases', () => {
  assert.equal(plan(inputs, good).act, 'promote');
  assert.equal(plan({ ...inputs, ACTION: 'withdraw', VERSION: '0.1.10' }, good).act, 'withdraw');
  assert.equal(plan(inputs, { ...good, assets: [] }).act, '');
  const branch = { ...inputs, GITHUB_REF: 'refs/heads/build/x' };
  assert.match(plan(branch, good).refusals[0], /only a run on main/);
  assert.equal(plan(branch, good).act, '');
  assert.throws(() => plan({ ...inputs, ACTION: 'delete' }, good));
});

test('FR-UPD-26 a dry run runs every check and changes nothing', () => {
  const dry = plan({ ...inputs, DRY_RUN: 'true' }, good);
  assert.equal(dry.act, '');
  assert.deepEqual(dry.refusals, []);
  assert.match(dry.summary, /A real run would do this:\n\n- v0\.1\.12 becomes the latest release/);
  assert.equal(plan({ ...inputs, DRY_RUN: 'true' }, { ...good, onMain: false }).refusals.length, 1);
  assert.equal(plan({ ...inputs, DRY_RUN: undefined }, good).act, '', 'unset means a dry run');
});

test('FR-UPD-26 the version must be x.y.z; the reason reaches the summary as plain text', () => {
  assert.equal(tagOf('0.1.12'), 'v0.1.12');
  assert.equal(tagOf('v0.1.12'), 'v0.1.12');
  for (const bad of ['', '0.1', '0.1.12; ls', '$(ls)', '0.1.12\n::notice::x', '--latest']) {
    const r = run(['tag', bad]);
    assert.equal(r.code, 1, bad);
    assert.equal(r.stdout, '');
    assert.equal(r.stderr.trim(), '::error::Refused: the version must look like 0.1.560');
  }
  assert.equal(plainText(' a\n## b <img> `c` '), 'a \\#\\# b \\<img\\> \\`c\\`');
  const { summary } = plan(
    { ...inputs, OVERRIDE_REASON: 'walked\n# by hand' },
    { ...good, walkRuns: null },
  );
  assert.match(summary, /All checks but the walkthrough passed\./);
  assert.match(summary, /check overridden\*\* \(no walkthrough.*\)\. Reason: walked \\# by hand\n$/);
});

test('FR-UPD-26 the plan command writes the outputs and lists every refusal', () => {
  const dir = join(tmp, 'facts');
  mkdirSync(dir);
  const put = (name, value) => writeFileSync(join(dir, name), JSON.stringify(value));
  const out = join(tmp, 'output.txt');
  const page = join(tmp, 'summary.md');
  const go = (env) => {
    writeFileSync(out, '');
    writeFileSync(page, '');
    const r = run(['plan', dir], {
      ...inputs,
      GITHUB_OUTPUT: out,
      GITHUB_STEP_SUMMARY: page,
      ...env,
    });
    return { ...r, out: readFileSync(out, 'utf8'), page: readFileSync(page, 'utf8') };
  };
  put('releases.json', releases);
  const bare = go({});
  assert.equal(bare.code, 1, 'no facts beyond the list');
  assert.equal(bare.stdout.match(/^::error title=Refused to promote::/gm).length, 3);
  assert.match(bare.out, /^act=\n/);
  assert.match(bare.page, /\*\*Refused\. Nothing was changed\.\*\*/);

  put('assets.json', good.assets);
  put('git.json', { commit: COMMIT, onMain: true });
  put('walk.json', passed);
  const ok = go({ VERSION: ' 0.1.12 ' });
  assert.equal(ok.code, 0);
  assert.equal(ok.out, 'act=promote\ntag=v0.1.12\nprevious=\n');
  const back = go({ ACTION: 'withdraw', VERSION: '0.1.10' });
  assert.equal(back.out, 'act=withdraw\ntag=v0.1.10\nprevious=v0.1.9\n');
  assert.match(back.page, /- v0\.1\.10 becomes a held version again\n- v0\.1\.9 becomes the latest/);
});

test('FR-UPD-26 promote-release.yml: by hand only, least permissions, inputs only through env', () => {
  const yml = readFileSync(join(root, '.github/workflows/promote-release.yml'), 'utf8');
  assert.match(yml, /^on:\n  workflow_dispatch:\n/m);
  assert.doesNotMatch(yml, /^  (push|pull_request|pull_request_target|schedule|workflow_run):/m);
  assert.match(yml, /^permissions: \{\}$/m);
  assert.deepEqual(yml.match(/^ +[a-z-]+: write\b/gm), ['      contents: write']);
  // An expression may stand only as a whole `KEY: ${{ … }}` value, or in the run's name.
  for (const line of yml.split('\n').filter((l) => l.includes('${{')))
    assert.match(line, /^( +[A-Z_]+: \$\{\{ [^}]+ \}\}|run-name: .*)$/);
  // Every step that edits a release waits for the plan.
  for (const step of yml.split(/\n      - /).filter((t) => t.includes('gh release edit')))
    assert.match(step, /\n        if: steps\.plan\.outputs\.act == '(promote|withdraw)'\n/);
});
