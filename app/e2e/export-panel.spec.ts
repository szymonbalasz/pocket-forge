// EXP slice 4: the Export panel on the mocked core (KQ-33, EXP §13 thin e2e).
import { expect, test, type Page } from '@playwright/test';

import { calls, emit } from './mock-core';
import { exportState, expandExport, openExport, PROJECT_DIR } from './export-mock';

const plan = (page: Page) => page.getByTestId('exp-panel-plan');
const start = (page: Page) => page.getByTestId('exp-panel-start');

async function setCells(page: Page, cols: string, rows: string, target?: string) {
  await page.getByTestId('exp-panel-grid-mode-cells').click();
  await page.getByTestId('exp-panel-grid-cols').fill(cols);
  await page.getByTestId('exp-panel-grid-rows').fill(rows);
  if (target !== undefined) await page.getByTestId('exp-panel-target-ppsq').fill(target);
}

test('FR-EXP-06 FR-EXP-07 FR-EXP-08 FR-EXP-26 grid + target → plan line, and EDT display size turns on', async ({
  page,
}) => {
  await openExport(page);
  await expect(page.getByTestId('exp-panel-grid-mode')).toBeHidden();
  await expandExport(page);
  // Ctrl+E focuses the section (EXP §7).
  await expect(page.getByTestId('exp-panel-grid-mode-px')).toBeFocused();
  await expect(plan(page)).toHaveText('4200×5600 · Full resolution · exports/Crypt.png');
  // The checked format's label lines up with the others (walkthrough D5).
  const labelY = (f: string) =>
    page
      .getByTestId(`exp-panel-format-${f}`)
      .locator('xpath=..')
      .boundingBox()
      .then((b) => b!.y);
  expect(Math.abs((await labelY('png')) - (await labelY('jpeg')))).toBeLessThan(1);
  // After mouse use, Ctrl+E still shows the focus ring (ui-guidelines; walkthrough D4).
  await page.getByTestId('edt-view-fit').click();
  await page.keyboard.press('Control+e');
  await expect(page.getByTestId('exp-panel-grid-mode-px')).toBeFocused();
  expect(
    await page.getByTestId('exp-panel-grid-mode-px').evaluate((el) => el.matches(':focus-visible')),
  ).toBe(true);
  await expect(page.getByTestId('exp-panel-target-ppsq')).toBeDisabled();
  await expect(page.getByTestId('edt-view-display')).toBeDisabled();

  await setCells(page, '30', '40');
  await expect(page.getByTestId('exp-panel-target-ppsq')).toBeEnabled();
  await expect(page.getByTestId('edt-view-display')).toBeDisabled(); // needs both (R6)
  await page.getByTestId('exp-panel-target-ppsq').fill('70');
  await expect(plan(page)).toHaveText('4200×5600 → 2100×2800 · 0.5× · exports/Crypt_70px.png');
  await expect(page.getByTestId('edt-view-display')).toBeEnabled();
  await page.getByTestId('edt-view-display').click();
  await expect(page.getByTestId('edt-view-zoom')).toHaveText('50 %');

  // Non-square grid warns without blocking; an upscale warns.
  await page.getByTestId('exp-panel-grid-rows').fill('39');
  await expect(page.getByTestId('exp-panel-warnings')).toContainText("Grid isn't square");
  await expect(start(page)).toBeEnabled();
  await page.getByTestId('exp-panel-grid-rows').fill('40');
  await page.getByTestId('exp-panel-target-ppsq').fill('280');
  await expect(page.getByTestId('exp-panel-warnings')).toContainText('Upscaled, softer');

  // Limits from invalid_settings land on the field and block Start.
  await page.getByTestId('exp-panel-grid-cols').fill('1001');
  await expect(page.getByTestId('exp-panel-grid-cols-error')).toHaveText('At most 1000');
  await expect(start(page)).toBeDisabled();
  await page.getByTestId('exp-panel-grid-cols').fill('30');
  await page.getByTestId('exp-panel-target-ppsq').fill('500'); // 3.6×: 5600 → 20000 px
  await expect(page.getByTestId('exp-panel-target-ppsq-error')).toHaveText(
    'Output would be over 16384 px',
  );

  // Typing never starts or commits an export (FR-EXP-25).
  expect((await calls(page)).some((c) => c.cmd === 'export_start')).toBe(false);
});

