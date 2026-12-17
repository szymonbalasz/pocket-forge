// PRM #77 thin e2e (prompt-helper §13) on the mocked core: History → open an old chat
// (read-only, Copy only) → Continue → send in the continued chat.
import { expect, test } from '@playwright/test';

import { calls } from './mock-core';
import { drawRegion, openRgn } from './rgn-mock';

test('FR-PRM-57 FR-PRM-58 FR-PRM-59 History → open an old chat → Continue → send', async ({
  page,
}) => {
  await openRgn(page);
  await drawRegion(page, [400, 500], [800, 900]);
  await page.getByTestId('prm-block-chat').click();
  const chat = page.getByTestId('prm-dock');
  await chat.getByTestId('prm-chat-consent-accept').click();
  await expect(chat.getByTestId('prm-chat-host')).toHaveText('Region edit');

  await chat.getByTestId('prm-chat-input').fill('make this a kitchen');
  await chat.getByTestId('prm-chat-send').click();
  await expect(chat.getByTestId('prm-chat-proposal')).toHaveCount(1);
  await chat.getByTestId('prm-chat-new').click();
  await expect(chat.getByTestId('prm-chat-divider')).toHaveText('New chat');
  await chat.getByTestId('prm-chat-input').fill('a pantry');
  await chat.getByTestId('prm-chat-send').click();
  await expect(chat.getByTestId('prm-chat-proposal')).toHaveCount(1);

  await chat.getByTestId('prm-chat-history').click();
  const items = chat.getByTestId('prm-chat-history-item');
  await expect(items).toHaveCount(2);
  await expect(items.nth(0)).toContainText('Current');
  await expect(items.nth(1)).toContainText('make this a kitchen');
  await items.nth(1).click();
  const view = chat.getByTestId('prm-chat-history-view');
  await expect(view).toContainText('make this a kitchen');
  await expect(view.getByTestId('prm-chat-proposal-copy')).toHaveCount(1);
  await expect(chat.getByTestId('prm-chat-proposal-replace')).toHaveCount(0);
  await expect(chat.getByTestId('prm-chat-input')).toHaveCount(0);

  await chat.getByTestId('prm-chat-history-continue').click();
  const transcript = chat.getByTestId('prm-chat-transcript');
  await expect(transcript).toContainText('make this a kitchen');
  await expect(transcript).not.toContainText('a pantry');
  await expect(chat.getByTestId('prm-chat-divider')).toContainText('Continued from the chat of');
  await expect(chat.getByTestId('prm-chat-fresh-session')).toHaveText(
    'New session: earlier messages re-sent as text.',
  );
  await chat.getByTestId('prm-chat-input').fill('back to the kitchen');
  await chat.getByTestId('prm-chat-send').click();
  await expect(chat.getByTestId('prm-chat-proposal')).toHaveCount(2);
  const sent = (await calls(page)).filter((c) => c.cmd === 'prm_chat_thread_continue');
  expect(sent).toHaveLength(1);
});
