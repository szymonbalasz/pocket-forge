// Name matching for the search on Home (FR-PRJ-67): every typed word appears somewhere in the
// name, in any order; case and accents don't count.

/** Letters Unicode doesn't split into a base letter and an accent. */
const PLAIN: Record<string, string> = {
  ł: 'l',
  ø: 'o',
  đ: 'd',
  ð: 'd',
  ħ: 'h',
  ı: 'i',
  ß: 'ss',
  æ: 'ae',
  œ: 'oe',
  þ: 'th',
};

/** Lower case without accents, however the text stores them (macOS may hand over either form). */
export function fold(text: string): string {
  return text
    .toLowerCase()
    .normalize('NFKD')
    .replace(/\p{M}/gu, '')
    .replace(/[łøđðħıßæœþ]/g, (c) => PLAIN[c] ?? c);
}

/** The words of a search; empty = no search. */
export function searchWords(query: string): string[] {
  return fold(query).split(/\s+/).filter(Boolean);
}

export function matches(name: string, words: readonly string[]): boolean {
  const folded = fold(name);
  return words.every((w) => folded.includes(w));
}
