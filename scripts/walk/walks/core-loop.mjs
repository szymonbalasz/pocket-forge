// The core loop: the MVP scenario of docs/vision.md, steps 1 to 7, on a generated map.
import { copyFileSync, existsSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';

import { readPng } from '../../lib/png.mjs';
import { typicalMap } from '../lib/fixture.mjs';
import { diffAround, differing, everyOther, locate } from '../lib/pixels.mjs';
import { step } from '../lib/steps.mjs';
import { filesIn, readJson, sha256 } from '../lib/ui.mjs';

const NAME = 'Old mine';
const PROMPT = 'A kitchen with a stone floor and a hearth';
/** Typed after the accept, which empties the prompt: the draft that a restart must keep. */
const NEXT = 'Barrels along the north wall';
/** The generated map's small room (rock around a floor of 5 × 3 squares), with some rock. */
const ROOM = { x: 120, y: 1940, w: 390, h: 250 };

const manifest = (w) => readJson(join(w.state.dir, 'project.json'));

const mask = (w, id) => readPng(join(w.state.dir, '.pforge', 'masks', `${id}.png`));
/** Its fully painted pixels. */
const white = (png) => png.rgb.filter((v) => v === 255).length / 3;

/** The screen rect of the region at Fit. */
async function regionRect(w) {
  const { ui, state } = w;
  const view = await ui.fit(state.image);
  const a = view.at(state.region.x, state.region.y);
  return {
    ...a,
    w: state.region.w * view.scale,
    h: state.region.h * view.scale,
  };
}

/** The image px at the top left of a 300 px square in the middle of the canvas, at 100 %. */
async function middle(w, guess) {
  const s = await w.ui.stage();
  const rect = {
    x: Math.round(s.x + s.w / 2) - 150,
    y: Math.round(s.y + s.h / 2) - 150,
    w: 300,
    h: 300,
  };
  return w.check.until(
    'the screen shows the map pixel for pixel',
    async () => locate(await w.ui.pixels(rect), w.state.source, guess),
    Boolean,
    { every: 250 },
  );
}

/** The canvas around the map (`--pf-bg-0`). The darkest rock on the map is 40, 40, 40. */
const SURROUND = [0x1b, 0x1b, 0x1b];

/** Where the map is on a picture of the canvas: the box around every pixel that isn't surround. */
function mapOn({ width, height, rgb }) {
  let [left, top, right, bottom] = [width, height, 0, 0];
  for (let y = 0, i = 0; y < height; y++)
    for (let x = 0; x < width; x++, i += 3) {
      if (SURROUND.every((v, c) => Math.abs(rgb[i + c] - v) <= 4)) continue;
      left = Math.min(left, x);
      right = Math.max(right, x + 1);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y + 1);
    }
  return { left, top, right, bottom };
}

