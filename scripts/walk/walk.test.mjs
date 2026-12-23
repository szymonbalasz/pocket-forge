// The pure parts of the app walkthroughs, and walk.yml's docs-only rule (BL-61, FR-UPD-24).
//   node --test scripts/walk/walk.test.mjs
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { deflateSync } from 'node:zlib';

import { decodePng } from '../lib/png.mjs';
import { squarePng } from './lib/fixture.mjs';
import { countPixels, diffAround, everyOther, locate, sameRgb } from './lib/pixels.mjs';
import { checker, runWalk, slug, step } from './lib/steps.mjs';
import { cell, summary } from './lib/summary.mjs';
import { isInside, tree } from './lib/ui.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const workflow = (name) => readFileSync(join(root, '.github', 'workflows', name), 'utf8');

// ---- the step runner

/** A checker whose clock moves only when it sleeps. */
function fakeChecker() {
  let t = 0;
  return checker({ now: () => t, sleep: async (ms) => void (t += ms) });
}

async function walk(steps, { shot = async () => {}, evidence = async () => {} } = {}) {
  return runWalk({ title: 'T', steps }, { check: fakeChecker() }, { shot, evidence, now: () => 0 });
}
const pass = (name) => step(name, (w) => void w.check.ok('fine', true));

test('BL-61 a failed step ends the walk; the rest is not run', async () => {
  const ran = [];
  const shots = [];
  let evidence = 0;
  const r = await walk(
    [
      step('one', (w) => void (ran.push(1), w.check.eq('same', [1], [1]))),
      step('two', (w) => void (ran.push(2), w.check.ok('before', 1), w.check.eq('sum', 1 + 1, 3))),
      step('three', () => void ran.push(3)),
    ],
    {
      shot: async (f) => void shots.push(f),
      evidence: async () => void evidence++,
    },
  );
  assert.deepEqual(ran, [1, 2]);
  assert.equal(r.ok, false);
  assert.deepEqual(
    r.steps.map((s) => s.status),
    ['passed', 'failed', 'not run'],
  );
  assert.deepEqual(r.steps[0].checks, ['same']);
  assert.deepEqual(r.steps[1].checks, ['before']);
  assert.equal(r.steps[1].error, 'sum: got 2, expected 3');
  assert.deepEqual(shots, ['01-one.png', '02-two.png']);
  assert.equal(evidence, 1);
});

test('BL-61 a step that checks nothing fails', async () => {
  const r = await walk([step('look', () => {}), pass('next')]);
  assert.equal(r.steps[0].error, 'the step checked nothing');
  assert.equal(r.steps[1].status, 'not run');
});

test('BL-61 a missing screenshot fails a step, and never hides its error', async () => {
  const shot = async () => {
    throw new Error('page gone');
  };
  assert.equal((await walk([pass('a')], { shot })).steps[0].error, 'no screenshot: page gone');
  const bad = await walk([step('b', (w) => void w.check.ok('it', false))], {
    shot,
  });
  assert.equal(bad.steps[0].error, 'it: got false');
});

test('BL-61 until waits for a state and says what it last saw', async () => {
  const check = fakeChecker();
  let n = 0;
  assert.equal(await check.until('three', () => ++n, 3), 3);
  await assert.rejects(
    check.until('four', () => 1, 4, { timeout: 1000 }),
    /^Error: four: not within 1 s \(last: 1, expected 4\)$/,
  );
  const gone = () => {
    throw new Error('not there');
  };
  await assert.rejects(check.until('x', gone, 1, { timeout: 1000 }), /x: .*\(not there\)/);
  assert.deepEqual(check.take(), ['three']);
});

test('BL-61 screenshot names are safe file names', () => {
  assert.equal(
    slug('Right-click the map: Export as JPEG, …'),
    'right-click-the-map-export-as-jpeg',
  );
});

// ---- the summary