test('FR-EXP-19 FR-EXP-27 Start → progress → done toast with copy path, then Replace (FR-EXP-15)', async ({
  page,
}) => {
  await openExport(page, { steps: 8, stepMs: 120 });
  await expandExport(page);
  await setCells(page, '30', '40', '70');
  await expect(plan(page)).toContainText('exports/Crypt_70px.png');
  await expect(start(page)).toHaveText('Export');
  await start(page).click();

  await expect(page.getByTestId('exp-panel-progress')).toBeVisible();
  await expect(page.getByTestId('exp-status-progress')).toContainText('Exporting');
  await expect(page.getByTestId('exp-panel-cancel')).toBeEnabled();
  // The canvas stays usable while it runs.
  await page.getByTestId('edt-view-fit').click();

  const toast = page.getByTestId('exp-toast');
  await expect(toast).toContainText('Exported Crypt_70px.png');
  await expect(page.getByTestId('exp-toast-detail')).toContainText('2100×2800');
  await expect(page.getByTestId('exp-panel-progress')).toBeHidden();
  await page.getByTestId('exp-toast-copy').click();
  await expect(page.getByTestId('exp-toast-copy')).toHaveText('Copied');
  expect(
    await page.evaluate(() => (window as unknown as { __pfClipboard: string[] }).__pfClipboard),
  ).toEqual([`${PROJECT_DIR}/exports/Crypt_70px.png`]);

  // The file exists now: Replace, with the note, and replace: true (no modal).
  await expect(start(page)).toHaveText('Replace');
  await expect(page.getByTestId('exp-panel-replace-note')).toHaveText(
    /^Replaces Crypt_70px\.png \(\d+(\.\d)? MB, now\)$/,
  );
  // The toast sits below the section's controls, so Replace works while it shows (D1).
  await expect(toast).toBeVisible();
  const [toastBox, startBox, noteBox] = await Promise.all([
    toast.boundingBox(),
    start(page).boundingBox(),
    page.getByTestId('exp-panel-replace-note').boundingBox(),
  ]);
  expect(toastBox!.y).toBeGreaterThanOrEqual(startBox!.y + startBox!.height);
  expect(toastBox!.y).toBeGreaterThanOrEqual(noteBox!.y + noteBox!.height);
  await start(page).click({ timeout: 2_000 });
  await expect(page.getByTestId('exp-panel-progress')).toBeVisible();
  const st = await exportState(page);
  expect(st.starts.map((s) => s.replace)).toEqual([false, true]);
  expect(st.starts[1]!.settings).toEqual({
    grid: { mode: 'cells', source_px_per_square: null, cols: 30, rows: 40 },
    target_px_per_square: 70,
    format: 'png',
  });
});

/** A token whose image isn't decoded yet: a taller section, and Keep transparency comes late. */
async function openLateToken(page: Page) {
  await openExport(page, {
    name: 'Ogre',
    kind: 'token',
    image: { w: 1024, h: 1024 },
    transparent: true,
    originalReadyMs: null,
  });
  await expandExport(page, false);
  await expect(page.getByTestId('exp-panel-creature-size')).toBeFocused();
  await expect(plan(page)).toContainText('exports/Ogre.png');
  await expect(page.getByTestId('exp-panel-alpha')).toBeHidden();
}

/** The decode is done: the plan is made again and now knows the transparency. */
async function decoded(page: Page) {
  await page.evaluate(() => {
    (window as unknown as { __pfExp: { originalReady: boolean } }).__pfExp.originalReady = true;
  });
  await emit(page, 'project:original-ready', null);
  await expect(page.getByTestId('exp-panel-alpha')).toBeAttached();
  await expect(start(page)).toBeEnabled();
}

