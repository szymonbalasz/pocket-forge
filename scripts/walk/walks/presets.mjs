// Token and item presets, and a token's creature size (token-item-presets §13, #79).
//
// Three projects: the token Ogre from a built-in preset, the token Wraith from a preset of the
// person's own with a reference pack, and the item Sword on a model with fewer choices. A fourth,
// Old goblin, was made before presets: the walk writes its folder before the app starts.
import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';

import { readPng } from '../../lib/png.mjs';
import { oldToken, swatchPack } from '../lib/fixture.mjs';
import { countPixels, imageOn } from '../lib/pixels.mjs';
import { step } from '../lib/steps.mjs';
import { filesIn, readJson } from '../lib/ui.mjs';

const TOP_DOWN = 'builtin:token-top-down';
const PORTRAIT = 'builtin:token-portrait';
const ICON = 'builtin:item-icon';
const ILLUSTRATION = 'builtin:item-illustration';
const SINGLE = 'builtin:token-single';
const NO_TEXT = 'builtin:no-text';
const PROMPT = 'an ogre with a club';
const PACK = 'Ink swatches';
const MINE = 'Ink tokens';
const OLD = {
  name: 'Old goblin',
  generate: {
    model_id: 'fake-gen-wh',
    controls: {},
    seed: null,
    size: { mode: 'ratio', aspect: '1:1', long_side: 512 },
    structure: null,
    references: null,
    typed_prompt: 'a goblin with a lantern',
  },
  settings: {
    grid: { mode: 'px', source_px_per_square: 128 },
    target_px_per_square: 64,
    format: 'webp',
    last: null,
  },
};

const project = (w, section, name) => readJson(join(w.app.library, section, name, 'project.json'));
const settings = (w) => readJson(join(w.app.data, 'settings.json'));
const label = (w) => w.ui.text('pre-row-select');
/** The label without the select's arrow. */
const labelled = (text) => (t) => t.replace('▾', '').trim() === text;
const target = (w) => w.ui.id('exp-panel-target-ppsq').inputValue();
const plan = (w) => w.ui.text('exp-panel-plan');

/** `o` without its nulls: null and absent mean the same in both records. */
const set = (o) => Object.fromEntries(Object.entries(o ?? {}).filter(([, v]) => v !== null));

/** All a preset may write: the New image draft (the references apart) and the export settings. */
function written(m) {
  const { references, ...draft } = set(m.draft?.generate);
  const { last, ...ex } = set(m.export);
  return { draft, packs: references?.packs ?? [], export: { ...ex, grid: set(ex.grid) } };
}

/** The ids of the ticked prompt helpers. */
const ticked = (w) =>
  w.ui.page
    .locator('[data-testid="prm-block-helper"][aria-pressed="true"]')
    .evaluateAll((all) => all.map((e) => e.dataset.recordId));

const helper = (w, id) =>
  w.ui.page.locator(`[data-testid="prm-block-helper"][data-record-id="${id}"]`);

/** The codes and texts of the preset row's notices. */
const notices = (w) =>
  w.ui.id('pre-row-notice').evaluateAll((all) => all.map((e) => [e.dataset.code, e.innerText]));

/** A rail section → + New → Generate new…, with the name typed where the focus is. */
async function openNew(w, section, name) {
  const { check, ui } = w;
  await ui.id(`prj-rail-${section.toLowerCase()}`).click();
  await check.until(`Home shows ${section}`, () => ui.text('prj-home-title'), section);
  await ui.id('prj-home-new').click();
  await ui.id('prj-home-new-generate').click();
  await check.until('the dialog offers a preset', () => ui.id('pre-new-select').isEnabled());
  await ui.page.keyboard.type(name);
  check.eq('the name has the focus', await ui.id('gen-new-name').inputValue(), name);
}

/** Create, then waits until the project is open with its preset applied. */
async function create(w, name, preset) {
  const { check, ui } = w;
  await ui.id('gen-new-ok').click();
  await check.until(
    'the project opens',
    () => ui.text('prj-panel-name'),
    (t) => t.includes(name),
  );
  await check.until('its Preset row names the preset', () => label(w), labelled(preset));
}