test('BL-61 the summary has every step, its checks and the replaced dialogs', () => {
  const text = summary({
    ok: false,
    environment: { screen: '1920 x 1080' },
    walks: [
      {
        name: 'w',
        title: 'A walk',
        ok: false,
        seconds: 3,
        steps: [
          {
            name: 'open',
            status: 'passed',
            seconds: 1,
            checks: ['a', 'b'],
            dialog: true,
          },
          {
            name: 'click',
            status: 'failed',
            seconds: 2,
            checks: ['c'],
            error: 'x|y\nz <b>',
          },
          { name: 'save', status: 'not run', seconds: 0, checks: [] },
        ],
      },
    ],
  });
  assert.match(text, /walkthroughs: failed/);
  assert.match(text, /screen: 1920 x 1080/);
  assert.match(text, /1 of 3 steps/);
  assert.match(text, /\| 1 \| open 🗂️ \| ✅ passed \| a; b \| 1 s \|/);
  assert.match(
    text,
    /\| 2 \| click \| ❌ failed \| \*\*x\\\|y z &lt;b>\*\* \(1 passed before it\) \| 2 s \|/,
  );
  assert.match(text, /\| 3 \| save \| ⬜ not run \|/);
  assert.match(text, /native file dialog/);
  assert.equal(cell('a & <i>'), 'a &amp; &lt;i>');
});

// ---- pixels

const image = (width, height, f) => {
  const rgb = Buffer.alloc(width * height * 3);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) rgb.fill(f(x, y), (y * width + x) * 3, (y * width + x) * 3 + 3);
  return { width, height, rgb };
};
const noise = (x, y) => (x * 37 + y * 101 + x * y * 7) % 251;

test('BL-61 diffAround tells the patch from the rest', () => {
  const a = image(8, 8, noise);
  const b = image(8, 8, (x, y) =>
    (x === 2 && y === 3) || (x === 7 && y === 7) ? 255 : noise(x, y),
  );
  assert.deepEqual(diffAround(a, b, { x: 2, y: 3, w: 1, h: 1 }), {
    inside: 1,
    outside: 1,
  });
  assert.throws(
    () => diffAround(a, image(8, 7, noise), { x: 0, y: 0, w: 1, h: 1 }),
    /sizes differ/,
  );
});

test('BL-61 locate finds the one place a screenshot shows', () => {
  const map = image(40, 40, noise);
  const shot = image(10, 10, (x, y) => noise(x + 12, y + 9));
  assert.deepEqual(locate(shot, map, { x: 11, y: 10 }), { x: 12, y: 9 });
  assert.equal(locate(shot, map, { x: 20, y: 20 }), null);
  assert.equal(
    locate(
      image(4, 4, () => 5),
      image(40, 40, () => 5),
      { x: 9, y: 9 },
    ),
    null,
  );
  const doubled = image(20, 20, (x, y) => noise((x >> 1) + 12, (y >> 1) + 9));
  assert.deepEqual(everyOther(doubled).rgb, shot.rgb);
});

test('#78 the PNG reader gives the alpha, and null for a file without one', () => {
  const chunk = (type, data) => {
    const out = Buffer.alloc(data.length + 12);
    out.writeUInt32BE(data.length, 0);
    out.write(type, 4, 'latin1');
    data.copy(out, 8);
    return out; // the reader doesn't check the CRC
  };
  const png = (color, ...rows) => {
    const ihdr = Buffer.from([0, 0, 0, 2, 0, 0, 0, 2, 8, color, 0, 0, 0]);
    const raw = Buffer.from(rows.flatMap((r) => [0, ...r]));
    return Buffer.concat([
      Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
      chunk('IHDR', ihdr),
      chunk('IDAT', deflateSync(raw)),
      chunk('IEND', Buffer.alloc(0)),
    ]);
  };
  const rgba = decodePng(png(6, [1, 2, 3, 0, 4, 5, 6, 255], [7, 8, 9, 128, 1, 1, 1, 1]));
  assert.deepEqual([...rgba.alpha], [0, 255, 128, 1]);
  assert.deepEqual([...rgba.rgb], [1, 2, 3, 4, 5, 6, 7, 8, 9, 1, 1, 1]);
  const rgb = decodePng(png(2, [1, 2, 3, 4, 5, 6], [7, 8, 0, 1, 1, 1]));
  assert.equal(rgb.alpha, null);
  assert.deepEqual(
    [0, 1, 2, 3].map((i) => sameRgb(rgba, rgb, i)),
    [true, true, false, true],
  );
  assert.equal(
    countPixels(rgba, (i, x, y) => rgba.alpha[i] > 0 && y === 1 && x === 0),
    1,
  );
});