export default {
  title: 'Core loop: open, mask, generate, accept, reopen, export',
  steps: [
    step(
      'Create a project from a map image',
      async (w) => {
        const { app, check, ui, state } = w;
        const file = join(w.dir, `${NAME}.png`);
        copyFileSync(typicalMap(), file);
        state.source = readPng(file);
        state.image = { w: state.source.width, h: state.source.height };
        state.hash = sha256(file);
        await app.start();
        w.environment.window = await app.page.evaluate(
          () => `${innerWidth} x ${innerHeight} at scale ${devicePixelRatio}`,
        );
        state.dir = await ui.newMap(file, NAME);
        const { original } = manifest(w);
        state.original = join(state.dir, original.file);
        check.eq('the project holds a copy of the file', sha256(state.original), state.hash);
        check.eq(
          'and knows its hash and size',
          [original.content_hash, original.width, original.height],
          [state.hash, state.image.w, state.image.h],
        );
      },
      { dialog: true },
    ),

    step('Open it and look at it at 100 %', async (w) => {
      const { check, ui, state } = w;
      await ui.openMap(NAME);
      await ui.fit(state.image);
      await ui.id('edt-view-actual').click();
      await check.until('the zoom reads 100 %', () => ui.text('edt-view-zoom'), '100 %');
      state.at = await middle(w, {
        x: Math.round(state.image.w / 2) - 150,
        y: Math.round(state.image.h / 2) - 150,
      });
    }),

    step('Pan by dragging, zoom with the wheel', async (w) => {
      const { app, check, ui, state } = w;
      const s = await ui.stage();
      const c = { x: Math.round(s.x + s.w / 2), y: Math.round(s.y + s.h / 2) };
      await app.page.keyboard.press('h');
      await ui.drag([c, { x: c.x - 160, y: c.y + 90 }]);
      const at = await middle(w, { x: state.at.x + 160, y: state.at.y - 90 });
      check.eq('the map moved with the mouse, to the pixel', at, {
        x: state.at.x + 160,
        y: state.at.y - 90,
      });
      await app.page.mouse.move(c.x, c.y);
      await app.page.mouse.wheel(0, -400);
      await check.until('four notches zoom to 200 %', () => ui.text('edt-view-zoom'), '200 %');
      // At 200 % every second screen pixel is one map pixel. The one under the mouse stayed.
      await check.until(
        'the point under the mouse stayed put',
        async () => {
          const shot = await ui.pixels({
            x: c.x - 150,
            y: c.y - 150,
            w: 300,
            h: 300,
          });
          return locate(
            everyOther(shot),
            state.source,
            { x: at.x + 75, y: at.y + 75 },
            { radius: 1 },
          );
        },
        Boolean,
        { every: 250 },
      );
    }),

    step('Draw a region over one room', async (w) => {
      const { check, ui, state } = w;
      state.region = await ui.drawRegion(state.image, ROOM);
      await check.until(
        'the panel shows its size',
        () => ui.text('rgn-panel-size'),
        `${state.region.w} × ${state.region.h} px`,
      );
      await check.until('and asks for a mask', () => ui.id('rgn-panel-mask-hint').isVisible());
    }),

    step('Paint a mask, erase, undo and redo', async (w) => {
      const { app, check, ui, state } = w;
      const { keyboard } = app.page;
      const rect = await regionRect(w);
      await keyboard.press('b');
      const empty = await ui.settled(rect);
      const size = Number(await ui.attr('edt-toolbar-size', 'data-value'));
      for (let i = 0; i < 3; i++) await keyboard.press(']');
      check.ok(
        '] makes the brush bigger',
        Number(await ui.attr('edt-toolbar-size', 'data-value')) > size,
      );
      await ui.paint(state.image, state.region);
      const looks = (what, test) => check.until(what, () => ui.pixels(rect), test, { every: 250 });
      await looks('the mask shows on the map', (p) => differing(empty, p) > 500);
      const painted = await ui.settled(rect);
      await keyboard.press('e');
      const y = rect.y + rect.h * 0.35;
      await ui.drag([
        { x: rect.x + rect.w * 0.4, y },
        { x: rect.x + rect.w * 0.6, y },
      ]);
      await looks('the eraser takes some of it away', (p) => differing(painted, p) > 50);
      await keyboard.press('Control+z');
      await looks('undo brings back what was erased', (p) => differing(p, painted) === 0);
      await keyboard.press('Control+z');
      await looks('undo again takes the stroke away', (p) => differing(p, empty) === 0);
      await keyboard.press('Control+Shift+z');
      await looks('redo paints it again', (p) => differing(p, painted) === 0);

      await ui.saved();
      const { draft } = manifest(w);
      check.eq('the draft on disk has the region', draft.region.inner, state.region);
      const saved = mask(w, draft.mask_id);
      check.eq(
        'its mask has the size of the region',
        [saved.width, saved.height],
        [state.region.w, state.region.h],
      );
      const count = white(saved);
      check.ok(
        'part of it is painted, not all',
        count > 0 && count < saved.width * saved.height * 0.9,
      );
    }),

    step('Type a prompt and see the price', async (w) => {
      const { check, ui } = w;
      await ui.id('prm-block-prompt').fill(PROMPT);
      await check.until(
        'three candidates cost 3',
        () => ui.attr('rgn-panel-estimate', 'data-cost'),
        '3',
      );
      await check.until('Generate is ready', () => ui.id('rgn-panel-submit').isEnabled());
    }),

    step('Confirm the spend and wait for the job', async (w) => {
      const { check, ui, state } = w;
      const estimate = await ui.generate({
        limits: { cap: 50, threshold: 10 },
      });
      check.ok(`the dialog names the price (${estimate})`, /\b3\b/.test(estimate));
      const m = manifest(w);
      check.eq('one job on disk', m.jobs.length, 1);
      const dir = join(state.dir, '.pforge', 'jobs', m.jobs[0].id);
      const job = readJson(join(dir, 'job.json'));
      check.eq('its state and prompt', [job.state, job.typed_prompt], ['fetched', PROMPT]);
      check.eq('it is for the region', job.region.inner, state.region);
      const sent = readPng(join(dir, 'region.png'));
      check.eq(
        'only the region and its margin were sent',
        [sent.width, sent.height],
        [job.fit.sent_w, job.fit.sent_h],
      );
      check.ok(
        'which is a small part of the map',
        sent.width < state.image.w / 2 && sent.height < state.image.h / 2,
      );
      check.eq('three results on disk', filesIn(join(state.dir, job.iteration.dir)).length, 3);
    }),

    step('Compare the candidates with the original', async (w) => {
      const { app, check, ui, state } = w;
      const { keyboard } = app.page;
      const items = ui.id('edt-picker-item');
      await check.until('the picker has three', () => items.count(), 3);
      const pick = async (n) => {
        await keyboard.press(String(n));
        await check.until(
          `key ${n} selects candidate ${n}`,
          () => items.nth(n - 1).getAttribute('aria-selected'),
          'true',
        );
      };
      await pick(1);
      const divider = ui.id('edt-compare-divider');
      await check.until('a divider splits before and after', () => divider.isVisible());
      const rect = await regionRect(w);
      const middleOf = async () => {
        const box = await divider.boundingBox();
        return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
      };
      const from = await middleOf();
      await ui.drag([from, { x: from.x - 15, y: from.y }]);
      await check.until(
        'it moves with the mouse, to the pixel',
        async () => (await middleOf()).x - from.x,
        (dx) => Math.abs(dx + 15) <= 1,
      );

      await ui.id('edt-compare-mode').click();
      await check.until(
        'Flip shows all of it',
        () => ui.attr('edt-compare-mode', 'data-mode'),
        'flip',
      );
      await keyboard.down('\\');
      const before = await ui.settled(rect);
      await keyboard.up('\\');
      const looks = (what, test) => check.until(what, () => ui.pixels(rect), test, { every: 250 });
      const first = await looks(
        'candidate 1 differs from before',
        (p) => differing(p, before) > 500,
      );
      await pick(2);
      await looks(
        'candidate 2 differs from both',
        (p) => differing(p, before) > 500 && differing(p, first) > 500,
      );
      const second = await ui.settled(rect);
      await keyboard.down('\\');
      await looks('holding \\ shows before', (p) => differing(p, before) === 0);
      await keyboard.up('\\');
      await looks('letting go shows candidate 2', (p) => differing(p, second) === 0);
    }),

    step('Accept candidate 2', async (w) => {
      const { check, ui, state } = w;
      await ui.id('edt-picker-accept').click();
      await check.until(
        'the tracker marks it accepted',
        () => ui.attr('rgn-tracker-item', 'data-accepted'),
        'true',
      );
      const m = await check.until(
        'a patch layer is on disk',
        () => manifest(w),
        (x) => x.layers.length === 2,
      );
      const patch = m.layers[1];
      check.eq(
        'it is candidate 2',
        [patch.kind, patch.candidate_id],
        ['patch', m.candidates[1].id],
      );
      const { rect } = patch;
      const { x, y, w: rw, h: rh } = state.region;
      check.ok(
        'it lies inside the region',
        rect.x >= x && rect.y >= y && rect.x + rect.w <= x + rw && rect.y + rect.h <= y + rh,
      );
      check.eq('the original is untouched', sha256(state.original), state.hash);
      state.patch = rect;
    }),

    step('Type the next prompt and save', async (w) => {
      const { app, check, ui, state } = w;
      const prompt = ui.id('prm-block-prompt');
      await check.until('the accept emptied the prompt', () => prompt.inputValue(), '');
      await prompt.fill(NEXT);
      await app.page.keyboard.press('Control+s');
      const saved = await check.until(
        'Ctrl+S makes a revision',
        () => manifest(w),
        (m) => m.revisions.at(-1).reason === 'save',
      );
      check.eq('it is the current one', saved.head_revision, saved.revisions.at(-1).id);
      check.eq('the draft has the new prompt', saved.draft.final_prompt, NEXT);
    }),

    step('Paint a stroke and save at once', async (w) => {
      const { app, check, ui, state } = w;
      const before = manifest(w);
      const view = await ui.fit(state.image);
      await app.page.keyboard.press('b');
      const { x, y, w: rw, h: rh } = state.region;
      await ui.drag([view.at(x + rw * 0.1, y + rh * 0.2), view.at(x + rw * 0.1, y + rh * 0.8)]);
      await app.page.keyboard.press('Control+s');
      const saved = await check.until(
        'Ctrl+S makes one more revision',
        () => manifest(w),
        (m) => m.revisions.length > before.revisions.length,
      );
      check.eq('only one', saved.revisions.length, before.revisions.length + 1);
      const revision = readJson(
        join(state.dir, '.pforge', 'revisions', `${saved.head_revision}.json`),
      );
      check.ok('it points at a new mask', revision.draft.mask_id !== before.draft.mask_id);
      check.ok(
        'which has the stroke',
        white(mask(w, revision.draft.mask_id)) > white(mask(w, before.draft.mask_id)),
      );
      await ui.saved();
      state.saved = manifest(w);
      state.model = await ui.text('rgn-panel-model');
    }),

    step('Quit and start again', async (w) => {
      const { app, check, ui } = w;
      await ui.quit();
      await app.start();
      await check.until(
        'Home has the project, with one iteration',
        () => ui.text('prj-home-card'),
        (t) => t.includes(NAME) && /\b1 iteration\b/.test(t),
      );
    }),

    step('Everything is still there', async (w) => {
      const { check, ui, state } = w;
      await ui.openMap(NAME);
      check.eq(
        'the status says Mask saved at once',
        await ui.attr('edt-mask-status', 'data-state'),
        'saved',
      );
      const { region } = state;
      await check.until(
        'the region',
        () => ui.attr('edt-region-box', 'data-rect'),
        [region.x, region.y, region.w, region.h].join(),
      );
      await check.until('the prompt', () => ui.id('prm-block-prompt').inputValue(), NEXT);
      await check.until('the model', () => ui.text('rgn-panel-model'), state.model);
      await check.until(
        'the accepted iteration',
        () => ui.attr('rgn-tracker-item', 'data-accepted'),
        'true',
      );
      // FR-EDT-01, before anything clicks Fit. The tracker and the picker load after the map and
      // take their height from the canvas; the map must have followed (BL-83).
      await check.until(
        'the picker has the three candidates',
        () => ui.id('edt-picker-item').count(),
        3,
      );
      await check.until(
        'the whole map is on the canvas, centred, to a pixel',
        async () => {
          const s = await ui.stage();
          const { w: iw, h: ih } = state.image;
          const scale = Math.min(s.w / iw, s.h / ih);
          const [left, top] = [(s.w - iw * scale) / 2, (s.h - ih * scale) / 2];
          const fit = { left, top, right: left + iw * scale, bottom: top + ih * scale };
          return { fit, map: mapOn(await ui.pixels(s)) };
        },
        ({ fit, map }) => Object.keys(fit).every((side) => Math.abs(map[side] - fit[side]) <= 1),
        { every: 250 },
      );
      const now = manifest(w);
      const job = readJson(join(state.dir, '.pforge', 'jobs', now.jobs[0].id, 'job.json'));
      check.eq('the prompt of the accepted patch', job.typed_prompt, PROMPT);
      for (const part of [
        'original',
        'layers',
        'masks',
        'draft',
        'jobs',
        'candidates',
        'revisions',
        'head_revision',
      ])
        check.eq(`${part} on disk`, now[part], state.saved[part]);
    }),

    step('Export a PNG', async (w) => {
      const { app, check, ui, state } = w;
      await app.page.keyboard.press('Control+e');
      await check.until(
        'the plan is full resolution',
        () => ui.text('exp-panel-plan'),
        (t) => t.startsWith(`${state.image.w}×${state.image.h} · Full resolution`),
      );
      await check.until('Export is ready', () => ui.id('exp-panel-start').isEnabled());
      await ui.id('exp-panel-start').click();
      const shown = await check.until('the toast names the file', () =>
        ui.id('exp-toast-path').textContent(),
      );
      const file = join(state.dir, 'exports', basename(shown.replaceAll('\\', '/')));
      check.ok('it is in the project', existsSync(file));
      const got = readPng(file);
      check.eq('at the size of the map', [got.width, got.height], [state.image.w, state.image.h]);
      const { inside, outside } = diffAround(got, state.source, state.patch);
      check.eq('outside the patch every pixel equals the original', outside, 0);
      check.ok(`inside the patch ${inside} pixels changed`, inside > 1000);
    }),

    step('Right-click the map: Export as JPEG, Open in Explorer', async (w) => {
      const { check, ui, state } = w;
      const menu = async () => {
        await ui.id('edt-canvas-stage').click({ button: 'right', position: { x: 60, y: 60 } });
        await check.until('the menu opens', () => ui.id('edt-canvas-menu').isVisible());
      };
      await menu();
      await ui.id('edt-canvas-menu-export').click();
      await ui.id('edt-canvas-menu-export-jpeg').click();
      const toast = ui.page.locator('[data-testid="exp-toast"][data-source="menu"]');
      const shown = await check.until(
        'the toast names a .jpg',
        () => toast.getByTestId('exp-toast-path').textContent(),
        (t) => /\.jpg$/.test(t),
      );
      const jpeg = readFileSync(join(state.dir, 'exports', basename(shown.replaceAll('\\', '/'))));
      check.eq(
        'the file is a whole JPEG',
        [jpeg.toString('hex', 0, 2), jpeg.toString('hex', jpeg.length - 2)],
        ['ffd8', 'ffd9'],
      );
      await menu();
      await ui.id('edt-canvas-menu-reveal').click();
      await check.until(
        'Explorer would open the project folder',
        () => readFileSync(w.app.shellLog, 'utf8'),
        (t) => t.includes(NAME),
      );
    }),
  ],
};
