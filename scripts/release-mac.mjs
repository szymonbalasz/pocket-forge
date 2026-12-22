#!/usr/bin/env node
// The logic of the `release-mac` CI job (app-updates FR-UPD-14–19, OQ-UPD-08) and of
// promote-release.yml (FR-UPD-23–26, ADR 0007): the version, the skip rule, the checks before
// publishing, `latest.json`, the publish guard, and the promote and withdraw rules. The workflows
// only run the build, `gh` and these subcommands; the logic is tested in release-mac.test.mjs.
//
//   version <run-number>                 → 0.1.<run>, major.minor from tauri.conf.json
//   newer <version> <releases.json>       → "true" if <version> > every published version
//   check-sig <file.sig> <version>        → fails unless the signed trusted comment has the version
//   check-marker <file>...                → fails if a file contains the upd-walk marker
//   check-assets <version> <names-file>   → fails unless the three assets are listed
//   latest-json <version> <file.sig> <url> <notes> → latest.json on stdout
//   notes <short-sha> <subject>           → the release notes on stdout
//   guard-publish                         → fails unless this is a push to main
//   tag <version>                         → v<version>; fails unless it is x.y.z
//   plan <facts-dir>                      → promote or withdraw: fails with every refusal, else
//                                           writes `act`, `tag` and `previous` to GITHUB_OUTPUT
//
// <releases.json> is `gh release list --json tagName,isDraft,isPrerelease,isLatest`.
import { appendFileSync, existsSync, readFileSync } from 'node:fs';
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

/** `v<x.y.z>`, rebuilt from the parsed numbers, so the result is safe to pass on. */
export const tagOf = (version) => `v${parse(version).join('.')}`;

/** The published versions (held and promoted), highest first. Drafts and tags that aren't
 *  versions don't count. */
export function publishedVersions(releases) {
  return releases
    .filter((r) => !r.isDraft && SEMVER.test(r.tagName.replace(/^v/, '')))
    .sort((a, b) => compare(b.tagName, a.tagName));
}

/** FR-UPD-17: publish only a version strictly greater than the highest published one, held or
 *  promoted (`v0.0.0` when there is none). */
