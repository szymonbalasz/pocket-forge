// What the walks share on the page. Input goes through Playwright's mouse, keyboard and locator
// actions only: no dispatchEvent, no element.click(), no handler called through evaluate.
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, realpathSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';

import { decodePng } from '../../lib/png.mjs';

export const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'));
export const sha256 = (path) =>
  `sha256:${createHash('sha256').update(readFileSync(path)).digest('hex')}`;
export const filesIn = (dir) => (existsSync(dir) ? readdirSync(dir).sort() : []);

/** Whether `path` is an existing folder or file below `dir`, with links followed. */
export function isInside(dir, path) {
  if (!isAbsolute(path) || !existsSync(path)) return false;
  const way = relative(realpathSync(dir), realpathSync(path));
  return way !== '' && way !== '..' && !way.startsWith(`..${sep}`) && !isAbsolute(way);
}

/** Everything below `dir`: a folder as `name/`, a file with its size and hash. */
export const tree = (dir) =>
  readdirSync(dir, { recursive: true, withFileTypes: true })
    .map((e) => {
      const path = join(e.parentPath, e.name);
      const name = relative(dir, path).replaceAll(sep, '/');
      if (e.isDirectory()) return `${name}/`;
      const bytes = readFileSync(path);
      return `${name} ${bytes.length} ${createHash('sha256').update(bytes).digest('hex')}`;
    })
    .sort();

/** The page's helpers, bound to the running app (a restart makes a new page). */
export class Ui {
  constructor(app, check) {
    this.app = app;
    this.check = check;
  }

  get page() {
    return this.app.page;
  }

  id(testId) {
    return this.page.getByTestId(testId);
  }

  text(testId) {
    return this.id(testId).innerText();
  }

  attr(testId, name) {
    return this.id(testId).getAttribute(name);
  }

  /** Opens the select `testId` and clicks its option `value`. */
  async choose(testId, value) {
    await this.id(testId).click();
    await this.page.locator(`[data-testid="${testId}-option"][data-record-id="${value}"]`).click();
  }

  /** The next open dialog answers `paths` instead of showing (a native dialog is outside the
   *  page). Only that one answer is replaced, once; the click that asks for it is real. */
  async answerOpenDialog(paths) {
    await this.page.evaluate((answer) => {
      const real = window.fetch;
      window.__walkDialogs = [];
      window.fetch = function (input, init) {
        const url = String(input?.url ?? input);
        if (!url.includes('plugin%3Adialog%7Copen')) return real.call(window, input, init);
        window.fetch = real;
        const body = init?.body;
        window.__walkDialogs.push(
          typeof body === 'string' ? body : new TextDecoder().decode(body ?? new Uint8Array()),
        );
        return Promise.resolve(
          new Response(JSON.stringify(answer), {
            headers: {
              'Content-Type': 'application/json',
              'Tauri-Response': 'ok',
            },
          }),
        );
      };
    }, paths);
  }

  /** What the app asked the replaced dialog for. */
  dialogRequests() {
    return this.page.evaluate(() => window.__walkDialogs.map((b) => JSON.parse(b)));
  }

  /** Drags with the left button through `points` (page px). */
  async drag(points) {
    const [first, ...rest] = points;
    await this.page.mouse.move(first.x, first.y);
    await this.page.mouse.down();
    for (const p of rest) await this.page.mouse.move(p.x, p.y, { steps: 12 });
    await this.page.mouse.up();
  }

  // ---- the canvas. The build has no test hook, so its geometry comes from the screen.

  async stage() {
    const b = await this.id('edt-canvas-stage').boundingBox();
    return { x: b.x, y: b.y, w: b.width, h: b.height };
  }

  /** Shows the whole map and returns image px → page px (the maths of FR-EDT-01). */
  async fit(image) {
    await this.id('edt-view-fit').click();
    const s = await this.stage();
    const scale = Math.min(s.w / image.w, s.h / image.h);
    const percent = `${Math.round(scale * 100)} %`;
    await this.check.until(`Fit shows ${percent}`, () => this.text('edt-view-zoom'), percent);
    const x0 = s.x + (s.w - image.w * scale) / 2;
    const y0 = s.y + (s.h - image.h * scale) / 2;
    return { scale, at: (x, y) => ({ x: x0 + x * scale, y: y0 + y * scale }) };
  }

  /** The screen's pixels in a page rect. The mouse goes off the canvas first, so no brush ring
   *  or tooltip is in the picture. */
  async pixels({ x, y, w, h }) {
    await this.page.mouse.move(2, 2);
    const clip = {
      x: Math.round(x),
      y: Math.round(y),
      width: Math.round(w),
      height: Math.round(h),
    };
    return decodePng(await this.page.screenshot({ clip }), 'screenshot');
  }

  /** The canvas pixels once two pictures in a row are the same (tiles and layers load late). */
  async settled(rect) {
    let last = null;
    return this.check.until(
      'the canvas is still',
      async () => {
        const next = await this.pixels(rect);
        const same = last?.rgb.equals(next.rgb);
        last = next;
        return same ? next : null;
      },
      Boolean,
      { every: 250 },
    );
  }

  // ---- steps both walks need

