// The prompt chat (BL-67, #77) on the fake chat: what a turn tells the chat, the brief and its
// proposals, History with Continue, and a restart in the middle of a chat.
import { copyFileSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { typicalMap } from '../lib/fixture.mjs';
import { step } from '../lib/steps.mjs';
import { filesIn, readJson } from '../lib/ui.mjs';

const NAME = 'Flooded vault';
const IMAGE = { w: 2100, h: 2800 };
/** The generated map's small room, bottom left. */
const ROOM = { x: 120, y: 1940, w: 390, h: 250 };
const FIRST = 'make this room a wine cellar';
const BRIEF = 'A flooded vault for level 3.\nNext: the guard room.';
const ASK = 'add a forge hall and update the brief';
const PROPOSED = `Plan: ${ASK}\nDone: nothing yet.\nNext: follow the plan.`;

const chatDir = (w) => join(w.state.dir, '.pforge', 'chat');
const threadFile = (w, id) => join(chatDir(w), `${id}.json`);
const brief = (w) => readJson(join(chatDir(w), 'brief.json'));
/** The thread nothing has replaced: the one on screen. */
const current = (w) =>
  filesIn(chatDir(w))
    .filter((f) => f !== 'brief.json')
    .map((f) => readJson(join(chatDir(w), f)))
    .find((t) => !t.retired_at);

const replies = (w) => w.ui.id('prm-chat-transcript').locator('.is-reply');

/** Types `text`, sends it and returns the finished reply's text. */
async function send(w, text) {
  const { check, ui } = w;
  const n = await replies(w).count();
  await ui.id('prm-chat-input').fill(text);
  await ui.id('prm-chat-send').click();
  await check.until('a reply comes', () => replies(w).count(), n + 1);
  await check.until('and ends', () => replies(w).last().getAttribute('aria-busy'), 'false');
  await check.until('it is saved', () => current(w)?.turns.at(-1).state, 'done');
  return replies(w).last().textContent();
}

/** Each of `lines` is a whole line of `reply`. */
function says(w, reply, lines) {
  const all = reply.split('\n');
  for (const line of lines) w.check.ok(`the chat was told "${line}"`, all.includes(line));
}

const regionText = ({ x, y, w, h }) => `x ${x}, y ${y}, ${w}×${h} px`;

export default {
  title: 'Prompt chat: context, edit log, brief, History, restart',
  // The fake reply starts with the [Project] block the turn carried.
  env: { PF_FAKE_CHAT_CASE: 'quote_project' },
  steps: [
    step(
      'Open a map, draw a region, paint',
      async (w) => {
        const { app, ui, state } = w;
        const file = join(w.dir, `${NAME}.png`);
        copyFileSync(typicalMap(), file);
        await app.start();
        state.dir = await ui.newMap(file, NAME);
        await ui.openMap(NAME);
        state.region = await ui.drawRegion(IMAGE, ROOM);
        await ui.paint(IMAGE, state.region);
        await ui.saved();
      },
      { dialog: true },
    ),

    step('Open the chat and accept the notice', async (w) => {
      const { check, ui } = w;
      await ui.id('prm-block-prompt').fill('a room');
      await ui.id('prm-block-chat').click();
      await ui.id('prm-chat-consent-accept').click();
      await check.until('it is the fake chat', () => ui.text('prm-chat-fake'), 'Fake chat');
      await check.until('for Region edit', () => ui.text('prm-chat-host'), 'Region edit');
      await check.until(
        'the strip names the crop, the mask and the overview',
        () => ui.text('prm-chat-preview'),
        (t) => /crop \d+×\d+ \+ mask \+ overview · prompt/.test(t),
      );
      check.eq('and shows both images', await ui.id('prm-chat-preview').locator('img').count(), 2);
    }),

    step('The first message carries the overview and the region', async (w) => {
      const { check, state } = w;
      const reply = await send(w, FIRST);
      says(w, reply, [
        'Brief: (none yet)',
        'Map: 2100×2800 px',
        'Overview: image 2',
        `Current region: ${regionText(state.region)} (of 2100×2800), bottom left`,
        'Edits on the map now, oldest first:',
        `Base: ${NAME}.png`,
      ]);
      check.ok('no edit is listed yet', !/^1\. /m.test(reply.split('[/Project]')[0]));
      const { context } = current(w).turns[0];
      check.eq(
        'the images on record',
        context.images.map((i) => i.id),
        ['rgn:overlay', 'map:overview'],
      );
    }),

    step('Replace the prompt, generate, accept', async (w) => {
      const { app, check, ui, state } = w;
      state.first = current(w).id;
      await ui.id('prm-chat-proposal-replace').click();
      await check.until(
        'the prompt is the proposal',
        () => ui.id('prm-block-prompt').inputValue(),
        FIRST,
      );
      await ui.generate({ limits: { cap: 50, threshold: 10 } });
      await check.until('three candidates', () => ui.id('edt-picker-item').count(), 3);
      await ui.id('edt-picker-item').first().click();
      await ui.id('edt-picker-accept').click();
      await check.until(
        'it is accepted',
        () => ui.attr('rgn-tracker-item', 'data-accepted'),
        'true',
      );
      await check.until(
        'a new chat starts and says why',
        () => ui.text('prm-chat-divider'),
        (t) => /^New chat after accepting r\d+$/.test(t.trim()),
      );
      await app.page.keyboard.press('Control+s');
    }),

    step('The next message lists the edit', async (w) => {
      const { check, state } = w;
      state.firstBytes = readFileSync(threadFile(w, state.first), 'utf8');
      const reply = await send(w, 'what next');
      says(w, reply, [
        'Overview: image 2',
        `Base: ${NAME}.png`,
        `1. ${regionText(state.region)}, bottom left: "${FIRST}"`,
      ]);
      const t = current(w);
      state.second = t.id;
      check.eq(
        'the new chat follows the first',
        [t.previous_thread_id, t.started_after.reason],
        [state.first, 'accepted'],
      );
    }),

    step('Write a brief; the next message carries it', async (w) => {
      const { check, ui } = w;
      const toggle = ui.id('prm-chat-brief-toggle');
      await check.until(
        'there is none yet',
        () => toggle.innerText(),
        (t) => t.includes('No brief yet'),
      );
      await toggle.click();
      await ui.id('prm-chat-brief-text').fill(BRIEF);
      await ui.id('prm-chat-brief-save').click();
      await check.until('it is on disk', () => brief(w).text, BRIEF);
      await toggle.click();
      await check.until(
        'collapsed, it shows its first line',
        () => toggle.innerText(),
        (t) => t.includes(BRIEF.split('\n')[0]),
      );
      const reply = await send(w, 'read the brief');
      says(w, reply, ['Brief:', ...BRIEF.split('\n')]);
      const asked = current(w).turns.at(-2);
      check.eq(
        'the message records which brief it sent',
        asked.context.brief_updated_at,
        brief(w).updated_at,
      );
    }),

    step('Quit in the middle of the chat and start again', async (w) => {
      const { app, check, ui, state } = w;
      await ui.saved();
      await ui.quit();
      await app.start({ PF_FAKE_CHAT_CASE: 'brief_proposal' });
      await ui.openMap(NAME);
      await check.until('the chat panel is open again', () => ui.id('prm-dock').isVisible());
      await check.until(
        'with the same chat',
        () => ui.text('prm-chat-transcript'),
        (t) => t.includes('what next') && t.includes('read the brief'),
      );
      await check.until(
        'it will send the earlier messages again',
        () => ui.text('prm-chat-fresh-session'),
        'New session: earlier messages re-sent as text.',
      );
      await send(w, ASK);
      const t = current(w);
      check.eq('the chat goes on in the same file', [t.id, t.turns.length], [state.second, 6]);
      check.eq('in a new session', t.turns.at(-2).fresh_session, true);
      await check.until(
        'the note is gone',
        async () => !(await ui.id('prm-chat-fresh-session').isVisible()),
      );
    }),

    step('Save the proposed brief, then undo', async (w) => {
      const { check, ui } = w;
      const card = ui.id('prm-chat-brief-proposal');
      check.eq('the reply proposes a brief', await card.locator('code').textContent(), PROPOSED);
      check.eq('nothing changed by itself', brief(w).text, BRIEF);
      await ui.id('prm-chat-brief-proposal-save').click();
      await check.until('Save to brief writes it', () => brief(w).text, PROPOSED);
      await check.until(
        'the card says so',
        () => card.innerText(),
        (t) => /Saved \d/.test(t),
      );
      await ui.id('prm-chat-brief-undo').click();
      await check.until('Undo puts the old one back', () => brief(w).text, BRIEF);
      await check.until(
        'and shows it',
        () => ui.text('prm-chat-brief-toggle'),
        (t) => t.includes(BRIEF.split('\n')[0]),
      );
    }),

    step('Open the first chat in History', async (w) => {
      const { check, ui, state } = w;
      await ui.id('prm-chat-history').click();
      const items = ui.id('prm-chat-history-item');
      await check.until('both chats are listed', () => items.count(), 2);
      check.ok('the shown one is marked', (await items.nth(0).innerText()).includes('Current'));
      await items.nth(1).click();
      await check.until(
        'the first chat opens',
        () => ui.attr('prm-chat-history-view', 'data-record-id'),
        state.first,
      );
      check.ok('with its message', (await ui.text('prm-chat-history-view')).includes(FIRST));
      check.eq(
        'read-only',
        [await ui.id('prm-chat-input').count(), await ui.id('prm-chat-proposal-replace').count()],
        [0, 0],
      );
    }),

    step('Continue it and send', async (w) => {
      const { check, ui, state } = w;
      await ui.id('prm-chat-history-continue').click();
      await check.until(
        'the divider names the old chat',
        () => ui.text('prm-chat-divider'),
        (t) => t.includes('Continued from the chat of'),
      );
      const shown = await ui.text('prm-chat-transcript');
      check.ok(
        'its messages are here, not the second chat’s',
        shown.includes(FIRST) && !shown.includes('what next'),
      );
      await check.until('they will be sent again', () =>
        ui.id('prm-chat-fresh-session').isVisible(),
      );
      await send(w, 'back to the cellar');
      const t = current(w);
      check.eq(
        'a third chat, copied from the first',
        [t.continued_from, t.previous_thread_id, t.turns.length],
        [state.first, state.second, 4],
      );
      check.eq('in a new session', t.turns.at(-2).fresh_session, true);
      check.eq(
        'the first chat’s file did not change',
        readFileSync(threadFile(w, state.first), 'utf8'),
        state.firstBytes,
      );
    }),
  ],
};