const scrollTop = (page: Page) =>
  page.getByTestId('app-slot-right').evaluate((el) => Math.round(el.scrollTop));

test('EXP §7 Ctrl+E shows the section down to the Export button, also when the plan comes late', async ({
  page,
}) => {
  await openLateToken(page);
  await expect(start(page)).toBeInViewport({ ratio: 1 });
  await expect(page.getByTestId('exp-panel-start-reason')).toBeInViewport({ ratio: 1 });
  await decoded(page);
  await expect(start(page)).toBeInViewport({ ratio: 1 });
  await expect(page.getByTestId('exp-panel-creature-size')).toBeFocused();

  // The plan is in: a changed one never scrolls the panel.
  const top = await scrollTop(page);
  await page.setViewportSize({ width: 1280, height: 500 });
  await expect(start(page)).not.toBeInViewport();
  await emit(page, 'project:original-ready', null);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r(null))));
  expect(await scrollTop(page)).toBe(top);

  // Too tall for the panel: the focused control wins.
  await page.setViewportSize({ width: 1280, height: 200 });
  await page.keyboard.press('Control+e');
  await expect(page.getByTestId('exp-panel-creature-size')).toBeInViewport({ ratio: 1 });
  await expect(start(page)).not.toBeInViewport();
});

test('EXP §7 a person who scrolled before the plan came is not scrolled back', async ({ page }) => {
  await openLateToken(page);
  await expect.poll(() => scrollTop(page)).toBeGreaterThan(0);
  await page.getByTestId('app-slot-right').hover({ position: { x: 20, y: 20 } });
  await page.mouse.wheel(0, -2000);
  await expect.poll(() => scrollTop(page)).toBe(0);
  await decoded(page);
  expect(await scrollTop(page)).toBe(0);
});

test('FR-EXP-15 an existing file shows Replace with its size and age', async ({ page }) => {
  await openExport(page, {
    existing: [{ path: 'exports/Crypt.png', bytes: 12.3 * 1024 * 1024, ageMs: 2 * 86400_000 }],
  });
  await expandExport(page);
  await expect(start(page)).toHaveText('Replace');
  await expect(page.getByTestId('exp-panel-replace-note')).toHaveText(
    'Replaces Crypt.png (12.3 MB, 2 days ago)',
  );
  await page.getByTestId('exp-panel-format-jpeg').click();
  await expect(start(page)).toHaveText('Export');
  await expect(page.getByTestId('exp-panel-replace-note')).toBeHidden();
});

test('FR-EXP-11 WebP is disabled with its reason above 16383 px', async ({ page }) => {
  await openExport(page, { image: { w: 16384, h: 16384 } });
  await expandExport(page);
  const webp = page.getByTestId('exp-panel-format-webp');
  await expect(webp).toBeDisabled();
  await expect(page.getByTestId('exp-panel-format-png')).toBeEnabled();
  await page.getByTestId('exp-panel-format-webp-reason').hover();
  await expect(page.getByRole('tooltip')).toHaveText('WebP max 16383 px');
});

test('FR-EXP-28 Start waits for the original; FR-EXP-29 read-only disables it', async ({
  page,
}) => {
  await openExport(page, { originalReadyMs: null });
  await expandExport(page, false);
  expect((await calls(page)).filter((c) => c.cmd === 'project_prefetch_original')).toHaveLength(1);
  await expect(start(page)).toBeDisabled();
  await expect(page.getByTestId('exp-panel-start-reason')).toHaveText('Loading original…');
  await emit(page, 'project:original-ready', null);
  await expect(start(page)).toBeEnabled();
});

