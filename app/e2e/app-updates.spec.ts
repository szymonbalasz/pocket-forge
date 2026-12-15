// App updates on the mocked core (app-updates §13 thin e2e, KQ-33): Settings → App, check →
// available → Install & restart through the close guards, the progress modal, errors with
// Retry, and a build without updates. The commands and `app:update-progress` are mocked here
// over e2e/mock-core.ts; no test reaches GitHub (FR-UPD-21).
import { expect, test, type Page } from '@playwright/test';

import { calls, defaultSeed, emit, mockCore, openFirstCard, type MockSeed } from './mock-core';

interface UpdMock {
  /** `app_update_check`'s answer: `available`, `up_to_date`, or an error code. */
  check: string;
  /** `app_update_install`: `hang` (downloading until the test ends), or an error code. */
  install: string;
}

/** A release build with updates on, and the two commands answering from `window.__pfUpd`. */
async function updMock(page: Page, mock: UpdMock): Promise<void> {
  await page.addInitScript((m: UpdMock) => {
    type Rec = Record<string, unknown>;
    const w = window as unknown as Rec & { __pfUpd: UpdMock };
    w.__pfUpd = m;
    const h = (w.__pfMockHandlers ??= {}) as Record<string, (i: Rec) => unknown>;
    const fail = (code: string) => Promise.reject({ code, message: `mock ${code}` });
    h.app_info = () => ({
      version: '0.1.4',
      commit: 'abc1234',
      updates: true,
      provider_mode: 'fake',
      data_dir: 'C:/pf-e2e/data',
      library_overridden: true,
      warnings: [],
    });
    h.app_update_check = () => {
      const c = w.__pfUpd.check;
      if (c === 'available')
        return { status: 'available', current: '0.1.4', version: '0.1.5', notes: 'abc1234 x' };
      if (c === 'up_to_date') return { status: 'up_to_date', current: '0.1.4' };
      return fail(c);
    };
    h.app_update_install = () =>
      w.__pfUpd.install === 'hang' ? new Promise(() => undefined) : fail(w.__pfUpd.install);
  }, mock);
}

const setMock = (page: Page, mock: Partial<UpdMock>) =>
  page.evaluate((m) => Object.assign((window as unknown as { __pfUpd: object }).__pfUpd, m), mock);

const installs = async (page: Page) =>
  (await calls(page)).filter((c) => c.cmd === 'app_update_install').length;

async function openSettings(page: Page): Promise<void> {
  await page.getByTestId('prj-rail-settings').click();
  await expect(page.getByTestId('upd-row')).toBeVisible();
}

async function checkToAvailable(page: Page): Promise<void> {
  await openSettings(page);
  await page.getByTestId('upd-row-check').click();
  await expect(page.getByTestId('upd-row-available')).toHaveText('Update available 0.1.4 → 0.1.5');
}

test('FR-UPD-02 FR-UPD-03 a build without updates shows the version only', async ({ page }) => {
  await mockCore(page);
  await page.goto('/');
  await openSettings(page);
  await expect(page.getByTestId('upd-row-version')).toHaveText('Version 0.1.0 (local build)');
  await expect(page.getByTestId('upd-row').getByRole('button')).toHaveCount(0);
  expect((await calls(page)).some((c) => c.cmd === 'app_update_check')).toBe(false);
});

test('FR-UPD-04 FR-UPD-07 check → available → Install & restart → the progress modal', async ({
  page,
}) => {
  await updMock(page, { check: 'available', install: 'hang' });
  await mockCore(page);
  await page.goto('/');
  await checkToAvailable(page);
  await expect(page.getByTestId('upd-row-version')).toHaveText('Version 0.1.4 (abc1234)');
  await page.getByTestId('upd-row-install').click();
  const modal = page.getByTestId('upd-progress');
  await expect(modal).toBeVisible();
  await expect(page.getByTestId('upd-progress-text')).toHaveText('Updating to 0.1.5…');
  await expect(modal.getByRole('button')).toHaveCount(0);
  await emit(page, 'app:update-progress', { downloaded: 450, total: 1000 });
  await expect(page.getByTestId('upd-progress-text')).toHaveText('Updating to 0.1.5… 45 %');
  await page.keyboard.press('Escape');
  await expect(modal).toBeVisible();
  expect(await installs(page)).toBe(1);
});

test('FR-UPD-08 on unsaved: Dismiss installs nothing; Close anyway installs', async ({ page }) => {
  const seed: MockSeed = {
    ...defaultSeed,
    projects: [{ ...defaultSeed.projects[0]!, pendingSave: true }],
  };
  await updMock(page, { check: 'available', install: 'hang' });
  await mockCore(page, seed);
  await page.goto('/');
  await openFirstCard(page);
  await expect(page.getByTestId('prj-panel')).toBeVisible();
  await checkToAvailable(page);

  await page.getByTestId('upd-row-install').click();
  // Settings closes so the close question is in view; nothing is downloaded yet.
  await expect(page.getByTestId('prj-error')).toHaveAttribute('data-code', 'unsaved');
  await page.getByTestId('prj-error').getByRole('button', { name: 'Dismiss' }).click();
  await expect(page.getByTestId('prj-error')).toHaveCount(0);
  await expect(page.getByTestId('upd-progress')).toHaveCount(0);
  expect(await installs(page)).toBe(0);
  await expect(page.getByTestId('prj-panel')).toBeVisible();

  await openSettings(page);
  await page.getByTestId('upd-row-install').click();
  await page.getByTestId('prj-panel-close-anyway').click();
  await expect(page.getByTestId('upd-progress')).toBeVisible();
  expect(await installs(page)).toBe(1);
  // The project closed before the download: the window is on Home.
  await expect(page.getByTestId('prj-home-card').first()).toBeAttached();
});

test('FR-UPD-06 each error shows in the row with Retry; the app stays as it was', async ({
  page,
}) => {
  await updMock(page, { check: 'offline', install: 'bad_signature' });
  await mockCore(page);
  await page.goto('/');
  await openSettings(page);
  await page.getByTestId('upd-row-check').click();
  const error = page.getByTestId('upd-row-error');
  for (const [code, text] of [
    ['offline', /Can’t reach the update server/],
    ['no_release', /No update found on GitHub right now\. Try again later\./],
    ['bad_release', /isn’t valid/],
  ] as const) {
    await setMock(page, { check: code });
    if (code !== 'offline') await page.getByTestId('upd-row-retry').click();
    await expect(error).toHaveAttribute('data-code', code);
    await expect(error).toHaveText(text);
  }
  await setMock(page, { check: 'available' });
  await page.getByTestId('upd-row-retry').click();
  await page.getByTestId('upd-row-install').click();
  // The install failed: Settings opens again on the row's error.
  await expect(error).toHaveAttribute('data-code', 'bad_signature');
  await expect(error).toHaveText(/signature doesn’t match\. Nothing was installed\./);
  await expect(page.getByTestId('upd-progress')).toHaveCount(0);
  await setMock(page, { install: 'install_failed' });
  await page.getByTestId('upd-row-retry').click();
  await expect(error).toHaveAttribute('data-code', 'install_failed');
  expect(await installs(page)).toBe(2);
});