// ---- folders

/** Runs `f` with an empty folder. */
function withFolder(f) {
  const dir = mkdtempSync(join(tmpdir(), 'pf-walk-folder-'));
  try {
    f(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('#79 the walks’ own PNGs read back pixel for pixel', () => {
  const png = decodePng(squarePng(3, (x, y) => [x, y, 7, x === y ? 0 : 255]));
  assert.deepEqual([png.width, png.height], [3, 3]);
  assert.deepEqual([...png.rgb.subarray(15, 18)], [2, 1, 7]);
  assert.deepEqual([...png.alpha], [0, 255, 255, 255, 0, 255, 255, 255, 0]);
});

test("BL-79 only a folder inside the walk's own may become a library", () =>
  withFolder((top) => {
    const own = join(top, 'walk');
    for (const d of ['walk/library', 'walk-2', 'real'])
      mkdirSync(join(top, d), { recursive: true });
    assert.ok(isInside(own, join(own, 'library')));
    assert.ok(isInside(own, join(own, 'library', '..', 'library')));
    for (const bad of [
      own,
      top,
      join(top, 'walk-2'),
      `${own}/../real`,
      join(own, 'missing'),
      'library',
      '',
    ])
      assert.equal(isInside(own, bad), false, bad);
    symlinkSync(join(top, 'real'), join(own, 'link'), 'junction');
    assert.equal(isInside(own, join(own, 'link')), false, 'a link that leads out');
  }));

test('BL-79 tree tells any change of a folder', () =>
  withFolder((dir) => {
    mkdirSync(join(dir, 'Maps', '.pforge'), { recursive: true });
    const file = join(dir, 'Maps', '.pforge', 'a');
    writeFileSync(file, 'one');
    const before = tree(dir);
    assert.deepEqual(
      before.map((l) => l.split(' ').slice(0, 2).join(' ')),
      ['Maps/', 'Maps/.pforge/', 'Maps/.pforge/a 3'],
    );
    writeFileSync(file, 'two');
    assert.notDeepEqual(tree(dir), before, 'the same size, other bytes');
    writeFileSync(file, 'one');
    assert.deepEqual(tree(dir), before);
    renameSync(file, `${file}b`);
    assert.notDeepEqual(tree(dir), before, 'another name');
    renameSync(`${file}b`, file);
    mkdirSync(join(dir, 'Tokens'));
    assert.notDeepEqual(tree(dir), before, 'a new empty folder');
  }));

// ---- walk.yml's docs-only rule

/** The `diff` step of a workflow: its env lines, and its script. */
function diffStep(name) {
  const lines = workflow(name).split('\n');
  const at = lines.findIndex((l) => l.trim() === '- id: diff');
  const run = lines.findIndex((l, i) => i > at && l === '        run: |');
  assert.ok(at > 0 && run > at, `${name} has a diff step`);
  const script = [];
  for (let i = run + 1; lines[i]?.startsWith('          '); i++) script.push(lines[i].slice(10));
  return { env: lines.slice(at + 1, run), script };
}

test('FR-UPD-24 walk.yml and ci.yml share one docs-only rule', () => {
  const ci = diffStep('ci.yml');
  const walk = diffStep('walk.yml');
  assert.deepEqual(walk.env, ci.env);
  assert.ok(walk.script.some((l) => l.includes('code=false')));
  // ci.yml's script goes on with its own outputs.
  assert.deepEqual(walk.script, ci.script.slice(0, walk.script.length));
  assert.ok(!ci.script.slice(walk.script.length).some((l) => l.includes('code=')));
});

test('BL-78 the walks build with the variables of the ci.yml job whose cache they restore', () => {
  // rust-cache puts CARGO_* into its key, so another value would start every walk cold.
  const cargoEnv = (name) => {
    const text = workflow(name);
    const job = text.slice(text.indexOf('\n  windows:\n')).split('\n    steps:\n')[0];
    return [text.split('\njobs:\n')[0], job].map((t) => t.match(/^ +CARGO_\w+: .+$/gm));
  };
  const [top, job] = cargoEnv('ci.yml');
  assert.ok(top.length && job.length);
  assert.deepEqual(cargoEnv('walk.yml'), [top, job]);
});

test('FR-UPD-24 only a docs-only push to main skips the walks', () => {
  const text = workflow('walk.yml');
  // `push` to main and nothing that gives a run to another commit; branches use another file.
  assert.match(
    text,
    /\non:\n {2}push:\n {4}branches: \[main\]\n {2}workflow_dispatch:\n {2}workflow_call:\n\n/,
  );
  assert.ok(!/^concurrency:/m.test(text));
  assert.match(
    text,
    /\n {4}if: needs\.changes\.outputs\.code == 'true' \|\| github\.ref != 'refs\/heads\/main'\n/,
  );
  assert.match(workflow('walk-branch.yml'), /branches-ignore: \[main\]/);

  const dir = mkdtempSync(join(tmpdir(), 'pf-walk-rule-'));
  try {
    const git = (...args) => {
      const r = spawnSync(
        'git',
        ['-c', 'user.name=walk', '-c', 'user.email=none', '-c', 'commit.gpgsign=false', ...args],
        { cwd: dir, encoding: 'utf8' },
      );
      assert.equal(r.status, 0, r.stderr);
      return r.stdout.trim();
    };
    const commit = (...files) => {
      for (const f of files) {
        mkdirSync(dirname(join(dir, f)), { recursive: true });
        writeFileSync(join(dir, f), `${Math.random()}`);
      }
      git('add', '-A');
      git('commit', '-qm', files.join(' '));
      return git('rev-parse', 'HEAD');
    };
    const rule = (REF, BEFORE) => {
      const out = join(dir, '.git', 'output');
      writeFileSync(out, '');
      // As the runner starts a `run:` step.
      const r = spawnSync('bash', ['-e', '-c', diffStep('walk.yml').script.join('\n')], {
        cwd: dir,
        env: { ...process.env, REF, BEFORE, GITHUB_OUTPUT: out },
        encoding: 'utf8',
      });
      assert.equal(r.status, 0, r.stderr);
      return readFileSync(out, 'utf8').trim();
    };
    git('init', '-q');
    const first = commit('app/a.ts');
    git('update-ref', 'refs/remotes/origin/main', first);
    const docs = commit('docs/a.md', 'docs/pic.png', 'README.md');
    assert.equal(rule('main', first), 'code=false');
    const code = commit('app/b.ts', 'docs/b.md');
    assert.equal(rule('main', docs), 'code=true');
    commit('docs/c.md');
    assert.equal(rule('main', code), 'code=false');
    assert.equal(rule('main', first), 'code=true', 'a docs commit on top of code in one push');
    assert.equal(rule('main', ''), 'code=true', 'started by hand');
    assert.equal(rule('main', '0'.repeat(40)), 'code=true', 'no commit before it');
    assert.equal(rule('main', 'f'.repeat(40)), 'code=true', 'an unknown commit before it');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
