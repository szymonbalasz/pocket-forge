// Search on Home (asset-project Appendix A row 15) and the diagnostics in Settings
// (FR-UPD-30–32).
import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, join } from 'node:path';

import { powershell } from '../lib/app.mjs';
import { titledMap } from '../lib/fixture.mjs';
import { step } from '../lib/steps.mjs';

const IMAGE = { w: 2100, h: 2800 };
const ROOM = { x: 120, y: 1940, w: 390, h: 250 };
/** Typed and sent to the provider: nothing of it may be in the diagnostics. */
const CANARY = 'zanzibar lanterns over a mosaic floor';

const names = (w) => w.ui.id('prj-home-card-name').allInnerTexts();

export default {
  title: 'Home and Settings: search, diagnostics',
  steps: [
    step(
      'Create two maps and a token',
      async (w) => {
        const { app, check, ui } = w;
        await app.start();
        await check.until(
          'the balance shows at the bottom left',
          () => ui.text('prv-status-balance'),
          (t) => /^Balance 1,000 /.test(t ?? ''),
        );
        await ui.create([titledMap(w.dir, 'Old Crypt'), titledMap(w.dir, 'Harbour')]);
        await ui.id('prj-rail-tokens').click();
        await check.until('Home shows Tokens', () => ui.text('prj-home-title'), 'Tokens');
        await ui.create([titledMap(w.dir, 'Crypt guard')]);
        await ui.id('prj-rail-maps').click();
        await check.until('and Maps again', () => ui.text('prj-home-title'), 'Maps');
      },
      { dialog: true },
    ),

    step('Search on Home', async (w) => {
      const { app, check, ui } = w;
      const { keyboard } = app.page;
      const field = ui.id('prj-home-search');
      await keyboard.press('Control+f');
      await keyboard.type('CRYPT');
      check.eq('Ctrl+F goes to the search field', await field.inputValue(), 'CRYPT');
      await check.until('one map matches, in any case', () => names(w), ['Old Crypt']);
      await check.until(
        'the line below names the match in Tokens',
        () => ui.text('prj-home-search-others'),
        'Also in Tokens (1)',
      );
      await ui.id('prj-home-search-other').click();
      await check.until('a click goes there', () => names(w), ['Crypt guard']);
      check.eq('and keeps the search', await field.inputValue(), 'CRYPT');
      await keyboard.press('Control+f');
      await keyboard.type('zzz');
      await check.until(
        'no match says so and offers Clear',
        () => ui.text('prj-home-no-match'),
        (t) => /No tokens match “zzz”\.\s*Clear/.test(t),
      );
      await keyboard.press('Escape');
      await check.until('Esc brings the token back', () => names(w), ['Crypt guard']);
      await ui.id('prj-rail-maps').click();
      await check.until('and both maps', async () => (await names(w)).sort(), [
        'Harbour',
        'Old Crypt',
      ]);
    }),

    step('Send a prompt to the provider', async (w) => {
      const { ui } = w;
      await ui.openMap('Old Crypt');
      await ui.paint(IMAGE, await ui.drawRegion(IMAGE, ROOM));
      await ui.id('prm-block-prompt').fill(CANARY);
      await ui.generate({ limits: { cap: 50, threshold: 10 } });
    }),

    step('Copy diagnostics', async (w) => {
      const { app, check, ui } = w;
      await ui.id('prj-rail-settings').click();
      await ui.id('upd-diag-copy').click();
      await check.until('the button says so', () => ui.text('upd-diag-copy'), 'Copied');
      const text = powershell(
        '[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Clipboard -Raw',
      ).out.replaceAll('\r', '');
      check.ok(
        'the clipboard has the facts',
        /^Pocket Forge diagnostics\nVersion: \S.*\nOS: windows \S+\nProvider: fake\nMCP: off\nLog \(last \d+ lines\):\n/.test(
          text,
        ),
      );
      const log = readFileSync(join(app.data, 'logs', 'pocket-forge.log'), 'utf8');
      // Its timestamp: the line itself may hold a path, which the copy shows differently.
      const last = text.trimEnd().split('\n').at(-1).split(' ')[0];
      check.ok('and lines of the log', /^\d{4}-\d\d-\d\dT/.test(last) && log.includes(last));

      // A path in a debug-printed line has doubled backslashes.
      const plain = (t) => t.replaceAll('\\\\', '\\').toLowerCase();
      const home = homedir().toLowerCase();
      check.ok('the log names the home folder', plain(log).includes(home));
      check.ok('the copy does not', !plain(text).includes(home));
      check.ok('it says ~', plain(text).includes(`~\\${basename(w.dir).toLowerCase()}`));
      const words = CANARY.split(' ').filter((word) => word.length > 5);
      for (const [where, t] of [
        ['the copy', text],
        ['the log', log],
      ])
        check.eq(
          `no word of the prompt is in ${where}`,
          words.filter((word) => t.toLowerCase().includes(word)),
          [],
        );
    }),

    step('Open log folder', async (w) => {
      const { app, check, ui } = w;
      await ui.id('upd-diag-open').click();
      await check.until(
        'Explorer would open the log folder',
        () => readFileSync(app.shellLog, 'utf8').trim(),
        (t) => t.startsWith('explorer.exe ') && t.includes(join(app.data, 'logs')),
      );
      check.eq('there is no error', await ui.id('upd-diag-error').count(), 0);
    }),
  ],
};
