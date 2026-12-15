#!/usr/bin/env node
// The `release-mac` CI job's logic (app-updates FR-UPD-14–19, OQ-UPD-08): the version, the skip
// rule, the checks before publishing, `latest.json` and the publish guard. The workflow only
// runs the build, `gh` and these subcommands; the logic is tested in release-mac.test.mjs.
//
//   version <run-number>                 → 0.1.<run>, major.minor from tauri.conf.json
//   newer <version> <latest-tag|"">       → "true" if <version> > the latest tag (else v0.0.0)
//   check-sig <file.sig> <version>        → fails unless the signed trusted comment has the version
//   check-marker <file>...                → fails if a file contains the upd-walk marker
//   check-assets <version> <names-file>   → fails unless the three assets are listed
//   latest-json <version> <file.sig> <url> <notes> → latest.json on stdout
//   notes <short-sha> <subject>           → the release notes on stdout
//   guard-publish                         → fails unless this is a push to main
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');

/** FR-UPD-22: the string a `upd-walk` build embeds (app/src-tauri/src/upd_walk.rs). */
export const WALK_MARKER = 'PF-UPD-WALK-BUILD-7c2e91d4';

/** The updater target the app reads (FR-UPD-06: none for this Mac → `no_release`). */
export const TARGET = 'darwin-aarch64';

const SEMVER = /^(\d+)\.(\d+)\.(\d+)$/;

function parse(version) {
  const m = SEMVER.exec(String(version).replace(/^v/, ''));
  if (!m) throw new Error(`not a version: ${version}`);
  return m.slice(1).map(Number);
}

/** FR-UPD-16: `<major>.<minor>.<run number>`, major.minor from tauri.conf.json's version. */
export function buildVersion(confVersion, runNumber) {
  const [major, minor] = parse(confVersion);
  const run = Number(runNumber);
  if (!Number.isInteger(run) || run < 1) throw new Error(`not a run number: ${runNumber}`);
  return `${major}.${minor}.${run}`;
}

/** Semver order of two `x.y.z` versions (a leading `v` allowed). */
export function compare(a, b) {
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return 0;
}

/** FR-UPD-17: publish only a version strictly greater than the latest release (`v0.0.0` when
 *  there is none). */
export function isNewer(version, latestTag) {
  return compare(version, latestTag && latestTag.trim() ? latestTag.trim() : 'v0.0.0') > 0;
}

/** The `version:` field of a `.sig` file's trusted comment (the `.sig` is base64 of the
 *  minisign text), or null. */
export function signedVersion(sigBase64) {
  const text = Buffer.from(String(sigBase64).trim(), 'base64').toString('utf8');
  const comment = text.split('\n').find((l) => l.startsWith('trusted comment:'));
  if (!comment) return null;
  const field = comment
    .slice('trusted comment:'.length)
    .trim()
    .split('\t')
    .find((f) => f.startsWith('version:'));
  return field ? field.slice('version:'.length) : null;
}

/** FR-UPD-18: true if the bytes contain the upd-walk marker. */
export function hasWalkMarker(bytes) {
  return Buffer.from(bytes).includes(WALK_MARKER);
}

/** FR-UPD-19: the archive's asset name. */
export const assetName = (version) => `Pocket-Forge_${version}_aarch64.app.tar.gz`;

/** FR-UPD-19: the three assets a release must list before it is published. */
export const assetNames = (version) => [
  assetName(version),
  `${assetName(version)}.sig`,
  'latest.json',
];

/** FR-UPD-19: true if every required asset is in `listed`. */
export function hasAllAssets(version, listed) {
  const have = new Set(listed.map((n) => n.trim()).filter(Boolean));
  return assetNames(version).every((n) => have.has(n));
}

/** FR-UPD-19: the release notes. */
export function releaseNotes(shortSha, subject) {
  return `${String(shortSha).slice(0, 7)} ${subject}\n\nPersonal pre-1.0 build.`;
}

/** FR-UPD-19: `latest.json`. `pubDate` is RFC 3339 UTC without fractions. */
export function latestJson({ version, notes, pubDate, signature, url }) {
  parse(version);
  return {
    version,
    notes,
    pub_date: new Date(pubDate).toISOString().replace(/\.\d{3}Z$/, 'Z'),
    platforms: { [TARGET]: { signature: String(signature).trim(), url } },
  };
}

/** FR-UPD-14: only a push to main publishes; branches, PRs and dry runs never do. */
export function mayPublish(env) {
  return env.GITHUB_EVENT_NAME === 'push' && env.GITHUB_REF === 'refs/heads/main';
}

function confVersion() {
  const conf = JSON.parse(readFileSync(join(root, 'app/src-tauri/tauri.conf.json'), 'utf8'));
  return conf.version;
}

function fail(msg) {
  console.error(`release-mac: ${msg}`);
  process.exit(1);
}

function main(argv) {
  const [cmd, ...args] = argv;
  switch (cmd) {
    case 'version':
      console.log(buildVersion(confVersion(), args[0]));
      return;
    case 'newer': {
      const newer = isNewer(args[0], args[1] ?? '');
      if (!newer) console.error(`latest is ${args[1] || 'v0.0.0'}; skipping ${args[0]}`);
      console.log(String(newer));
      return;
    }
    case 'check-sig': {
      const v = signedVersion(readFileSync(args[0], 'utf8'));
      if (v !== args[1]) fail(`the signature is for version ${v ?? '(none)'}, not ${args[1]}`);
      console.log(`signature carries version ${v}`);
      return;
    }
    case 'check-marker': {
      for (const f of args) if (hasWalkMarker(readFileSync(f))) fail(`${f} is a upd-walk build`);
      console.log(`no upd-walk marker in ${args.length} file(s)`);
      return;
    }
    case 'check-assets': {
      const listed = readFileSync(args[1], 'utf8').split('\n');
      if (!hasAllAssets(args[0], listed))
        fail(`missing assets: want ${assetNames(args[0]).join(', ')}; have ${listed.join(', ')}`);
      console.log('all three assets are listed');
      return;
    }
    case 'latest-json': {
      const [version, sigFile, url, notes] = args;
      const json = latestJson({
        version,
        notes,
        pubDate: new Date(),
        signature: readFileSync(sigFile, 'utf8'),
        url,
      });
      console.log(JSON.stringify(json, null, 2));
      return;
    }
    case 'notes':
      console.log(releaseNotes(args[0], args.slice(1).join(' ')));
      return;
    case 'guard-publish':
      if (!mayPublish(process.env)) fail('only a push to main publishes a release');
      console.log('publishing: push to main');
      return;
    default:
      fail(`unknown command ${cmd ?? '(none)'}`);
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  main(process.argv.slice(2));
}
