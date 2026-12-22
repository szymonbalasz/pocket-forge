// The step runner of the app walkthroughs (docs/guides/walkthrough.md). Pure: the screenshot,
// the failure evidence and the clock are passed in, so `node --test` covers it without an app.
//
// A walk is `{ title, steps: [step(name, run, options)] }`. Steps run in order and share one
// `w`. The first failure ends the walk; the steps after it are reported as not run. There are no
// retries. A step that checked nothing fails: a screenshot alone proves nothing.
import { isDeepStrictEqual } from 'node:util';

/** `dialog: true`: the step replaces a native file dialog's answer (marked in the summary). */
export const step = (name, run, { dialog = false } = {}) => ({
  name,
  run,
  dialog,
});

const show = (v) => {
  const s = typeof v === 'string' ? JSON.stringify(v) : (JSON.stringify(v) ?? String(v));
  return s.length > 300 ? `${s.slice(0, 300)}…` : s;
};

export const slug = (name) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '')
    .slice(0, 50)
    .replace(/-$/, '');

/** The checks a step makes. Each one that passes is recorded; one that fails throws. */
export function checker({
  now = Date.now,
  sleep = (ms) => new Promise((r) => setTimeout(r, ms)),
} = {}) {
  let passed = [];
  const self = {
    /** The checks since the last call. */
    take() {
      const out = passed;
      passed = [];
      return out;
    },
    /** `value` is truthy. */
    ok(what, value) {
      if (!value) throw new Error(`${what}: got ${show(value)}`);
      passed.push(what);
      return value;
    },
    /** `got` equals `want`, deeply. */
    eq(what, got, want) {
      if (!isDeepStrictEqual(got, want))
        throw new Error(`${what}: got ${show(got)}, expected ${show(want)}`);
      passed.push(what);
      return got;
    },
    /** Reads until `test` accepts the value (a plain `test` means "equals it"). The app works in
     *  the background, so a walk waits for a state; it never does an action twice. */
    async until(what, read, test = Boolean, { timeout = 20_000, every = 100 } = {}) {
      const accept = typeof test === 'function' ? test : (v) => isDeepStrictEqual(v, test);
      const end = now() + timeout;
      for (;;) {
        let value;
        let error = null;
        try {
          value = await read();
          if (accept(value)) {
            passed.push(what);
            return value;
          }
        } catch (e) {
          error = e;
        }
        if (now() >= end) {
          const wanted = typeof test === 'function' ? '' : `, expected ${show(test)}`;
          throw new Error(
            `${what}: not within ${timeout / 1000} s (${error ? error.message : `last: ${show(value)}${wanted}`})`,
          );
        }
        await sleep(every);
      }
    },
  };
  return self;
}

/**
 * Runs one walk. `w` is what the steps get; `w.check` must be a {@link checker}.
 * `shot(file)` saves a screenshot, `evidence()` saves what a failure needs. Neither can hide the
 * step's own error. Returns the walk's part of result.json.
 */
export async function runWalk(walk, w, { shot, evidence, now = Date.now, log = () => {} }) {
  const result = { title: walk.title, ok: true, seconds: 0, steps: [] };
  const started = now();
  for (const [i, s] of walk.steps.entries()) {
    const row = {
      name: s.name,
      status: 'not run',
      seconds: 0,
      checks: [],
      dialog: s.dialog,
    };
    result.steps.push(row);
    if (!result.ok) continue;
    const t0 = now();
    w.check.take();
    try {
      await s.run(w);
      row.checks = w.check.take();
      if (!row.checks.length) throw new Error('the step checked nothing');
      row.status = 'passed';
    } catch (e) {
      row.checks.push(...w.check.take());
      row.status = 'failed';
      row.error = e.message;
      result.ok = false;
    }
    row.seconds = Number(((now() - t0) / 1000).toFixed(1));
    const file = `${String(i + 1).padStart(2, '0')}-${slug(s.name)}.png`;
    try {
      await shot(file);
      row.screenshot = file;
    } catch (e) {
      row.screenshot_error = e.message;
      // Every step has a screenshot; one that can't be taken is a finding, not a detail.
      if (result.ok) {
        row.status = 'failed';
        row.error = `no screenshot: ${e.message}`;
        result.ok = false;
      }
    }
    if (row.status === 'failed') {
      try {
        await evidence();
      } catch (e) {
        row.evidence_error = e.message;
      }
    }
    log(`${row.status === 'passed' ? '✔' : '✖'} ${s.name} (${row.seconds} s)`);
    for (const c of row.checks) log(`    · ${c}`);
    if (row.error) log(`    ${row.error}`);
  }
  result.seconds = Number(((now() - started) / 1000).toFixed(1));
  return result;
}
