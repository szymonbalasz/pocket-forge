// PRM #77 thin e2e (prompt-helper §13) on the mocked core: write a brief → send → brief
// proposal → Save to brief → Undo.
import { expect, test } from '@playwright/test';

import { calls } from './mock-core';
import { drawRegion, openRgn } from './rgn-mock';

test('FR-PRM-52 FR-PRM-53 FR-PRM-55 write a brief → send → brief proposal → Save to brief → Undo', async ({
  page,
}) => {
  await openRgn(page);
  await drawRegion(page, [400, 500], [800, 900]);
  await page.getByTestId('prm-block-chat').click();
  const chat = page.getByTestId('prm-dock');
  await chat.getByTestId('prm-chat-consent-accept').click();
  await expect(chat.getByTestId('prm-chat-host')).toHaveText('Region edit');

  // Write a brief.
  const toggle = chat.getByTestId('prm-chat-brief-toggle');
  await expect(toggle).toContainText('No brief yet');
  await toggle.click();
  await chat.getByTestId('prm-chat-brief-text').fill('A dwarven mine one-shot.\nNext: the forge.');
  await expect(chat.getByTestId('prm-chat-brief-count')).toHaveText('41 / 4000');
  await chat.getByTestId('prm-chat-brief-save').click();
  await expect(chat.getByTestId('prm-chat-brief-save')).toBeDisabled();
  await toggle.click();
  await expect(toggle).toContainText('A dwarven mine one-shot.');

  // A reply with a brief proposal.
  await page.evaluate(() =>
    (window as unknown as { __pfMockHandlers: Record<string, (i: unknown) => unknown> })
      .__pfMockHandlers.prm_chat_fake_set_case!({ case: 'brief_proposal' }),
  );
  await chat.getByTestId('prm-chat-input').fill('add a forge hall');
  await chat.getByTestId('prm-chat-send').click();
  const card = chat.getByTestId('prm-chat-brief-proposal');
  await expect(card).toHaveCount(1);
  await expect(card.locator('code')).toHaveText(
    'Plan: add a forge hall\nDone: nothing yet.\nNext: follow the plan.',
  );
  await expect(chat.getByTestId('prm-chat-proposal')).toHaveCount(1);

  // Save to brief, then Undo.
  await chat.getByTestId('prm-chat-brief-proposal-save').click();
  await expect(card).toContainText('Saved');
  await expect(toggle).toContainText('Plan: add a forge hall');
  await chat.getByTestId('prm-chat-brief-undo').click();
  await expect(toggle).toContainText('A dwarven mine one-shot.');
  await expect(chat.getByTestId('prm-chat-brief-undo')).toHaveCount(0);

  const puts = (await calls(page)).filter((c) => c.cmd === 'prm_brief_put');
  type Put = { text: string; input?: { text: string } };
  expect(puts.map((c) => ((c.args as Put).input ?? (c.args as Put)).text)).toEqual([
    'A dwarven mine one-shot.\nNext: the forge.',
    'A dwarven mine one-shot.\nNext: the forge.',
  ]);
});
