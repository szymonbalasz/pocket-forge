// Choosing the library folder at first start and changing it in Settings (FR-PRJ-01, FR-PRJ-66;
// asset-project Appendix A row 14, BL-79).
//
// Change… is off under PF_LIBRARY_DIR, so this app runs without it and really switches folders.
// `useFolder` and `browseTo` are the only ways here to confirm one, and both refuse a folder
// outside the walk's own: on a person's machine a slip would touch their real library.
import { existsSync, mkdirSync } from 'node:fs';
import { basename, join } from 'node:path';

import { titledMap } from '../lib/fixture.mjs';
import { step } from '../lib/steps.mjs';
import { filesIn, isInside, readJson, tree } from '../lib/ui.mjs';

const NAME = 'Harbour';
const IMAGE = { w: 2100, h: 2800 };
const ROOM = { x: 120, y: 1940, w: 390, h: 250 };
const SECTIONS = ['Items', 'Maps', 'Tokens'];

const settings = (w) => readJson(join(w.app.data, 'settings.json'));
const field = (w) => w.ui.id('prj-setup-root-path');
const cards = (w) => w.ui.id('prj-home-card-name').allInnerTexts();

const guard = (w, folder) =>
  w.check.ok(`${basename(folder)} is inside the walk's own folder`, isInside(w.dir, folder));

/** Types `folder` over what the chooser's field holds, and confirms it. */
async function useFolder(w, folder) {
  const { app, check, ui } = w;
  await field(w).click();
  await app.page.keyboard.press('Control+a');
  await app.page.keyboard.type(folder);
  const typed = await field(w).inputValue();
  check.eq('the field has the typed folder', typed, folder);
  guard(w, typed);
  await ui.id('prj-setup-pick-root').click();
}

/** Browse… with the dialog's answer replaced. The app takes the answer at once. */
async function browseTo(w, folder) {
  const { check, ui } = w;
  guard(w, folder);
  await ui.answerOpenDialog(folder);
  await ui.id('prj-setup-browse').click();
  await check.until(
    'the app asked for one folder',
    async () => (await ui.dialogRequests()).map((r) => [r.options.multiple, r.options.directory]),
    [[false, true]],
  );
}

/** Settings → Library folder shows `folder`; Change… leads to the chooser, which starts from it. */
async function change(w, folder) {
  const { check, ui } = w;
  await ui.id('prj-rail-settings').click();
  await check.until(
    'Settings shows the folder',
    () => ui.text('prj-settings-library-path'),
    folder,
  );
  await ui.id('prj-settings-library-change').click();
  await check.until('the chooser shows', () => ui.id('prj-setup').isVisible());
  check.eq('Settings closed', await ui.id('prj-settings-library-path').count(), 0);
  check.eq('the current folder is filled in', await field(w).inputValue(), folder);
}

async function homeShows(w, names) {
  const { check, ui } = w;
  await check.until('Home shows Maps', () => ui.text('prj-home-title'), 'Maps');
  if (names.length) await check.until(`with ${names.join(', ')}`, () => cards(w), names);
  else {
    await check.until('with no map', () => ui.id('prj-home-empty').isVisible());
    check.eq('and no card', await cards(w), []);
  }
}

/** Every file of a library once two readings, a second apart, are the same: a thumbnail may
 *  still be on its way. */
async function settledTree(w, folder) {
  let last = null;
  return w.check.until(
    'the library folder is still',
    () => {
      const next = tree(folder);
      const same = last && JSON.stringify(last) === JSON.stringify(next);
      last = next;
      return same ? next : null;
    },
    Boolean,
    { every: 1000 },
  );
}

const hasSections = (w, folder) =>
  w.check.eq(
    'it has Maps, Tokens and Items',
    filesIn(folder).filter((f) => SECTIONS.includes(f)),
    SECTIONS,
  );

