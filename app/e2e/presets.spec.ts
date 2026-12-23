// Presets, thin e2e on the mocked core (token-item-presets §13): + New → preset and size → the tab
// is filled → Save as preset… → a second project starts from it.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { expect, test, type Page } from '@playwright/test';

import type { Capabilities } from '../src/api';
import { installGenMock } from '../src/api/mocks/gen';
import { installRgnMock } from '../src/api/mocks/rgn';
import { inputsOf, rgnSeed } from './rgn-mock';
import { installMap } from './edt-mock';

const GEN = JSON.parse(
  readFileSync(
    fileURLToPath(new URL('../../fixtures/gen/capabilities-generate.json', import.meta.url)),
    'utf8',
  ),
) as Record<string, Capabilities>;

test.beforeEach(async ({ page }) => {
  await page.addInitScript(installRgnMock, rgnSeed());
  await page.addInitScript(installGenMock, {
    models: [
      { id: 'fake-gen-wh', name: 'Fake gen (wh)' },
      { id: 'fake-gen-aspect', name: 'Fake gen (aspect)' },
    ],
    capabilities: GEN,
    costPerImage: 1,
  });
  await installMap(page, { pxPerSquare: { source: null, target: null } });
  await page.goto('/');
});

/** Tokens → + New → Generate new…; the dialog is open. */
async function openDialog(page: Page, name: string) {
  await page.getByTestId('prj-rail-tokens').click();
  await page.getByTestId('prj-home-new').click();
  await page.getByTestId('prj-home-new-generate').click();
  await expect(page.getByTestId('gen-new-name')).toBeFocused();
  await page.getByTestId('gen-new-name').fill(name);
}
const chosen = (page: Page) =>
  page.locator('[data-testid="prm-block-helper"][aria-pressed="true"]').allInnerTexts();

test('FR-PRE-15 FR-PRE-17 a new token starts from a preset, and the next one from a saved preset', async ({
  page,
}) => {
  await openDialog(page, 'Ogre');
  await expect(page.getByTestId('pre-new-select')).toContainText('Token, top-down');
  await page.getByTestId('pre-new-size').click();
  await page.getByRole('option', { name: 'Large 2' }).click();
  await page.getByTestId('gen-new-ok').click();

  // The tab is filled, and the focus is where it was: on the prompt.
  await expect(page.getByTestId('pre-row-summary')).toHaveText(
    '2 helpers · 1:1 · transparent · 140 px per square PNG',
  );
  await expect(page.getByTestId('pre-row-select')).toContainText('Token, top-down');
  await expect(page.getByTestId('prm-block-prompt')).toBeFocused();
  await expect(page.getByTestId('pre-row-notice')).toHaveCount(0);
  expect(await chosen(page)).toEqual(['Single creature', 'No text']);
  expect(await inputsOf(page, 'gen_job_submit')).toHaveLength(0);

  // One helper less is the user's own edit.
  await page.getByTestId('prm-block-helper').filter({ hasText: 'No text' }).click();
  await expect(page.getByTestId('pre-row-select')).toContainText('Token, top-down · changed');

  await page.getByTestId('pre-row-menu').click();
  await page.getByTestId('pre-row-menu-save').click();
  await expect(page.getByTestId('pre-save-name')).toBeFocused();
  await page.getByTestId('pre-save-name').fill('Ink tokens');
  await page.getByTestId('pre-save-ok').click();
  await expect(page.getByTestId('pre-save')).toHaveCount(0);
  await expect(page.getByTestId('pre-row-menu')).toBeFocused();

  // A second project: the last choice is preselected, the new preset is in the list.
  await page.getByTestId('prj-panel-close').click();
  await openDialog(page, 'Imp');
  await expect(page.getByTestId('pre-new-select')).toContainText('Token, top-down');
  await page.getByTestId('pre-new-select').click();
  await page.getByRole('option', { name: 'Ink tokens' }).click();
  await page.getByTestId('gen-new-ok').click();
  await expect(page.getByTestId('pre-row-select')).toContainText('Ink tokens');
  await expect(page.getByTestId('pre-row-select')).not.toContainText('changed');
  await expect(page.getByTestId('pre-row-summary')).toContainText('1 helper ·');
  expect(await chosen(page)).toEqual(['Single creature']);
  const last = await inputsOf(page, 'pre_set_last');
  expect(last).toHaveLength(2);
  expect(last[0]).toEqual({ kind: 'token', preset_id: 'builtin:token-top-down' });
  expect(last[1]!.preset_id).not.toContain('builtin:');
});
