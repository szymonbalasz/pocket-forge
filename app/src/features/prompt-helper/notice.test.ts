import { expect, test } from 'vitest';

import { PRIVACY_NOTICE } from './chatLogic';

test('FR-PRM-20 privacy notice v2 (Appendix C) names the overview, the edit list, the brief and the replay', () => {
  const [title, body] = PRIVACY_NOTICE;
  expect(title).toBe('Prompt chat sends data to Anthropic.');
  for (const part of [
    "the image of the region you're editing (or your structural sketch and references)",
    'an overview of the whole image',
    'the list of edits on it with their prompts',
    'your project brief',
    'earlier messages of the chat after a restart',
  ]) {
    expect(body).toContain(part);
  }
});
