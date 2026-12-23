// Provider settings and status chip (provider spec §7, §13 thin e2e), mocked core (KQ-33).
import { expect, test } from '@playwright/test';

import { calls } from './mock-core';
import { mockProvider, type ProviderSeed } from './provider-mock';

const base: ProviderSeed = {
  mode: 'scenario',
  stored: null,
  connectivity: 'unknown',
  testResult: 'auth',
  testDelayMs: 0,
};

test('FR-PRV-07 fake mode shows the fake badge; FR-PRV-42 its balance at the left end', async ({
  page,
}) => {
  await mockProvider(page, { ...base, mode: 'fake' });
  const chip = page.getByTestId('prv-status-chip');
  await expect(chip).toHaveAttribute('data-state', 'fake');
  await expect(chip).toHaveText('Fake provider');
  const balance = page.getByTestId('prv-status-balance');
  await expect(balance).toHaveText('Balance 1,234 fake');
  // Bottom left: the first segment that shows, at the left edge of the window.
  const box = (await balance.boundingBox())!;
  const view = page.viewportSize()!;
  expect(box.x).toBeLessThan(24);
  expect(box.y + box.height).toBeGreaterThan(view.height - 32);
});

test('FR-PRV-06 FR-PRV-07 save clears the fields, stores the key and shows its suffix', async ({
  page,
}) => {
  await mockProvider(page, base);
  const chip = page.getByTestId('prv-status-chip');
  await expect(chip).toHaveAttribute('data-state', 'not_configured');
  await chip.click();
  await page.getByTestId('prv-settings-key').fill('dummy-key-abcd');
  await page.getByTestId('prv-settings-secret').fill('dummy-secret');
  await page.getByTestId('prv-settings-team').fill('team_1');
  await page.getByTestId('prv-settings-save').click();
  await expect(page.getByTestId('prv-settings-result')).toHaveAttribute('data-state', 'ok');
  await expect(page.getByTestId('prv-settings-key')).toHaveValue('');
  await expect(page.getByTestId('prv-settings-secret')).toHaveValue('');
  await expect(chip).toHaveAttribute('data-state', 'configured');
  await expect(chip).toHaveText('Scenario · configured …abcd');
  await expect(page.getByTestId('prv-status-balance')).toHaveText('Balance unknown');
  const sent = (await calls(page)).filter((c) => c.cmd.startsWith('provider_'));
  expect(sent).toContainEqual({
    cmd: 'provider_credentials_set',
    args: { input: { key: 'dummy-key-abcd', secret: 'dummy-secret' } },
  });
  expect(sent).toContainEqual({
    cmd: 'provider_settings_set',
    args: { input: { team_id: 'team_1', project_id: null } },
  });

  await page.getByTestId('prv-settings-clear').click();
  await expect(chip).toHaveAttribute('data-state', 'not_configured');
  await expect(page.getByTestId('prv-settings-stored')).toHaveText('No key stored.');
});

test('FR-PRV-07 test connection shows a spinner, then auth error links to settings', async ({
  page,
}) => {
  await mockProvider(page, { ...base, stored: 'k-wxyz', testDelayMs: 300 });
  const chip = page.getByTestId('prv-status-chip');
  await chip.click();
  await page.getByTestId('prv-settings-test').click();
  await expect(page.getByTestId('prv-settings-spinner')).toBeVisible();
  await expect(page.getByTestId('prv-settings-result')).toHaveText(
    'Scenario rejected the key and secret.',
  );
  await expect(chip).toHaveAttribute('data-state', 'auth_error');
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('prv-settings-panel')).toBeHidden();
  await chip.click();
  await expect(page.getByTestId('prv-settings-panel')).toBeVisible();
});

test('FR-PRV-07 an unreachable provider shows offline', async ({ page }) => {
  await mockProvider(page, { ...base, stored: 'k-wxyz', testResult: 'offline' });
  const chip = page.getByTestId('prv-status-chip');
  await chip.click();
  await page.getByTestId('prv-settings-test').click();
  await expect(chip).toHaveAttribute('data-state', 'offline');
  await expect(chip).toHaveText('offline');
  await expect(page.getByTestId('prv-status-balance')).toHaveAttribute('data-state', 'unknown');
});

test('FR-PRV-07 a working connection shows ok and the balance', async ({ page }) => {
  await mockProvider(page, { ...base, stored: 'k-wxyz', testResult: 'ok' });
  const chip = page.getByTestId('prv-status-chip');
  await chip.click();
  await page.getByTestId('prv-settings-test').click();
  await expect(page.getByTestId('prv-settings-result')).toHaveText('Connected.');
  await expect(chip).toHaveText('Scenario · ok');
  await expect(page.getByTestId('prv-status-balance')).toHaveText('Balance 1,234 CU');
});

test('FR-PRV-42 the balance follows a job and opens the settings', async ({ page }) => {
  await mockProvider(page, { ...base, stored: 'k-wxyz', connectivity: 'ok' });
  const balance = page.getByTestId('prv-status-balance');
  await expect(balance).toHaveText('Balance 1,234 CU');
  await page.evaluate(() => {
    const w = window as unknown as {
      __pfMockHandlers: Record<string, () => unknown>;
      __pfMock: { emit(event: string, payload: unknown): void };
    };
    w.__pfMockHandlers.provider_balance = () => ({
      kind: 'known',
      remaining: 1222,
      unit: 'CU',
      period_end: null,
    });
    w.__pfMock.emit('rgn:spend', { spend: 12, cap: 50 });
  });
  await expect(balance).toHaveText('Balance 1,222 CU');
  await balance.click();
  await expect(page.getByTestId('prv-settings-panel')).toBeVisible();
});

test('FR-PRV-28 the real provider shows a real-credits badge with the spend cap', async ({
  page,
}) => {
  await mockProvider(page, { ...base, stored: 'k-wxyz' });
  const real = page.getByTestId('prv-status-real');
  await expect(real).toHaveText('Real credits · no spend cap yet');
  await expect(real).toHaveAttribute('data-cap-set', 'false');
});

test('FR-PRV-28 the badge shows the session cap', async ({ page }) => {
  await mockProvider(page, { ...base, stored: 'k-wxyz', cap: 50 });
  await expect(page.getByTestId('prv-status-real')).toHaveText('Real credits · cap 0 / 50 CU');
});

test('FR-PRV-28 fake mode shows no real-credits badge', async ({ page }) => {
  await mockProvider(page, { ...base, mode: 'fake' });
  await expect(page.getByTestId('prv-status-chip')).toHaveAttribute('data-state', 'fake');
  await expect(page.getByTestId('prv-status-real')).toHaveCount(0);
});

test('FR-PRV-07 the rail Settings entry opens the provider settings; Esc closes them', async ({
  page,
}) => {
  await mockProvider(page, { ...base, mode: 'fake' });
  await page.getByTestId('prj-rail-settings').click();
  await expect(page.getByTestId('prv-settings-panel')).toBeVisible();
  await expect(page.getByTestId('prv-settings-key')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(page.getByTestId('prv-settings-panel')).toBeHidden();
});