export default {
  title: 'Library folder: choose it, change it, change back',
  env: { PF_LIBRARY_DIR: undefined },
  steps: [
    step('First start asks for the library folder', async (w) => {
      const { app, check, ui, state } = w;
      state.first = app.library;
      state.second = join(w.dir, 'library-2');
      await app.start();
      await check.until('the chooser shows', () => ui.id('prj-setup').isVisible());
      check.eq('with an empty field', await field(w).inputValue(), '');
      check.eq('no folder is set', settings(w).library.roots, []);
      check.eq('the folder to be is empty', filesIn(state.first), []);
    }),

    step('A folder inside the app data is refused', async (w) => {
      const { app, check, ui } = w;
      const bad = join(app.data, 'my-library');
      mkdirSync(bad);
      const before = settings(w);
      await useFolder(w, bad);
      await check.until(
        'the error is at the field',
        () => ui.text('prj-setup-error'),
        (t) => /overlaps the app data folder/.test(t),
      );
      check.ok('the chooser stays', await ui.id('prj-setup').isVisible());
      check.eq('settings.json is as it was', settings(w), before);
      check.eq('nothing was made in the folder', filesIn(bad), []);
    }),

    step('A good folder becomes the library', async (w) => {
      const { check, ui, state } = w;
      await useFolder(w, state.first);
      await homeShows(w, []);
      check.eq('the chooser is gone', await ui.id('prj-setup').count(), 0);
      hasSections(w, state.first);
      check.eq('settings.json has the folder', settings(w).library.roots, [state.first]);
    }),

    step(
      'Create a map',
      async (w) => {
        const { check, ui, state } = w;
        state.project = await ui.newMap(titledMap(w.dir, NAME), NAME);
        await homeShows(w, [NAME]);
        await check.until('it has its thumbnail', () =>
          existsSync(join(state.project, '.pforge', 'thumb.jpg')),
        );
      },
      { dialog: true },
    ),

    step('Change… and Cancel', async (w) => {
      const { check, ui, state } = w;
      const files = await settledTree(w, state.first);
      state.settings = settings(w);
      await change(w, state.first);
      await ui.id('prj-setup').getByRole('button', { name: 'Cancel' }).click();
      await homeShows(w, [NAME]);
      check.eq('settings.json is as it was', settings(w), state.settings);
      check.eq('so is every file of the library', tree(state.first), files);
    }),

    step('Change… with a map open closes it first', async (w) => {
      const { check, ui, state } = w;
      await ui.openMap(NAME);
      state.region = await ui.drawRegion(IMAGE, ROOM);
      await change(w, state.first);
      check.eq('no project is open', await ui.id('prj-panel-name').count(), 0);
      check.eq(
        'the region drawn just before is saved',
        readJson(join(state.project, 'project.json')).draft?.region?.inner,
        state.region,
      );
      check.eq('settings.json is as it was', settings(w), state.settings);
      state.files = await settledTree(w, state.first);
    }),

    step(
      'Browse… to a second folder',
      async (w) => {
        const { check, ui, state } = w;
        mkdirSync(state.second);
        await browseTo(w, state.second);
        await homeShows(w, []);
        check.eq('the chooser is gone', await ui.id('prj-setup').count(), 0);
        hasSections(w, state.second);
        check.eq('settings.json has the second folder, and nothing else changed', settings(w), {
          ...state.settings,
          library: { ...state.settings.library, roots: [state.second] },
        });
        check.eq('the old folder is byte for byte what it was', tree(state.first), state.files);
      },
      { dialog: true },
    ),

    step('Quit and start again', async (w) => {
      const { app, check, ui, state } = w;
      await ui.quit();
      await app.start();
      await homeShows(w, []);
      check.eq('settings.json has the second folder', settings(w).library.roots, [state.second]);
      check.eq('the old folder is still what it was', tree(state.first), state.files);
    }),

    step('Change back by typing the path', async (w) => {
      const { check, state } = w;
      const second = await settledTree(w, state.second);
      await change(w, state.second);
      await useFolder(w, state.first);
      await homeShows(w, [NAME]);
      check.eq('settings.json is what it was before the change', settings(w), state.settings);
      check.eq('the map is what it was', tree(state.first), state.files);
      check.eq('the second folder is untouched', tree(state.second), second);
    }),

    step('The map opens', async (w) => {
      const { check, ui, state } = w;
      await ui.openMap(NAME);
      const { x, y, w: rw, h } = state.region;
      await check.until(
        'with its region',
        () => ui.attr('edt-region-box', 'data-rect'),
        [x, y, rw, h].join(),
      );
    }),
  ],
};
