// The editor's tooltips name shortcuts the platform's way (FR-PRJ-59's wording rule).
import { cleanup, render } from '@testing-library/react';
import { Tooltip } from 'radix-ui';
import { afterEach, beforeEach, expect, test } from 'vitest';

import { setPlatformForTest, type Platform } from '../../shared/platform';
import { projectStore } from '../../store/project';
import { EditorPicker } from './CandidatePicker';
import { EditorStatus } from './EditorStatus';
import { EditorToolbar } from './EditorToolbar';
import { editorStore } from './store';

beforeEach(() => {
  projectStore.reset();
  editorStore.reset();
});
afterEach(() => {
  cleanup();
  setPlatformForTest(null);
  editorStore.reset();
});

function tips(platform: Platform): string[] {
  setPlatformForTest(platform);
  editorStore.set({
    image: { w: 64, h: 64 },
    pxPerSquare: { source: 64, target: 32 },
    picker: {
      candidates: [{ id: 'c1', index: 1, status: 'ready', starred: false }],
      selectedId: 'c1',
      handlers: { onAccept: () => undefined, onStar: () => undefined, onDiscard: () => undefined },
    },
  });
  const { container } = render(
    <Tooltip.Provider>
      <EditorToolbar />
      <EditorStatus />
      <EditorPicker />
    </Tooltip.Provider>,
  );
  return [...container.querySelectorAll('[data-tooltip]')].map((e) =>
    e.getAttribute('data-tooltip')!,
  );
}

test('FR-PRJ-59 Windows and Linux keep Ctrl and Shift in the editor’s tooltips', () => {
  const all = tips('other');
  for (const t of [
    'Nothing to undo (Ctrl+Z)',
    'Redo (Ctrl+Shift+Z)',
    'Hardness (Shift+[ and Shift+])',
    'Fit (Ctrl+0)',
    'Actual pixels: 1 image px = 1 screen px (Ctrl+1)',
    'Display size: 32 px per square in the VTT (Ctrl+2)',
    'Accept the selected candidate (Enter)',
  ])
    expect(all).toContain(t);
});

test('FR-PRJ-59 macOS shows Mac symbols in the editor’s tooltips, and no Ctrl', () => {
  const all = tips('mac');
  for (const t of [
    'Nothing to undo (⌘Z)',
    'Redo (⇧⌘Z)',
    'Hardness (⇧[ and ⇧])',
    'Fit (⌘0)',
    'Actual pixels: 1 image px = 1 screen px (⌘1)',
    'Display size: 32 px per square in the VTT (⌘2)',
    'Accept the selected candidate (↩)',
  ])
    expect(all).toContain(t);
  expect(all.join('\n')).not.toMatch(/Ctrl|Shift|Enter/);
});