  /** + New → From image… in the open section of Home, with the dialog's answer replaced. */
  async create(files) {
    const { check } = this;
    await check.until('the section is empty', () => this.id('prj-home-empty').isVisible());
    await this.answerOpenDialog(files);
    await this.id('prj-home-new').click();
    await this.id('prj-home-new-image').click();
    await check.until(
      'the app asked for images, several allowed',
      async () =>
        (await this.dialogRequests()).map((r) => [r.options.multiple, r.options.directory]),
      [[true, false]],
    );
    await check.until(
      `${files.length} new on Home`,
      () => this.id('prj-home-card').count(),
      files.length,
    );
  }

  /** Creates the walk's first map. Returns its folder. */
  async newMap(source, name) {
    const { check } = this;
    await check.until('Home shows Maps', () => this.text('prj-home-title'), 'Maps');
    await this.create([source]);
    const dir = join(this.app.library, 'Maps', name);
    check.ok('project.json is on disk', existsSync(join(dir, 'project.json')));
    return dir;
  }

  /** Opens the project from its card on Home and waits until the map is drawn. */
  async openMap(name) {
    const { check } = this;
    const card = this.id('prj-home-card').filter({ hasText: name });
    await card.getByRole('button').first().click();
    await check.until(
      'the project panel names it',
      () => this.text('prj-panel-name'),
      (t) => t.includes(name),
    );
    await check.until(
      'the map is drawn',
      () => this.attr('edt-canvas-stage', 'data-image-loaded'),
      'true',
    );
  }

  /** `R`, then a box around `rect` (image px). Returns the region the app made of it. */
  async drawRegion(image, rect) {
    const { check } = this;
    const view = await this.fit(image);
    await this.page.keyboard.press('r');
    await check.until(
      'the region tool is on',
      () => this.attr('edt-toolbar-region', 'aria-pressed'),
      'true',
    );
    await this.drag([view.at(rect.x, rect.y), view.at(rect.x + rect.w, rect.y + rect.h)]);
    const [x, y, w, h] = (
      await check.until('a region is drawn', () => this.attr('edt-region-box', 'data-rect'))
    )
      .split(',')
      .map(Number);
    const slack = Math.ceil(2 / view.scale);
    check.ok(
      `the region ${x},${y} ${w}×${h} is the box that was dragged (± ${slack} px)`,
      [x - rect.x, y - rect.y, x + w - rect.x - rect.w, y + h - rect.y - rect.h].every(
        (d) => Math.abs(d) <= slack,
      ),
    );
    return { x, y, w, h };
  }

  /** `B`, then strokes over the middle of `region`. */
  async paint(image, region) {
    const view = await this.fit(image);
    await this.page.keyboard.press('b');
    await this.check.until(
      'the brush is on',
      () => this.attr('edt-toolbar-brush', 'aria-pressed'),
      'true',
    );
    const x0 = region.x + region.w * 0.25;
    const x1 = region.x + region.w * 0.75;
    const y = (f) => region.y + region.h * f;
    await this.drag([
      view.at(x0, y(0.35)),
      view.at(x1, y(0.35)),
      view.at(x1, y(0.6)),
      view.at(x0, y(0.6)),
    ]);
  }

  /** Generate → the confirm dialog (limits on the first job) → the job's results. `panel` is
   *  `rgn` (Region edit) or `gen` (New image). */
  async generate({ limits, panel = 'rgn' }) {
    const { check } = this;
    const items = this.id('rgn-tracker-item');
    const jobs = () => items.evaluateAll((all) => all.map((e) => e.dataset.recordId));
    const before = await jobs();
    await check.until(
      'there is an estimate',
      () => this.attr(`${panel}-panel-estimate`, 'data-status'),
      'ready',
    );
    await this.id(`${panel}-panel-submit`).click();
    await check.until('the app asks before it spends', () => this.id('rgn-confirm').isVisible());
    if (limits) {
      check.eq(
        'the first job asks for the spend limits',
        await this.id('rgn-confirm-ok').isDisabled(),
        true,
      );
      await this.id('rgn-confirm-cap').fill(String(limits.cap));
      await this.id('rgn-confirm-threshold').fill(String(limits.threshold));
    }
    const estimate = await this.text('rgn-confirm-estimate');
    await this.id('rgn-confirm-ok').click();
    await check.until('the dialog closed', async () => !(await this.id('rgn-confirm').isVisible()));
    const [job] = await check.until(
      'the job is in the tracker',
      async () => (await jobs()).filter((id) => !before.includes(id)),
      (added) => added.length === 1,
    );
    await check.until(
      'the job is done',
      () => items.and(this.page.locator(`[data-record-id="${job}"]`)).getAttribute('data-state'),
      'fetched',
      { timeout: 60_000 },
    );
    return estimate;
  }

  /** Waits for the state on disk to be the one on screen: saved, mask included. */
  async saved() {
    const { check } = this;
    await check.until(
      'the mask is saved',
      () => this.attr('edt-mask-status', 'data-state'),
      'saved',
    );
    await check.until(
      'the project is saved',
      () => this.attr('prj-status-save', 'data-state'),
      (s) => s === 'saved' || s === 'unchanged',
    );
  }

  /** Quits through the window's close and checks that the app ended by itself. */
  async quit() {
    const { check } = this;
    const end = await this.app.quit();
    check.eq('the app exits with code 0', end.code, 0);
    check.ok(
      `it closed by itself, not by its 10 s deadline (${end.seconds.toFixed(1)} s)`,
      end.seconds < 8,
    );
    check.ok('nothing had to force the close', !/closing anyway/.test(this.app.stderr()));
  }
}
