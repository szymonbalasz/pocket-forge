// The presets' pure rules (FR-PRE-12, 15, 17).
import { expect, test } from 'vitest';

import type { Preset, PresetList, PromptHelper } from '../../api';
import { firstChoice, rowNotices, savedLines, setsGroup, summaryText, valuesOf } from './logic';

const preset = (id: string, kind: 'token' | 'item', builtin = false): Preset => ({
  id,
  kind,
  name: id,
  builtin,
  values: { shape: { aspect: '1:1', long_side: 1024 } },
});
const list = (last: PresetList['last']): PresetList => ({
  presets: [
    preset('builtin:i', 'item', true),
    preset('builtin:t', 'token', true),
    preset('T', 'token'),
  ],
  last,
});

test('FR-PRE-15 a new project starts on the last choice, else the first built-in of its kind', () => {
  expect(firstChoice(list({}), 'token')?.id).toBe('builtin:t');
  expect(firstChoice(list({ token: 'T' }), 'token')?.id).toBe('T');
  expect(firstChoice(list({ token: 'none' }), 'token')).toBeNull();
  expect(firstChoice(list({ token: 'none' }), 'item')?.id).toBe('builtin:i');
  expect(firstChoice(list({ token: 'gone' }), 'token')?.id).toBe('builtin:t');
  expect(firstChoice(null, 'token')).toBeNull();
});

test('FR-PRE-12 a deleted preset’s groups are unknown, so each of them counts', () => {
  expect(setsGroup(preset('T', 'token'), 'shape')).toBe(true);
  expect(setsGroup(preset('T', 'token'), 'packs')).toBe(false);
  expect(setsGroup(null, 'packs')).toBe(true);
});

test('§7 the summary names what was set', () => {
  expect(
    summaryText(
      {
        prompt_helpers: ['a', 'b'],
        size: { mode: 'ratio', aspect: '1:1', long_side: 1024 },
        controls: { background: 'transparent' },
        export: { target_px_per_square: 140, format: 'png' },
      },
      null,
    ),
  ).toBe('2 helpers · 1:1 · transparent · 140 px per square PNG');
  expect(
    summaryText(
      {
        prompt_helpers: ['a'],
        packs: [{ pack_id: 'P', name: 'Ink' }],
        export: { target_px_per_square: null, format: 'webp' },
      },
      'Flux',
    ),
  ).toBe('Flux · 1 helper · 1 pack · full resolution WEBP');
  expect(summaryText({ export: { format: 'png' } }, null)).toBe('PNG');
});

test('FR-PRE-08 the size fit’s own notices stay in the Size block', () => {
  const n = (code: string) => ({ code, message: code });
  expect(rowNotices([n('model_minimum'), n('ratio_changed')]).map((x) => x.code)).toEqual([
    'ratio_changed',
  ]);
});

test('FR-PRE-17 only helpers that are sent, picked packs and a wanted model are saved', () => {
  const helper = (id: string, patch: Partial<PromptHelper> = {}): PromptHelper => ({
    id,
    label: id.toUpperCase(),
    text: 'x',
    kinds: ['token'],
    default_on: false,
    builtin: false,
    hidden: false,
    modified: false,
    ...patch,
  });
  const helpers = [helper('a'), helper('b', { hidden: true }), helper('c', { default_on: true })];
  const setup = {
    helperIds: ['a', 'b', 'gone'] as string[] | null,
    shape: null,
    background: null,
    packs: [{ pack_id: 'P', name: 'Ink' }],
    model: { id: 'm', name: 'M' },
  };
  const all = valuesOf('token', setup, helpers, null, { packs: true, model: true });
  expect(all).toEqual({
    helpers: [{ id: 'a', label: 'A' }],
    packs: [{ pack_id: 'P', pack_name: 'Ink' }],
    model_id: 'm',
  });
  const none = valuesOf('token', { ...setup, helperIds: null }, helpers, null, {
    packs: false,
    model: false,
  });
  expect(none).toEqual({ helpers: [{ id: 'c', label: 'C' }] });
  expect(savedLines({ helpers: [] })).toEqual([{ what: 'Helpers', value: 'none' }]);
});