/** Opens a project from its card and goes to its New image tab. */
async function open(w, name) {
  const { check, ui } = w;
  await ui.id('prj-rail-tokens').click();
  await check.until('Home shows Tokens', () => ui.text('prj-home-title'), 'Tokens');
  await ui.id('prj-home-card').filter({ hasText: name }).getByRole('button').first().click();
  await check.until(
    `${name} opens`,
    () => ui.text('prj-panel-name'),
    (t) => t.includes(name),
  );
  await newImageTab(w);
}

async function newImageTab(w) {
  const { check, ui } = w;
  await ui.page.locator('[data-testid="gen-tab"][data-record-id="new-image"]').click();
  await check.until('the New image tab shows', () => ui.id('pre-row').isVisible());
}

/** Closes the project; Home comes back. */
async function close(w) {
  await w.ui.id('prj-panel-close').click();
  await w.check.until('Home is back', () => w.ui.id('prj-home-title').isVisible());
}

/** Ctrl+E, then waits until the panel is ready to export. */
async function openExport(w) {
  await w.ui.page.keyboard.press('Control+e');
  await w.check.until('the Export panel is ready', () => w.ui.id('exp-panel-start').isEnabled());
}

export default {
  title: 'Presets: a token and an item from a preset, a preset of your own, creature size',
  steps: [
    step('New token from Token, top-down, 2 squares a side', async (w) => {
      const { app, check, ui, state } = w;
      swatchPack(app.library, PACK);
      state.old = oldToken(app.library, OLD.name, OLD);
      await app.start();
      await openNew(w, 'Tokens', 'Ogre');
      check.eq(
        'the first built-in is chosen',
        labelled('Token, top-down')(await ui.text('pre-new-select')),
        true,
      );
      check.eq('and size 1', labelled('Small or Medium 1')(await ui.text('pre-new-size')), true);
      await ui.choose('pre-new-size', '2');
      await create(w, 'Ogre', 'Token, top-down');
      check.eq('2 helpers are ticked', await ticked(w), [SINGLE, NO_TEXT]);
      check.eq('1:1', labelled('1:1')(await ui.text('gen-size-aspect')), true);
      check.eq('1024 px', await ui.id('gen-size-long-side').inputValue(), '1024');
      check.eq(
        'one line says what was set',
        await ui.text('pre-row-summary'),
        '2 helpers · 1:1 · transparent · 140 px per square PNG',
      );
      check.eq('with no notice', await notices(w), []);
      const m = await check.until(
        'the label is on disk',
        () => project(w, 'Tokens', 'Ogre'),
        (x) => !!x.draft?.generate?.preset,
      );
      check.eq('with every value, and nothing else', written(m), {
        draft: {
          model_id: 'fake-gen-wh',
          controls: { background: 'transparent' },
          size: { mode: 'ratio', aspect: '1:1', long_side: 1024 },
          typed_prompt: '',
          prompt_helpers: [SINGLE, NO_TEXT],
          preset: { id: TOP_DOWN, name: 'Token, top-down', changed: false },
        },
        packs: [],
        export: {
          grid: { mode: 'px' },
          creature_size: 2,
          target_px_per_square: 140,
          format: 'png',
        },
      });
      check.eq('nothing was submitted', m.jobs, []);
      const { presets } = settings(w);
      check.eq('it is the last choice for tokens', presets.last, { token: TOP_DOWN });
      check.eq('and no preset is saved', presets.items ?? [], []);
    }),

    step('Pick the model and type the prompt', async (w) => {
      const { check, ui, state } = w;
      await ui.choose('gen-panel-model', 'fake-gen-wh');
      await ui.id('prm-block-prompt').fill(PROMPT);
      const background = ui.page.locator(
        '[data-testid="gen-control-input"][data-record-id="background"]',
      );
      await check.until(
        'the background is transparent',
        () => background.getByRole('combobox').innerText(),
        (t) => t.includes('transparent'),
      );
      await ui.id('prm-block-chars').click();
      const parts = await check.until(
        'the final prompt has the typed text and two helpers',
        () =>
          ui
            .id('prm-block-part')
            .evaluateAll((all) => all.map((e) => [e.dataset.recordId ?? 'typed', e.innerText])),
        (p) => p.length === 3 && p[0][1] === PROMPT,
      );
      check.eq('the preset’s', [parts[1][0], parts[2][0]], [SINGLE, NO_TEXT]);
      state.texts = parts.map((p) => p[1]);
      check.ok('seen from above', state.texts[1].includes('seen from above'));
      check.eq('the preset is unchanged', labelled('Token, top-down')(await label(w)), true);
      await ui.id('prm-block-final').scrollIntoViewIfNeeded();
    }),

    step('Generate, pick a candidate, open Export', async (w) => {
      const { check, ui, state } = w;
      await ui.generate({ panel: 'gen', limits: { cap: 50, threshold: 10 } });
      await check.until('the picker shows it', () => ui.id('edt-picker-item').count(), 1);
      await ui.page.keyboard.press('1');
      await check.until('Accept is ready', () => ui.id('edt-picker-accept').isEnabled());
      await ui.id('edt-picker-accept').click();
      const m = await check.until(
        'it is the image',
        () => project(w, 'Tokens', 'Ogre'),
        (x) => x.layers.length === 1,
      );
      check.eq('1024 × 1024', [m.layers[0].width, m.layers[0].height], [1024, 1024]);
      const dir = join(w.app.library, 'Tokens', 'Ogre', '.pforge', 'jobs', m.jobs[0].id);
      const job = readJson(join(dir, 'job.json'));
      const [typed, ...helpers] = state.texts;
      check.eq(
        'the prompt sent is the one shown',
        job.final_prompt,
        `${typed}\n\n${helpers.join(' ')}`,
      );
      check.eq('with the background', job.controls.background, 'transparent');
      check.eq('the job names no preset', job.preset, undefined);
      await openExport(w);
      check.eq('size 2', await ui.attr('exp-panel-creature-size', 'data-value'), '2');
      check.eq('140 px per square', await target(w), '140');
      check.eq('PNG', await ui.attr('exp-panel-format-png', 'data-state'), 'checked');
      check.eq('no grid to fill in', await ui.id('exp-panel-grid-mode').count(), 0);
      const line = await plan(w);
      check.ok('the plan is 280 × 280', line.startsWith('1024×1024 → 280×280 '));
      check.ok('and names the file', line.endsWith('exports/Ogre_140px.png'));
    }),

    step('Export; Ctrl+2 shows that size', async (w) => {
      const { app, check, ui } = w;
      await ui.id('exp-panel-start').click();
      const shown = await check.until('the toast names the file', () =>
        ui.id('exp-toast-path').textContent(),
      );
      check.eq('Ogre_140px.png', basename(shown.replaceAll('\\', '/')), 'Ogre_140px.png');
      const exports = join(app.library, 'Tokens', 'Ogre', 'exports');
      check.eq('the only one', filesIn(exports), ['Ogre_140px.png']);
      const got = readPng(join(exports, 'Ogre_140px.png'));
      check.eq('280 × 280', [got.width, got.height], [280, 280]);
      check.ok('it has an alpha channel', got.alpha);
      const alpha = (x, y) => got.alpha[y * 280 + x];
      check.eq(
        'transparent in the corners',
        [alpha(0, 0), alpha(279, 0), alpha(0, 279), alpha(279, 279)],
        [0, 0, 0, 0],
      );
      check.eq('opaque in the middle', alpha(140, 140), 255);
      const solid = countPixels(got, (i) => got.alpha[i] === 255);
      check.ok(`the token fills its disc (${solid} px)`, Math.abs(solid - 49_876) < 1500);
      await ui.id('exp-toast-close').click();

      await ui.page.keyboard.press('Control+2');
      await check.until('the zoom is 27 %', () => ui.text('edt-view-zoom'), '27 %');
      const seen = imageOn(await ui.settled(await ui.stage()));
      const size = [seen.right - seen.left, seen.bottom - seen.top];
      check.ok(
        `the canvas shows it ${size.join(' × ')} px large`,
        size.every((v) => Math.abs(v - 280) <= 1),
      );
    }),

    step('Size ½, then Use the grid', async (w) => {
      const { check, ui } = w;
      await ui.choose('exp-panel-creature-size', '0.5');
      await check.until(
        'the plan is 70 × 70',
        () => plan(w),
        (t) => t.startsWith('1024×1024 → 70×70 '),
      );
      await newImageTab(w);
      check.eq('a size isn’t the preset’s', labelled('Token, top-down')(await label(w)), true);
      await ui.choose('exp-panel-creature-size', 'grid');
      await check.until(
        'the plan is the full resolution',
        () => plan(w),
        (t) => t.startsWith('1024×1024 · Full resolution'),
      );
      check.eq('the grid shows, empty', await ui.id('exp-panel-grid-source').inputValue(), '');
      check.eq('the target is cleared', await target(w), '');
      check.eq('and waits for a grid', await ui.id('exp-panel-target-ppsq').isDisabled(), true);
      const { export: e } = await check.until(
        'it is on disk',
        () => project(w, 'Tokens', 'Ogre'),
        (m) => m.export.target_px_per_square === null,
      );
      check.eq('without a size', e.creature_size ?? null, null);
      await check.until(
        'the target is the preset’s, so it is changed',
        () => label(w),
        labelled('Token, top-down · changed'),
      );
    }),

    step('Untick a helper', async (w) => {
      const { check, ui } = w;
      await helper(w, NO_TEXT).click();
      await check.until('one is left', () => ticked(w), [SINGLE]);
      // Use the grid changed the label already. "Delete the pack" sees a helper change it alone.
      check.eq('it says changed', labelled('Token, top-down · changed')(await label(w)), true);
      const { draft } = await check.until(
        'the ticks are on disk',
        () => project(w, 'Tokens', 'Ogre'),
        (m) => m.draft.generate.prompt_helpers?.length === 1,
      );
      check.eq('as changed', draft.generate.preset.changed, true);
      await ui.id('pre-row').scrollIntoViewIfNeeded();
    }),

    step('Pick a pack and save it all as a preset', async (w) => {
      const { app, check, ui, state } = w;
      await ui.id('ref-block-pack-picker').click();
      await ui.id('ref-block-pack-option').filter({ hasText: PACK }).click();
      await ui.page.keyboard.press('Escape');
      await check.until('its two images are ticked', () => itemsOn(w), 2);
      state.pack = readJson(join(app.library, 'References', PACK, 'pack.json')).pack_id;

      await ui.id('pre-row-menu').click();
      await ui.id('pre-row-menu-save').click();
      await check.until('the packs are ticked', () => ui.id('pre-save-packs').isChecked());
      check.eq('the model is not', await ui.id('pre-save-model').isChecked(), false);
      check.eq(
        'it lists what will be saved',
        await ui.page.locator('[data-testid="pre-save-list"] dd').allInnerTexts(),
        ['Single creature', '1:1, long side 1024 px', 'transparent', 'full resolution PNG'],
      );
      await ui.page.keyboard.type(MINE);
      check.eq('the name has the focus', await ui.id('pre-save-name').inputValue(), MINE);
      await ui.id('pre-save-ok').click();
      await check.until('the dialog closed', async () => !(await ui.id('pre-save').isVisible()));

      const all = settings(w);
      const [saved, ...more] = all.presets.items;
      check.eq('one preset is in settings.json', more, []);
      state.mine = saved.id;
      check.eq('with ids, names and settings only', saved, {
        id: saved.id,
        kind: 'token',
        name: MINE,
        values: {
          helpers: [{ id: SINGLE, label: 'Single creature' }],
          shape: { aspect: '1:1', long_side: 1024 },
          background: 'transparent',
          packs: [{ pack_id: state.pack, pack_name: PACK }],
          export: { format: 'png' },
        },
      });
      const text = JSON.stringify(all);
      check.eq(
        'no prompt or helper text, and no image',
        [...state.texts, 'hatching.png', 'base64'].filter((t) => text.includes(t)),
        [],
      );
      await ui.id('pre-row-select').click();
      check.eq(
        'it is in the list, after the built-ins',
        await ui.id('pre-row-select-option').allInnerTexts(),
        ['No preset', 'Token, top-down', 'Token, portrait', MINE],
      );
    }),

    step('A new token from your own preset', async (w) => {
      const { check, ui, state } = w;
      await ui.page.keyboard.press('Escape');
      await close(w);
      await openNew(w, 'Tokens', 'Wraith');
      check.eq(
        'the last choice is preselected',
        labelled('Token, top-down')(await ui.text('pre-new-select')),
        true,
      );
      await ui.choose('pre-new-select', state.mine);
      await ui.choose('pre-new-size', '3');
      await create(w, 'Wraith', MINE);
      check.eq('No text is unticked', await ticked(w), [SINGLE]);
      await check.until('the pack’s images are ticked', () => itemsOn(w), 2);
      check.eq('under its name', await packs(w), [state.pack]);
      check.eq('no notice', await notices(w), []);
      const m = await check.until(
        'it is on disk',
        () => project(w, 'Tokens', 'Wraith'),
        (x) => x.draft?.generate?.references?.packs?.length === 1,
      );
      check.eq('with every value, and nothing else', written(m), {
        draft: {
          model_id: 'fake-gen-wh',
          controls: { background: 'transparent' },
          size: { mode: 'ratio', aspect: '1:1', long_side: 1024 },
          typed_prompt: '',
          prompt_helpers: [SINGLE],
          preset: { id: state.mine, name: MINE, changed: false },
        },
        packs: [{ pack_id: state.pack, name: PACK }],
        export: { grid: { mode: 'px' }, creature_size: 3, format: 'png' },
      });
      await close(w);
      await openNew(w, 'Tokens', 'Next');
      check.eq(
        'the next one would start with it',
        labelled(MINE)(await ui.text('pre-new-select')),
        true,
      );
    }),

    step('An item on a model with fewer choices', async (w) => {
      const { check, ui } = w;
      await ui.id('gen-new-cancel').click();
      await openNew(w, 'Items', 'Sword');
      check.eq('items have no size', await ui.id('pre-new-size').count(), 0);
      await create(w, 'Sword', 'Item, icon');
      await ui.choose('gen-panel-model', 'fake-gen-aspect');
      const background = [
        'background_unavailable',
        "This model can't make a transparent background.",
      ];
      await check.until('the model has no transparency', () => notices(w), [background]);

      await ui.choose('pre-row-select', ILLUSTRATION);
      await check.until('Item, illustration', () => label(w), labelled('Item, illustration'));
      check.eq('3:4', labelled('3:4')(await ui.text('gen-size-aspect')), true);
      check.eq('because there is no 4:5', await notices(w), [
        ['ratio_changed', 'This model has no 4:5, so 3:4 is used.'],
      ]);
      check.eq('its helpers', await ticked(w), [
        'builtin:item-single',
        'builtin:item-plain-bg',
        NO_TEXT,
      ]);

      await ui.choose('pre-row-select', ICON);
      await check.until('Item, icon', () => label(w), labelled('Item, icon'));
      check.eq('1:1', labelled('1:1')(await ui.text('gen-size-aspect')), true);
      check.eq('and the notice about the background', await notices(w), [background]);
      check.eq('its helpers', await ticked(w), ['builtin:item-single', ICON, NO_TEXT]);
      const m = await check.until(
        'it is on disk',
        () => project(w, 'Items', 'Sword'),
        (x) => x.draft?.generate?.preset?.id === ICON,
      );
      check.eq('with every value, and nothing else', written(m), {
        draft: {
          model_id: 'fake-gen-aspect',
          controls: {},
          size: { mode: 'ratio', aspect: '1:1', long_side: 1024 },
          typed_prompt: '',
          prompt_helpers: ['builtin:item-single', ICON, NO_TEXT],
          preset: { id: ICON, name: 'Item, icon', changed: false },
        },
        packs: [],
        export: { grid: { mode: 'px' }, format: 'png' },
      });
    }),

    step('Delete the pack, then apply the preset again', async (w) => {
      const { app, check, ui, state } = w;
      await close(w);
      await ui.id('prj-rail-references').click();
      const card = ui.id('ref-home-card').filter({ hasText: PACK });
      await card.getByRole('button').first().click();
      await ui.id('ref-pack-delete').click();
      await ui.id('ref-dialog-delete-confirm').click();
      await check.until(
        'the pack is gone',
        () => !existsSync(join(app.library, 'References', PACK)),
      );

      await open(w, 'Wraith');
      await check.until('Wraith still names it', () => label(w), labelled(MINE));
      // Another setup first, so that every group has something to set back.
      await ui.choose('pre-row-select', PORTRAIT);
      await check.until('Token, portrait', () => label(w), labelled('Token, portrait'));
      check.eq('two other helpers', await ticked(w), [PORTRAIT, NO_TEXT]);
      await helper(w, NO_TEXT).click();
      await check.until(
        'a helper alone is a change',
        () => label(w),
        labelled('Token, portrait · changed'),
      );
      check.eq('one helper is left', await ticked(w), [PORTRAIT]);
      await ui.choose('gen-size-aspect', '3:4');
      await check.until('3:4 is set', () => ui.text('gen-size-aspect'), labelled('3:4'));
      await check.until(
        '140 px per square is on disk',
        () => project(w, 'Tokens', 'Wraith').export.target_px_per_square,
        140,
      );

      await ui.choose('pre-row-select', state.mine);
      await check.until('Ink tokens is applied', () => label(w), labelled(MINE));
      check.eq('a notice names the missing pack', await notices(w), [
        ['pack_missing', `The reference pack "${PACK}" wasn't found.`],
      ]);
      check.eq('the helpers are set', await ticked(w), [SINGLE]);
      check.eq('the shape', labelled('1:1')(await ui.text('gen-size-aspect')), true);
      const m = await check.until(
        'it is on disk, without the pack',
        () => written(project(w, 'Tokens', 'Wraith')),
        (x) => x.draft.preset.id === state.mine && x.packs.length === 0,
      );
      check.eq(
        'the shape and the helpers',
        [m.draft.size.aspect, m.draft.prompt_helpers],
        ['1:1', [SINGLE]],
      );
      check.eq('the export: full resolution, and the size stays', m.export, {
        grid: { mode: 'px' },
        creature_size: 3,
        format: 'png',
      });
      await check.until('no pack is picked', () => packs(w), []);
      await ui.id('pre-row').scrollIntoViewIfNeeded();
    }),

    step('Restart; the projects are as they were', async (w) => {
      const { app, check, ui, state } = w;
      const kept = ({ draft, export: e }) => ({
        generate: draft.generate,
        export: e,
      });
      await ui.quit(); // which saves what is still pending
      const [ogre, wraith] = ['Ogre', 'Wraith'].map((n) => kept(project(w, 'Tokens', n)));
      await app.start();
      await open(w, 'Ogre');
      await check.until(
        'Ogre is still changed',
        () => label(w),
        labelled('Token, top-down · changed'),
      );
      await check.until('one helper', () => ticked(w), [SINGLE]);
      await openExport(w);
      check.eq('the grid', await ui.attr('exp-panel-creature-size', 'data-value'), 'grid');
      check.ok('full resolution', (await plan(w)).startsWith('1024×1024 · Full resolution'));
      check.eq('the same on disk', kept(project(w, 'Tokens', 'Ogre')), ogre);
      await close(w);
      await open(w, 'Wraith');
      await check.until('Wraith has its preset', () => label(w), labelled(MINE));
      check.eq('and its size on disk', kept(project(w, 'Tokens', 'Wraith')), wraith);
      check.eq('3 squares', wraith.export.creature_size, 3);
      await close(w);
    }),

    step('A token from before presets', async (w) => {
      const { check, ui, state } = w;
      await open(w, OLD.name);
      await check.until(
        'its prompt is back',
        () => ui.id('prm-block-prompt').inputValue(),
        OLD.generate.typed_prompt,
      );
      await check.until('No preset', () => label(w), labelled('No preset'));
      check.eq('no helper is ticked', await ticked(w), []);
      await openExport(w);
      check.eq('the grid counts', await ui.attr('exp-panel-creature-size', 'data-value'), 'grid');
      check.eq('its 128 px', await ui.id('exp-panel-grid-source').inputValue(), '128');
      check.eq('its target', await target(w), '64');
      check.eq('WebP', await ui.attr('exp-panel-format-webp', 'data-state'), 'checked');
      const line = await plan(w);
      check.ok('today’s export', line.startsWith('256×256 → 128×128 '));
      check.ok('and its file name', line.endsWith(`exports/${OLD.name}_64px.webp`));
      const m = readJson(join(state.old, 'project.json'));
      check.eq('nothing was applied to its draft', m.draft.generate, OLD.generate);
      check.eq('nor to its export settings', m.export, OLD.settings);
    }),
  ],
};

/** How many reference images are ticked. */
function itemsOn(w) {
  return w.ui.page.locator('[data-testid="ref-block-item"][data-on="true"]').count();
}

/** The ids of the picked packs. */
function packs(w) {
  return w.ui
    .id('ref-block-group')
    .evaluateAll((all) => all.map((e) => e.dataset.recordId).filter((id) => id !== 'project'));
}
