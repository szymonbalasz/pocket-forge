// The search on Home (FR-PRJ-67–69): the field, and the line that names matches in the other
// sections. The query lives in the library store, so a section switch keeps it.
import { useEffect, type RefObject } from 'react';

import { dialogOpen } from '../../shared/dialogs';
import { SECTIONS } from './format';
import { isTextTarget } from './paste';
import { matches } from './search';
import { libraryStore, useLibraryState } from './store';

export function SearchField({ input }: { input: RefObject<HTMLInputElement | null> }) {
  const { query } = useLibraryState();

  // FR-PRJ-69: Ctrl+F or Cmd+F. The webview's own find bar never opens on Home.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== 'f')
        return;
      e.preventDefault();
      const field = input.current;
      if (!field || dialogOpen() || (isTextTarget(e.target) && e.target !== field)) return;
      field.focus();
      field.select();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [input]);

  return (
    <input
      ref={input}
      type="search"
      className="prj-home-search"
      data-testid="prj-home-search"
      aria-label="Search projects by name"
      placeholder="Search projects"
      autoComplete="off"
      spellCheck={false}
      value={query}
      onChange={(e) => libraryStore.setQuery(e.target.value)}
      onKeyDown={(e) => {
        // Esc also closes an input method's word list: that one isn't ours.
        if (e.key !== 'Escape' || e.nativeEvent.isComposing) return;
        e.preventDefault();
        libraryStore.setQuery('');
      }}
    />
  );
}

/** "Also in Tokens (2), Items (1)" (FR-PRJ-68); nothing without matches elsewhere. */
export function OtherSections({
  words,
  onPick,
}: {
  words: readonly string[];
  /** After the switch began: the button is gone, so the field takes the focus back. */
  onPick: () => void;
}) {
  const { section, elsewhere } = useLibraryState();
  const found = SECTIONS.filter((s) => s.id !== section)
    .map((s) => ({
      ...s,
      count: (elsewhere[s.id] ?? []).filter((name) => matches(name, words)).length,
    }))
    .filter((s) => s.count > 0);
  if (!words.length || !found.length) return null;
  return (
    <p className="prj-home-others muted" data-testid="prj-home-search-others">
      Also in{' '}
      {found.map((s, i) => (
        <span key={s.id}>
          {i > 0 && ', '}
          <button
            type="button"
            className="link"
            data-testid="prj-home-search-other"
            data-record-id={s.id}
            onClick={() => {
              void libraryStore.setSection(s.id);
              onPick();
            }}
          >
            {s.label} ({s.count})
          </button>
        </span>
      ))}
    </p>
  );
}