test('FR-EXP-29 read-only: the plan works, Start is disabled with the reason', async ({ page }) => {
  await openExport(page, { readOnly: 'original_changed' });
  await expandExport(page, false);
  await expect(page.getByTestId('exp-panel')).toHaveAttribute('data-state-panel', 'read-only');
  await setCells(page, '30', '40', '70');
  await expect(plan(page)).toHaveText('4200×5600 → 2100×2800 · 0.5× · exports/Crypt_70px.png');
  await expect(start(page)).toBeDisabled();
  await expect(page.getByTestId('exp-panel-start-reason')).toHaveText(
    'Read-only: the original image changed',
  );
});

test('FR-EXP-20 Cancel stops the export and leaves no file', async ({ page }) => {
  await openExport(page, { steps: 30, stepMs: 150 });
  await expandExport(page);
  await start(page).click();
  await expect(page.getByTestId('exp-panel-progress')).not.toHaveAttribute('aria-valuenow', '0');
  await page.getByTestId('exp-panel-cancel').click();
  await expect(page.getByTestId('exp-panel-progress')).toBeHidden();
  await expect(start(page)).toHaveText('Export');
  await expect(page.getByTestId('exp-toast')).toBeHidden();
  await expect(page.getByTestId('exp-panel-error')).toBeHidden();
  const st = await exportState(page);
  expect(st.existing).toEqual({});
  expect(st.running).toBeNull();
});

test('FR-EXP-18 a failed export shows the message, and Retry runs it again', async ({ page }) => {
  await openExport(page, { failRun: 'locked' });
  await expandExport(page);
  await start(page).click();
  await expect(page.getByTestId('exp-panel-error')).toContainText(
    'The file is in use (VTT or sync?)',
  );
  await page.getByTestId('exp-panel-retry').click();
  await expect(page.getByTestId('exp-toast')).toContainText('Exported Crypt.png');
  await expect(page.getByTestId('exp-panel-error')).toBeHidden();
});

test('FR-EXP-12 the WebP lossless fallback and an unsaved record add notices', async ({ page }) => {
  await openExport(page, { webpFallback: true, recordSaved: false });
  await expandExport(page);
  await page.getByTestId('exp-panel-format-webp').click();
  await expect(plan(page)).toContainText('exports/Crypt.webp');
  await start(page).click();
  await expect(page.getByTestId('exp-toast-fallback')).toBeVisible();
  await expect(page.getByTestId('exp-toast-unsaved')).toBeVisible();
});

test('FR-EXP-25 saved settings restore into the panel at open', async ({ page }) => {
  await openExport(page, {
    saved: {
      grid: { mode: 'cells', cols: 30, rows: 40 },
      target_px_per_square: 70,
      format: 'webp',
    },
  });
  // EDT's display size is on from export_get_settings alone (FR-EXP-26).
  await expect(page.getByTestId('edt-view-display')).toBeEnabled();
  await expandExport(page);
  await expect(page.getByTestId('exp-panel-grid-cols')).toHaveValue('30');
  await expect(page.getByTestId('exp-panel-target-ppsq')).toHaveValue('70');
  await expect(page.getByTestId('exp-panel-format-webp')).toHaveAttribute('data-state', 'checked');
  await expect(plan(page)).toHaveText('4200×5600 → 2100×2800 · 0.5× · exports/Crypt_70px.webp');
});

test('OQ-EXP-09 closing during an export asks inline, in warning colour, answers on one row', async ({
  page,
}) => {
  await openExport(page, { steps: 60, stepMs: 150 });
  await expandExport(page);
  await start(page).click();
  await expect(page.getByTestId('exp-panel-progress')).toBeVisible();
  await page.getByTestId('prj-panel-close').click();
  const ask = page.getByTestId('exp-panel-close-ask');
  await expect(ask).toBeVisible();
  await expect(ask).toHaveClass(/banner-warning/);
  const [confirm, keep] = await Promise.all([
    page.getByTestId('exp-panel-close-confirm').boundingBox(),
    page.getByTestId('exp-panel-close-keep').boundingBox(),
  ]);
  expect(Math.abs(confirm!.y - keep!.y)).toBeLessThan(1);
  await page.getByTestId('exp-panel-close-keep').click();
  await expect(ask).toBeHidden();
  await expect(page.getByTestId('exp-panel-progress')).toBeVisible();
});

