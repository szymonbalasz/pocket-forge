// The platform's own words (FR-PRJ-59): the reveal label and how a shortcut is written. Only text
// changes here; the keys themselves are `chord()`'s, where Cmd counts as Ctrl. Call these while
// rendering, not in a module constant, so a test's override applies.

/** Windows and Linux share one wording. */
export type Platform = 'mac' | 'other';

/** WKWebView's user agent says `Macintosh`. The user agent rather than `navigator.platform`, so
 *  tests get `other` on every machine (jsdom's and Playwright's never name a Mac). */
export function detectPlatform(userAgent: string): Platform {
  return userAgent.includes('Macintosh') ? 'mac' : 'other';
}

const detected = detectPlatform(typeof navigator === 'undefined' ? '' : navigator.userAgent);
let current = detected;

/** Tests only: another platform's wording; null goes back to the detected one. */
export function setPlatformForTest(platform: Platform | null): void {
  current = platform ?? detected;
}

/** The reveal entry in menus and its failure toast; the specs call it "Open in Explorer". */
export function revealLabel(): string {
  return current === 'mac' ? 'Show in Finder' : 'Open in Explorer';
}

const MAC_KEYS: Record<string, string> = { Ctrl: '⌘', Shift: '⇧', Alt: '⌥', Enter: '↩' };
/** Apple's modifier order: ⌥⇧⌘, then the key. */
const MAC_ORDER = ['Alt', 'Shift', 'Ctrl'];

/** A shortcut as the platform writes it, from `chord()`'s form: `Ctrl+Shift+Z` stays as it is, or
 *  becomes `⇧⌘Z` on macOS. */
export function shortcut(keys: string): string {
  if (current !== 'mac') return keys;
  const parts = keys.split('+');
  const key = parts.pop() ?? '';
  const modifiers = MAC_ORDER.filter((m) => parts.includes(m));
  return [...modifiers, key].map((k) => MAC_KEYS[k] ?? k).join('');
}

/** The same shortcut for `aria-keyshortcuts`: `Control+Enter`, or `Meta+Enter` on macOS. */
export function ariaShortcut(keys: string): string {
  return keys.replace('Ctrl', current === 'mac' ? 'Meta' : 'Control');
}