export function isNewer(version, releases) {
  return compare(version, publishedVersions(releases)[0]?.tagName ?? 'v0.0.0') > 0;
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

/** FR-UPD-24: null if a walk.yml run on the commit succeeded, else why the check doesn't pass.
 *  `runs` is null when the workflow file doesn't exist. */
export function walkProblem(runs) {
  if (!runs) return 'no walkthrough: this repository has no walk.yml workflow yet';
  if (runs.some((r) => r.status === 'completed' && r.conclusion === 'success')) return null;
  if (!runs.length) return 'no walkthrough: walk.yml has not run on its commit';
  const states = [...new Set(runs.map((r) => r.conclusion || r.status))].join(', ');
  return `no passed walkthrough: walk.yml on its commit is ${states}`;
}

/** FR-UPD-23, FR-UPD-24: every reason not to promote `version`; none means it may be promoted.
 *  `overridden` is the walkthrough problem that `overrideReason` set aside, or null. */
export function planPromote({
  version,
  releases,
  assets = [],
  commit = '',
  onMain = false,
  walkRuns = null,
  overrideReason = '',
}) {
  const tag = tagOf(version);
  const refuse = (...refusals) => ({ tag, refusals, overridden: null });
  const release = releases.find((r) => r.tagName === tag);
  if (!release) return refuse(`there is no release ${tag}`);
  if (release.isDraft) return refuse(`${tag} is an unfinished draft, not a published version`);
  if (!release.isPrerelease)
    return refuse(`${tag} is not held${release.isLatest ? ': it is already the latest' : ': it was promoted before'}`);

  const refusals = [];
  const missing = assetNames(tag.slice(1)).filter((n) => !assets.includes(n));
  if (missing.length) refusals.push(`${tag} is missing ${missing.join(', ')}`);
  if (!commit) refusals.push(`the tag ${tag} points to no commit`);
  else if (!onMain) refusals.push(`its commit ${commit.slice(0, 7)} is not on main`);
  const latest = releases.find((r) => r.isLatest)?.tagName ?? 'v0.0.0';
  if (compare(tag, latest) <= 0)
    refusals.push(`${tag} is not higher than the latest release, ${latest}`);
  const problem = walkProblem(walkRuns);
  const overridden = problem && overrideReason.trim() ? problem : null;
  if (problem && !overridden) refusals.push(`${problem} (an override_reason can override this)`);
  return { tag, refusals, overridden };
}

/** FR-UPD-25: withdraw only the latest version, and only onto a lower promoted one. */
export function planWithdraw({ version, releases }) {
  const tag = tagOf(version);
  const latest = releases.find((r) => r.isLatest)?.tagName;
  if (latest !== tag) {
    const now = latest ? `the latest is ${latest}` : 'there is no latest release';
    return { tag, previous: null, refusals: [`${tag} is not the latest release: ${now}`] };
  }
  const previous =
    publishedVersions(releases).find((r) => !r.isPrerelease && compare(r.tagName, tag) < 0)
      ?.tagName ?? null;
  const refusals = previous ? [] : [`there is no promoted version before ${tag} to go back to`];
  return { tag, previous, refusals };
}

/** One line of plain text for the job summary: no line breaks, no markdown or HTML. */
export function plainText(text) {
  return String(text)
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/[\\`*_[\]()<>&|#!~]/g, '\\$&');
}

/** FR-UPD-26: the whole decision. `env` holds the workflow inputs, `facts` what `gh` and `git`
 *  reported. `act` is empty unless the workflow should change releases. */
export function plan(env, facts) {
  const { ACTION: action, VERSION: version } = env;
  const dryRun = env.DRY_RUN !== 'false';
  const overrideReason = env.OVERRIDE_REASON ?? '';
  let result;
  if (action === 'promote') result = planPromote({ ...facts, version, overrideReason });
  else if (action === 'withdraw') result = planWithdraw({ ...facts, version });
  else throw new Error('the action must be promote or withdraw');

  const { tag, previous = null, overridden = null } = result;
  const refusals = [...result.refusals];
  if (!dryRun && env.GITHUB_REF !== 'refs/heads/main')
    refusals.unshift('only a run on main may change releases (a dry run may use a branch)');

  const summary = [`## ${action} ${tag}${dryRun ? ' (dry run)' : ''}`, ''];
  if (refusals.length) {
    summary.push('**Refused. Nothing was changed.**', '', ...refusals.map((r) => `- ${r}`));
  } else {
    const steps =
      action === 'promote'
        ? [`${tag} becomes the latest release`]
        : [`${tag} becomes a held version again`, `${previous} becomes the latest release`];
    const passed = overridden
      ? 'All checks but the walkthrough passed.'
      : 'All checks passed.';
    summary.push(
      dryRun ? `${passed} A real run would do this:` : passed,
      '',
      ...steps.map((l) => `- ${l}`),
    );
  }
  if (overridden && !refusals.length)
    summary.push(
      '',
      `**Walkthrough check overridden** (${overridden}). Reason: ${plainText(overrideReason)}`,
    );
  return {
    tag,
    previous,
    refusals,
    act: refusals.length || dryRun ? '' : action,
    summary: `${summary.join('\n')}\n`,
  };
}

function confVersion() {
  const conf = JSON.parse(readFileSync(join(root, 'app/src-tauri/tauri.conf.json'), 'utf8'));
  return conf.version;
}

function fail(msg) {
  console.error(`release-mac: ${msg}`);
  process.exit(1);
}

const readJson = (file) => JSON.parse(readFileSync(file, 'utf8'));

/** `plan <facts-dir>`: releases.json always; for a promotion of a listed release also
 *  assets.json, git.json and walk.json (null when walk.yml doesn't exist). */
function runPlan(dir) {
  const fact = (name, missing) =>
    existsSync(join(dir, name)) ? readJson(join(dir, name)) : missing;
  const { env } = process;
  const result = plan(
    { ...env, VERSION: (env.VERSION ?? '').trim() },
    {
      releases: readJson(join(dir, 'releases.json')),
      assets: fact('assets.json', []),
      ...fact('git.json', {}),
      walkRuns: fact('walk.json', null),
    },
  );
  console.log(result.summary);
  if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, result.summary);
  if (env.GITHUB_OUTPUT)
    appendFileSync(
      env.GITHUB_OUTPUT,
      `act=${result.act}\ntag=${result.tag}\nprevious=${result.previous ?? ''}\n`,
    );
  for (const r of result.refusals) console.log(`::error title=Refused to ${env.ACTION}::${r}`);
  if (result.refusals.length) process.exit(1);
}

function main(argv) {
  const [cmd, ...args] = argv;
  switch (cmd) {
    case 'version':
      console.log(buildVersion(confVersion(), args[0]));
      return;
    case 'newer': {
      const releases = readJson(args[1]);
      const newer = isNewer(args[0], releases);
      if (!newer)
        console.error(
          `the highest published version is ${publishedVersions(releases)[0].tagName}; skipping ${args[0]}`,
        );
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
    case 'tag':
      try {
        console.log(tagOf(args[0].trim()));
      } catch {
        // Never echo the input: a line of it could be read as a workflow command.
        const why = 'Refused: the version must look like 0.1.560';
        console.error(`::error::${why}`);
        if (process.env.GITHUB_STEP_SUMMARY)
          appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${why}. Nothing was changed.\n`);
        process.exit(1);
      }
      return;
    case 'plan':
      runPlan(args[0]);
      return;
    default:
      fail(`unknown command ${cmd ?? '(none)'}`);
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  main(process.argv.slice(2));
}
