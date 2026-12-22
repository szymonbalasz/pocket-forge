import { expect, test } from 'vitest';

import { matches, searchWords } from './search';

const hit = (name: string, query: string) => matches(name, searchWords(query));

test('FR-PRJ-67 every typed word must appear somewhere in the name, in any order', () => {
  expect(hit('Old Flooded Crypt', 'crypt old')).toBe(true);
  expect(hit('Old Flooded Crypt', '  flood   cry ')).toBe(true);
  expect(hit('Old Flooded Crypt', 'crypt tower')).toBe(false);
  expect(hit('Crypt-02_final', '02 crypt')).toBe(true);
});

test('FR-PRJ-67 case and accents don’t count, on either side', () => {
  expect(hit('Forêt Noire', 'FORET')).toBe(true);
  expect(hit('Foret', 'forêt')).toBe(true);
  expect(hit('Łódź Żółw', 'lodz zolw')).toBe(true);
  expect(hit('Lodz', 'łódź')).toBe(true);
  expect(hit('Straße', 'strasse')).toBe(true);
  expect(hit('Ærø', 'aero')).toBe(true);
});

test('FR-PRJ-67 a name matches however it stores its accents', () => {
  const name = 'Forêt';
  expect(name.normalize('NFD')).not.toBe(name.normalize('NFC'));
  expect(hit(name.normalize('NFD'), 'forêt'.normalize('NFC'))).toBe(true);
  expect(hit(name.normalize('NFC'), 'forêt'.normalize('NFD'))).toBe(true);
});

test('FR-PRJ-67 spaces alone are no search', () => {
  expect(searchWords('   ')).toEqual([]);
});
