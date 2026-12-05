// MCP slice 5 (window follows), on the mocked core (KQ-33): the core events an agent's tool calls
// cause, fired at the window, and the window following them without a click: the status segment
// (FR-MCP-22), an agent job's badge and read-only request (FR-RGN-52/53, FR-MCP-29), a foreign
// head bringing a new base image to the canvas (FR-PRJ-60, FR-MCP-20), a folder event
// (FR-PRJ-61), an agent export in the Export panel (FR-EXP-34) and a show request answered
// through the guards (FR-PRJ-62, FR-MCP-21).
import { expect, test, type Page } from '@playwright/test';

import { emit } from './mock-core';
import { drawMaskedRegion, inputsOf, openRgn } from './rgn-mock';

const REQUEST = {
  final_prompt: 'A flooded crypt, sent by the agent',
  model_id: 'fake-all-types',
  controls: { guidance: 7.5 },
};

/** Makes every iteration row an agent's, as pf-core's rows for `origin: "agent"` jobs. */
function agentRows(page: Page): Promise<void> {
  return page.evaluate((request) => {
    type Rec = Record<string, unknown>;
    const h = (window as unknown as { __pfMockHandlers: Record<string, (i: Rec) => unknown> })
      .__pfMockHandlers;
    const list = h.rgn_iterations_list!;
    h.rgn_iterations_list = (i) =>
      (list(i) as Rec[]).map((r) => ({ ...r, origin: 'agent', request }));
    h.project_show_answer = () => ({});
  }, REQUEST);
}

test('FR-MCP-20 FR-MCP-22 FR-MCP-29 FR-PRJ-60 FR-PRJ-61 FR-PRJ-62 FR-EXP-34 the window follows an agent’s changes without a click', async ({
  page,
}) => {
  await openRgn(page);
  await agentRows(page);

  // FR-MCP-22: the segment follows mcp:status and mcp:activity.
  const seg = page.getByTestId('mcp-status-agent');
  await expect(seg).toBeHidden();
  await emit(page, 'mcp:status', { serving: true, connections: 0 });
  await expect(seg).toHaveText('Agents on');
  await emit(page, 'mcp:status', { serving: true, connections: 1 });
  await emit(page, 'mcp:activity', { tool: 'job_wait', ok: true, at: new Date().toISOString() });
  await expect(seg).toHaveText('Agent connected');
  await expect(seg).toHaveAttribute('data-tooltip', /^1 connection · last tool: job_wait at /);

  // An agent job lands in the tracker: the `agent` badge; hovering shows its request read-only,
  // and the owner's prompt is untouched.
  await drawMaskedRegion(page, [400, 500], [800, 900]);
  await page.getByTestId('prm-block-prompt').fill('the owner’s own idea');
  await expect(page.getByTestId('rgn-panel-estimate')).toContainText('CU');
  await page.getByTestId('rgn-panel-submit').click();
  await page.getByTestId('rgn-confirm-ok').click();
  const badge = page.getByTestId('rgn-tracker-agent-badge');
  await expect(badge).toBeVisible();
  // walk-mcp L8: the chip's body opens the tooltip too, not only the badge.
  await page.getByTestId('rgn-tracker-item').first().locator('.rgn-tracker-n').hover();
  const tip = page.getByTestId('rgn-tracker-agent-prompt').first();
  await expect(tip).toContainText('Final prompt (as sent)');
  await expect(tip).toContainText(REQUEST.final_prompt);
  await expect(tip).toContainText('guidance');
  await page.mouse.move(5, 5);

  // FR-PRJ-60: an agent pick (a new base image, another caller's commit): the canvas opens it.
  await page.evaluate(() => {
    type Rec = Record<string, unknown>;
    const w = window as unknown as {
      __pfRgnMock: { state: () => { layers: Rec[]; revs: Rec[] }; commit: () => void };
      __pfMockSnapshot: Rec;
    };
    const s = w.__pfRgnMock.state();
    const base = { ...s.layers[0], id: 'base-agent', kind: 'base' };
    s.layers = [base];
    s.revs.push({ id: 'rev-agent-pick', seq: s.revs.length + 1, layers: [base], reason: 'accept' });
    w.__pfMockSnapshot.original_image_id = 'base-agent';
    w.__pfRgnMock.commit();
  });
  await expect
    .poll(async () => (await inputsOf(page, 'edt_tiles_open')).at(-1)?.image_id)
    .toBe('base-agent');
  await expect(page.getByTestId('prm-block-prompt')).toHaveValue('the owner’s own idea');
  // The owner's region and painted mask stay (window-owned, FR-MCP-31): no "paint a mask" hint.
  await expect(page.getByTestId('rgn-panel-mask-hint')).toBeHidden();
  await expect(page.getByTestId('edt-toolbar-mask-region')).toBeEnabled();

  // FR-PRJ-61: files an agent added to references/ are listed again.
  const before = (await inputsOf(page, 'project_folder_list')).length;
  await emit(page, 'project:folder-changed', {
    project_id: await openProjectId(page),
    folder: 'references',
  });
  await expect
    .poll(async () => (await inputsOf(page, 'project_folder_list')).length)
    .toBeGreaterThan(before);

  // FR-EXP-34: an agent's export shows as a non-blocking line, then its file, without a click
  // (the section opens by itself).
  await emit(page, 'export:progress', { export_id: 'agent-x1', phase: 'compose', fraction: 0.5 });
  const line = page.getByTestId('exp-panel-agent-run');
  await expect(line).toContainText('Agent export');
  await expect(line).toContainText('50 %');
  // walk-mcp L5: the right panel scrolls to it.
  await expect(line).toBeInViewport();
  await emit(page, 'export:done', {
    export_id: 'agent-x1',
    path: 'C:/pf-e2e/library/Maps/map/exports/map 70px.png',
    width: 2048,
    height: 2560,
    bytes: 1000,
    format: 'png',
    fallback: null,
    record_saved: true,
  });
  await expect(line).toHaveText(/Agent export: map 70px\.png/);

  // FR-PRJ-62: a show request for the open project is answered `opened` (no dialog open).
  const dir = await openProjectDir(page);
  await emit(page, 'project:show-requested', { request_id: 'show-1', path: dir });
  await expect
    .poll(async () => await inputsOf(page, 'project_show_answer'))
    .toEqual([{ request_id: 'show-1', outcome: 'opened' }]);
});

/** The open project's id and folder, as `project_get` answers. */
async function openProjectId(page: Page): Promise<string> {
  return page.evaluate(async () => {
    const t = (
      window as unknown as {
        __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<{ project_id: string }> };
      }
    ).__TAURI_INTERNALS__;
    return (await t.invoke('project_get', {})).project_id;
  });
}

async function openProjectDir(page: Page): Promise<string> {
  return page.evaluate(async () => {
    const t = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (c: string, a: unknown) => Promise<{ project_dir: string }>;
        };
      }
    ).__TAURI_INTERNALS__;
    return (await t.invoke('project_get', {})).project_dir;
  });
}
