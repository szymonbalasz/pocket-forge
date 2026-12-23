#!/usr/bin/env node
// `corepack pnpm walk [name…]`: the app walkthroughs (docs/guides/walkthrough.md) against the
// debug build, with the fake provider and the fake chat. Windows only: WebView2 is the only one
// of the two webviews that offers CDP. Build first:
//   corepack pnpm --filter ./app tauri build --debug --no-bundle
// Output: .pf-dev/walk/ (result.json, summary.md, one folder of screenshots per walk).
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';

import { root } from '../lib/env.mjs';
import { APP, App, onRunner, prepareScreen } from './lib/app.mjs';
import { checker, runWalk } from './lib/steps.mjs';
import { summary } from './lib/summary.mjs';
import { Ui } from './lib/ui.mjs';
import coreLoop from './walks/core-loop.mjs';
import homeAndSettings from './walks/home-and-settings.mjs';
import libraryFolder from './walks/library-folder.mjs';
import presets from './walks/presets.mjs';
import promptChat from './walks/prompt-chat.mjs';
import transparentExport from './walks/transparent-export.mjs';

/** Every walk, in the order they run. A new walk is one file and one line here. */
const WALKS = {
  'core-loop': coreLoop,
  'prompt-chat': promptChat,
  'home-and-settings': homeAndSettings,
  'library-folder': libraryFolder,
  'transparent-export': transparentExport,
  presets,
};

const names = process.argv.slice(2).filter((a) => a !== '--');
const unknown = names.filter((n) => !WALKS[n]);
if (unknown.length) {
  console.error(`No walk named ${unknown.join(', ')}. There are: ${Object.keys(WALKS).join(', ')}`);
  process.exit(1);
}
if (process.platform !== 'win32') {
  console.error(
    'Walks need Windows: the macOS webview offers no CDP. Push the branch and let walk.yml run them (docs/guides/walkthrough.md).',
  );
  process.exit(1);
}
if (!existsSync(APP)) {
  console.error(
    'No debug build. Run: corepack pnpm --filter ./app tauri build --debug --no-bundle',
  );
  process.exit(1);
}

const out = join(root, '.pf-dev', 'walk');
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const result = {
  ok: true,
  environment: { screen: prepareScreen() },
  walks: [],
};
for (const name of names.length ? names : Object.keys(WALKS)) {
  const walk = WALKS[name];
  console.log(`\n▶ ${name}: ${walk.title}`);
  const shots = join(out, name);
  mkdirSync(shots, { recursive: true });
  // In the home folder, as a person's library is (the runner's own temp folder is on D:).
  const dir = mkdtempSync(join(onRunner() ? homedir() : tmpdir(), 'pf-walk-'));
  const app = new App(dir, walk.env);
  const check = checker();
  const w = {
    app,
    check,
    ui: new Ui(app, check),
    dir,
    state: {},
    environment: result.environment,
  };
  const done = await runWalk(walk, w, {
    shot: async (file) => {
      if (!app.page) throw new Error('the app is not running');
      await app.page.screenshot({ path: join(shots, file) });
    },
    evidence: async () => {
      writeFileSync(join(shots, 'stderr.txt'), app.stderr());
      if (app.page) writeFileSync(join(shots, 'page.html'), await app.page.content());
    },
    log: (m) => console.log(m),
  });
  try {
    await app.kill();
    rmSync(dir, {
      recursive: true,
      force: true,
      maxRetries: 20,
      retryDelay: 200,
    });
  } catch (e) {
    console.warn(`cleaning up after ${name}: ${e.message}`);
  }
  if (app.webview) result.environment.webview = app.webview;
  result.walks.push({ name, ...done });
  result.ok &&= done.ok;
}

writeFileSync(join(out, 'result.json'), `${JSON.stringify(result, null, 2)}\n`);
const text = summary(result);
writeFileSync(join(out, 'summary.md'), text);
if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, text);
for (const w of result.walks) {
  const bad = w.steps.find((s) => s.status === 'failed');
  if (bad) console.error(`${onRunner() ? '::error::' : ''}${w.name}: "${bad.name}": ${bad.error}`);
}
console.log(result.ok ? '\n✔ every walk passed' : '\n✖ a walk failed');
process.exit(result.ok ? 0 : 1);
