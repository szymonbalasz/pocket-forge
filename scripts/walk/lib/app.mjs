// Starts the debug app for a walk and attaches Playwright to its page over CDP (Windows only).
//
// The CDP port has to reach WebView2 as a browser argument. An elevated app ignores the
// environment variable and the HKCU policy (R155), and GitHub's Windows runner is elevated, so
// there the port goes through the HKLM policy. Writing that key is allowed on a GitHub runner
// only; elsewhere the environment variable is used, which works from a normal terminal.
import { spawn, spawnSync } from 'node:child_process';
import { closeSync, existsSync, mkdirSync, openSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';

import { portFree, root } from '../../lib/env.mjs';

const EXE = 'pocket-forge.exe';
export const APP = join(root, 'target', 'debug', EXE);
const POLICY = String.raw`HKLM\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments`;
export const onRunner = () => process.env.GITHUB_ACTIONS === 'true';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export function powershell(command) {
  const r = spawnSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', command], {
    encoding: 'utf8',
  });
  return {
    ok: r.status === 0,
    out: (r.stdout ?? '').trim(),
    err: (r.stderr ?? '').trim(),
  };
}

/** The runner's screen is 1024 × 768 and Windows clips the window to it. Asks for a normal one
 *  (runner only: it would change a person's desktop) and returns the size in use. */
export function prepareScreen() {
  if (onRunner())
    powershell('Set-DisplayResolution -Width 1920 -Height 1080 -Force -ErrorAction Stop');
  return powershell(
    'Add-Type -AssemblyName System.Windows.Forms; $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; "$($b.Width) x $($b.Height)"',
  ).out;
}

/** Command lines of the WebView2 browser processes that use this profile folder. */
function browsers(profile) {
  const all = powershell(
    `Get-CimInstance Win32_Process -Filter "name='msedgewebview2.exe'" | ? { $_.CommandLine -notlike '*--type=*' } | % { $_.CommandLine }`,
  ).out;
  return all.split(/\r?\n/).filter((l) => l.toLowerCase().includes(profile.toLowerCase()));
}

function setPolicy(value) {
  const args = value
    ? ['add', POLICY, '/v', EXE, '/t', 'REG_SZ', '/d', value, '/f']
    : ['delete', POLICY, '/v', EXE, '/f'];
  const r = spawnSync('reg', args, { encoding: 'utf8' });
  if (value && r.status !== 0) throw new Error(`can't write the WebView2 policy: ${r.stderr}`);
}

/** One walk's app: its own empty data and library folders, kept over restarts. `env` is the walk's
 *  own environment; a variable set to `undefined` there is left out (`spawn` skips it), also when
 *  this process has it. */
export class App {
  constructor(dir, env = {}) {
    this.dir = dir;
    this.data = join(dir, 'data');
    this.library = join(dir, 'library');
    this.profile = join(dir, 'webview2');
    this.shellLog = join(dir, 'shell.log');
    this.env = env;
    this.starts = 0;
    this.child = null;
    this.browser = null;
    this.page = null;
    for (const d of [this.data, this.library]) mkdirSync(d, { recursive: true });
  }

  /** The app's stderr of every start so far. */
  stderr() {
    return Array.from({ length: this.starts }, (_, i) => {
      const f = join(this.dir, `stderr-${i + 1}.log`);
      return `--- start ${i + 1}\n${existsSync(f) ? readFileSync(f, 'utf8') : ''}`;
    }).join('\n');
  }

  /** Starts the app and waits for its page. `env` adds to the walk's environment. */
  async start(env = {}) {
    if (this.child) throw new Error('the app is already running');
    let port = 9320;
    while (!(await portFree(port))) port++;
    const flag = `--remote-debugging-port=${port}`;
    const childEnv = {
      ...process.env,
      PF_DATA_DIR: this.data,
      PF_LIBRARY_DIR: this.library,
      PF_PROVIDER: 'fake',
      PF_SHELL_LOG: this.shellLog,
      WEBVIEW2_USER_DATA_FOLDER: this.profile,
      ...this.env,
      ...env,
    };
    delete childEnv.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS;
    if (onRunner()) setPolicy(flag);
    else childEnv.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = flag;

    const log = openSync(join(this.dir, `stderr-${++this.starts}.log`), 'w');
    this.exit = null;
    const child = spawn(APP, [], {
      env: childEnv,
      stdio: ['ignore', log, log],
    });
    closeSync(log);
    this.child = child;
    child.on('exit', (code, signal) => (this.exit = { code, signal }));
    child.on('error', (e) => (this.exit = { code: null, error: e.message }));

    const deadline = Date.now() + 90_000;
    for (;;) {
      if (this.exit) throw new Error(`the app exited at start: ${JSON.stringify(this.exit)}`);
      try {
        const v = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
        this.webview = v.Browser;
        break;
      } catch {
        if (Date.now() > deadline)
          throw new Error(
            `nothing answers on the CDP port ${port}. WebView2 runs with: ${browsers(this.profile).join('\n') || '(not running)'}`,
          );
        await sleep(200);
      }
    }
    const { chromium } = createRequire(join(root, 'app', 'package.json'))('@playwright/test');
    this.browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, {
      timeout: 30_000,
    });
    while (!(this.page = this.browser.contexts()[0]?.pages()[0])) {
      if (Date.now() > deadline) throw new Error('attached to WebView2, but there is no page');
      await sleep(100);
    }
    this.page.setDefaultTimeout(20_000);
    await this.page.getByTestId('app-shell').waitFor();
    return this.page;
  }

  /** Closes the window as its X does (a WM_CLOSE to the main window), so the app's close guards
   *  run, and waits for the app and its browser process to end. */
  async quit() {
    const { child } = this;
    const t0 = Date.now();
    const sent = powershell(`(Get-Process -Id ${child.pid}).CloseMainWindow()`);
    if (sent.out !== 'True')
      throw new Error(`the window took no close request: ${sent.out} ${sent.err}`);
    while (!this.exit) {
      if (Date.now() - t0 > 30_000)
        throw new Error('the app did not exit within 30 s of the close');
      await sleep(100);
    }
    const seconds = (Date.now() - t0) / 1000;
    const { exit } = this;
    await this.#detach();
    return { ...exit, seconds };
  }

  /** Ends whatever still runs. For the end of a walk; never a step. */
  async kill() {
    if (this.child && !this.exit)
      spawnSync('taskkill', ['/PID', String(this.child.pid), '/T', '/F'], {
        stdio: 'ignore',
      });
    if (this.child) await this.#detach();
  }

  async #detach() {
    await this.browser?.close().catch(() => undefined);
    if (onRunner()) setPolicy(null);
    this.child = this.browser = this.page = null;
    // The next start must not join this one's browser process.
    for (let i = 0; browsers(this.profile).length; i++) {
      if (i > 20) throw new Error('WebView2 still runs after the app ended');
      await sleep(250);
    }
  }
}
