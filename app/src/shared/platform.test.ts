import { afterEach, expect, test } from 'vitest';

import {
  ariaShortcut,
  detectPlatform,
  revealLabel,
  setPlatformForTest,
  shortcut,
} from './platform';

afterEach(() => setPlatformForTest(null));

test('FR-PRJ-59 the platform comes from the webview’s user agent', () => {
  const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML)';
  expect(detectPlatform(mac)).toBe('mac');
  for (const other of [
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML) Edg/143.0',
    'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML)',
    '',
  ])
    expect(detectPlatform(other)).toBe('other');
  // Tests get the shared wording on every machine, a Mac too.
  expect(revealLabel()).toBe('Open in Explorer');
});

test('FR-PRJ-59 Windows and Linux: Open in Explorer, and shortcuts as written', () => {
  setPlatformForTest('other');
  expect(revealLabel()).toBe('Open in Explorer');
  for (const k of ['Ctrl+Z', 'Ctrl+Shift+Z', 'Shift+[', 'Enter']) expect(shortcut(k)).toBe(k);
  expect(ariaShortcut('Ctrl+Enter')).toBe('Control+Enter');
});

test('FR-PRJ-59 macOS: Show in Finder, and Mac symbols in Apple’s order', () => {
  setPlatformForTest('mac');
  expect(revealLabel()).toBe('Show in Finder');
  const want = {
    'Ctrl+Z': '⌘Z',
    'Ctrl+Shift+Z': '⇧⌘Z',
    'Ctrl+0': '⌘0',
    'Ctrl+S': '⌘S',
    'Ctrl+E': '⌘E',
    'Ctrl+Enter': '⌘↩',
    'Shift+[': '⇧[',
    Enter: '↩',
  };
  for (const [keys, text] of Object.entries(want)) expect(shortcut(keys)).toBe(text);
  expect(ariaShortcut('Ctrl+Enter')).toBe('Meta+Enter');
});