test('FR-EXP-37 Keep transparency shows for a transparent image, on, and explains JPEG', async ({
  page,
}) => {
  await openExport(page, { transparent: true });
  await expandExport(page);
  const box = page.getByTestId('exp-panel-alpha');
  await expect(box).toBeChecked();
  await box.uncheck();
  await expect(box).not.toBeChecked();
  await box.check();
  await page.getByTestId('exp-panel-format-jpeg').click();
  await expect(box).toBeDisabled();
  await expect(box).not.toBeChecked();
  await expect(page.getByTestId('exp-panel-alpha-reason')).toHaveText(
    "JPEG can't store transparency",
  );
  // The saved value is unchanged by the format.
  await page.getByTestId('exp-panel-format-webp').click();
  await expect(box).toBeChecked();
  await expect(box).toBeEnabled();
});

test('FR-EXP-37 an opaque image has no Keep transparency checkbox', async ({ page }) => {
  await openExport(page);
  await expandExport(page);
  await expect(start(page)).toBeEnabled();
  await expect(page.getByTestId('exp-panel-alpha')).toBeHidden();
});

test('FR-PRE-19 FR-PRE-20 FR-PRE-21 a creature size takes the grid’s place on a token', async ({
  page,
}) => {
  await openExport(page, {
    name: 'Ogre',
    kind: 'token',
    image: { w: 1024, h: 1024 },
    transparent: true,
  });
  await expandExport(page);
  const size = page.getByTestId('exp-panel-creature-size');
  const grid = page.getByTestId('exp-panel-grid-mode');
  const target = page.getByTestId('exp-panel-target-ppsq');
  const pick = async (value: string) => {
    await size.click();
    await page
      .locator(`[data-testid="exp-panel-creature-size-option"][data-record-id="${value}"]`)
      .click();
  };
  // Ctrl+E focuses the section's first control; a token that never had a size uses the grid.
  await expect(size).toBeFocused();
  await expect(size).toHaveText(/Use the grid/);
  await expect(grid).toBeVisible();
  await expect(target).toBeDisabled();

  await pick('2');
  await expect(size).toHaveText(/Large 2/);
  await expect(grid).toBeHidden();
  await expect(page.getByTestId('exp-panel-grid-source')).toBeHidden();
  await target.fill('140');
  await expect(plan(page)).toContainText('1024×1024 → 280×280');
  await expect(plan(page)).toContainText('exports/Ogre_140px.png');
  await expect(page.getByTestId('edt-view-display')).toBeEnabled();
  await pick('0.5');
  await expect(plan(page)).toContainText('1024×1024 → 70×70');
  await start(page).click();
  await expect(page.getByTestId('exp-toast')).toContainText('Exported Ogre_140px.png');
  expect((await exportState(page)).starts.at(-1)!.settings).toMatchObject({
    creature_size: 0.5,
    target_px_per_square: 140,
  });

  // No grid is set: the target goes with the size.
  await pick('grid');
  await expect(grid).toBeVisible();
  await expect(target).toHaveValue('');
  await expect(plan(page)).toContainText('1024×1024 · Full resolution');
  // With one, both stay.
  await page.getByTestId('exp-panel-grid-source').fill('256');
  await target.fill('128');
  await pick('4');
  await expect(plan(page)).toContainText('→ 512×512');
  await pick('grid');
  await expect(page.getByTestId('exp-panel-grid-source')).toHaveValue('256');
  await expect(target).toHaveValue('128');
});

test('FR-PRE-19 a map has no creature size', async ({ page }) => {
  await openExport(page);
  await expandExport(page);
  await expect(page.getByTestId('exp-panel-grid-mode')).toBeVisible();
  await expect(page.getByTestId('exp-panel-creature-size')).toHaveCount(0);
});
