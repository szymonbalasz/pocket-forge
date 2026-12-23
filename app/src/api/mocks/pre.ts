// Mock of the preset commands (token-item-presets §9) for Vitest and Playwright: the four
// built-ins of Appendix A, `pre_list` / `_save` / `_delete` / `_set_last` with the core's checks,
// and `pre_resolve` over the other mocks' helpers, packs, capabilities, size fit and export
// settings. A save or a delete emits `pre:changed` with the full list.
//
// Like the other mocks it is **self-contained** (Playwright serialises it with `toString()`):
// nothing outside the function body is referenced. Never imported by app code.
import type { Preset, PresetKind, PresetList, PresetNotice, PresetValues } from '../types';

export interface PreMockSeed {
  /** The user's presets. */
  presets?: Preset[];
  last?: PresetList['last'];
}

export function installPreMock(seed: PreMockSeed = {}): void {
  type Rec = Record<string, unknown>;
  type Caps = {
    controls: { name: string; role: string; allowed: unknown[] }[];
    slots: unknown[];
    output_size?: { mode: string; allowed?: string[] } | null;
  };
  const w = window as unknown as Rec;
  const handlers = (w.__pfMockHandlers ??= {}) as Record<string, (input: Rec) => unknown>;
  const fail = (code: string, message: string, field?: string) =>
    Promise.reject({ code, message, ...(field ? { field } : {}) });
  const emit = (event: string, payload: unknown) =>
    (
      (w.__pfMock ?? w.__pfVitestCore) as { emit?: (e: string, p: unknown) => void } | undefined
    )?.emit?.(event, payload);
  /** Another command's answer; undefined when neither a mock nor the fake core knows it. */
  const ask = async (cmd: string, input: Rec = {}): Promise<unknown> => {
    if (handlers[cmd]) return handlers[cmd](input);
    const core = w.__TAURI_INTERNALS__ as { invoke(c: string, a: Rec): Promise<unknown> };
    return core.invoke(cmd, { input }).catch(() => undefined);
  };

  const builtin = (
    slug: string,
    kind: PresetKind,
    name: string,
    helpers: [string, string][],
    aspect: string,
    background: 'transparent' | 'opaque',
  ): Preset => ({
    id: `builtin:${slug}`,
    kind,
    name,
    builtin: true,
    values: {
      helpers: helpers.map(([id, label]) => ({ id: `builtin:${id}`, label })),
      shape: { aspect, long_side: 1024 },
      background,
      export: { ...(kind === 'token' ? { target_px_per_square: 140 } : {}), format: 'png' },
    },
  });
  const noText: [string, string] = ['no-text', 'No text'];
  const single: [string, string] = ['item-single', 'Single item'];
  const builtins: Preset[] = [
    builtin(
      'token-top-down',
      'token',
      'Token, top-down',
      [['token-single', 'Single creature'], noText],
      '1:1',
      'transparent',
    ),
    builtin(
      'token-portrait',
      'token',
      'Token, portrait',
      [['token-portrait', 'Portrait'], noText],
      '1:1',
      'transparent',
    ),
    builtin(
      'item-icon',
      'item',
      'Item, icon',
      [single, ['item-icon', 'Icon'], noText],
      '1:1',
      'transparent',
    ),
    builtin(
      'item-illustration',
      'item',
      'Item, illustration',
      [single, ['item-plain-bg', 'Plain background'], noText],
      '4:5',
      'opaque',
    ),
  ];

  const copy = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
  const s = {
    items: copy(seed.presets ?? []),
    last: { ...(seed.last ?? {}) } as PresetList['last'],
    ids: 0,
  };
  const all = () => [
    ...builtins,
    ...[...s.items].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())),
  ];
  const list = (kind?: unknown): PresetList => ({
    presets: copy(all().filter((p) => kind === undefined || p.kind === kind)),
    last: { ...s.last },
  });

  handlers.pre_list = (input) => list(input.kind);

  handlers.pre_save = (input) => {
    const id = input.id as string | undefined;
    const kind = input.kind as PresetKind;
    const name = String(input.name ?? '').trim();
    if (id?.startsWith('builtin:'))
      return fail('invalid_input', 'a built-in preset can’t be changed', 'id');
    if (kind !== 'token' && kind !== 'item') return fail('invalid_input', 'no such kind', 'kind');
    if (name.length < 1 || [...name].length > 40)
      return fail('invalid_input', 'a preset name is 1 to 40 characters', 'name');
    const old = s.items.find((p) => p.id === id);
    if (id && !old) return fail('not_found', 'no such preset', 'id');
    if (old && old.kind !== kind) return fail('invalid_input', 'the kind can’t change', 'kind');
    if (
      all().some(
        (p) => p.kind === kind && p.id !== id && p.name.toLowerCase() === name.toLowerCase(),
      )
    )
      return fail('name_taken', `a preset is already called ${name}`, 'name');
    if (!id && s.items.length >= 40) return fail('too_many', 'at most 40 presets of your own');
    const saved: Preset = {
      id: id ?? `01JPREMOCK${String(++s.ids).padStart(16, '0')}`,
      kind,
      name,
      values: copy(input.values as PresetValues),
      builtin: false,
    };
    // As the core stores it: full resolution is an absent target.
    if (saved.values.export?.target_px_per_square === null)
      delete saved.values.export.target_px_per_square;
    if (old) s.items[s.items.indexOf(old)] = saved;
    else s.items.push(saved);
    emit('pre:changed', list());
    return copy(saved);
  };

  handlers.pre_delete = (input) => {
    const id = String(input.id);
    if (id.startsWith('builtin:'))
      return fail('invalid_input', 'a built-in preset can’t be deleted', 'id');
    if (!s.items.some((p) => p.id === id)) return fail('not_found', 'no such preset', 'id');
    s.items = s.items.filter((p) => p.id !== id);
    for (const k of ['token', 'item'] as const) if (s.last[k] === id) delete s.last[k];
    emit('pre:changed', list());
    return {};
  };

  handlers.pre_set_last = (input) => {
    const id = input.preset_id as string | null;
    const kind = input.kind as PresetKind;
    if (id !== null && !all().some((p) => p.id === id && p.kind === kind))
      return fail('not_found', 'no such preset', 'preset_id');
    s.last[kind] = id ?? 'none';
    return {};
  };

  const ratio = (v: string) => {
    const [a, b] = v.split(':').map(Number);
    return Math.log(a! / b!);
  };

  handlers.pre_resolve = async (input) => {
    const preset = all().find((p) => p.id === input.preset_id);
    if (!preset) return fail('not_found', 'no such preset', 'preset_id');
    const project = (await ask('project_get')) as { project_id?: string; kind?: string } | null;
    if (input.project_id !== undefined) {
      if (!project) return fail('no_project', 'no asset project is open');
      if (project.project_id !== input.project_id)
        return fail('unknown_id', 'that asset project is not open', 'project_id');
      if (project.kind !== preset.kind)
        return fail('invalid_input', 'the preset is for another asset type', 'preset_id');
    }
    const v = preset.values;
    const notices: PresetNotice[] = [];
    const note = (code: string, message: string, name?: string) =>
      notices.push({ code, message, ...(name ? { name } : {}) });
    const values: Rec = {};

    // FR-PRE-11: the preset's own model first, if it is offered.
    let model = String(input.model_id);
    if (v.model_id) {
      const offered = (await ask('provider_list_models', { operation: 'generate' })) as {
        models: { id: string }[];
      };
      if (offered.models.some((m) => m.id === v.model_id)) model = v.model_id;
      else
        note(
          'model_missing',
          `The model "${v.model_id}" isn't offered, so the current model stays.`,
          v.model_id,
        );
    }
    const caps = (await ask('provider_get_capabilities', {
      model_id: model,
      operation: 'generate',
    })) as Caps;

    // FR-PRE-07: a built-in also ticks the helpers that are on by default.
    if (v.helpers) {
      type H = { id: string; hidden: boolean; default_on: boolean };
      const usable = ((await ask('prm_helpers_list', { kind: preset.kind })) as H[]).filter(
        (h) => !h.hidden,
      );
      for (const h of v.helpers)
        if (!usable.some((u) => u.id === h.id))
          note(
            'helper_missing',
            `The prompt helper "${h.label}" isn't available, so it is off.`,
            h.label,
          );
      const wanted = v.helpers.map((h) => h.id);
      values.prompt_helpers = usable
        .filter((u) => wanted.includes(u.id) || (preset.builtin && u.default_on))
        .map((u) => u.id);
    }

    // FR-PRE-08.
    if (v.shape) {
      let aspect = v.shape.aspect;
      const o = caps.output_size;
      if (o?.mode === 'aspect') {
        const real = (o.allowed ?? []).filter((r) => /^\d+:\d+$/.test(r));
        if (!real.includes(aspect)) {
          const want = ratio(aspect);
          aspect = [...real].sort(
            (a, b) => Math.abs(ratio(a) - want) - Math.abs(ratio(b) - want),
          )[0]!;
          note(
            'ratio_changed',
            `This model has no ${v.shape.aspect}, so ${aspect} is used.`,
            v.shape.aspect,
          );
        }
      }
      const size = { mode: 'ratio', aspect, long_side: v.shape.long_side };
      const fit = (await ask('gen_size_fit', { model_id: model, kind: preset.kind, size })) as {
        notices: PresetNotice[];
      };
      notices.push(...fit.notices);
      values.size = size;
    }

    // FR-PRE-09.
    if (v.background) {
      const c = caps.controls.find((x) => x.role === 'background');
      if (c?.allowed.includes(v.background)) values.controls = { [c.name]: v.background };
      else if (v.background === 'transparent')
        note('background_unavailable', "This model can't make a transparent background.");
    }

    // FR-PRE-10.
    if (v.packs) {
      const cards = ((await ask('ref_list_packs')) ?? []) as { pack_id: string; name: string }[];
      const found: Rec[] = [];
      for (const p of v.packs) {
        const c = cards.find((x) => x.pack_id === p.pack_id);
        if (c) found.push({ pack_id: c.pack_id, name: c.name });
        else note('pack_missing', `The reference pack "${p.pack_name}" wasn't found.`, p.pack_name);
      }
      values.packs = found;
      if (found.length && !caps.slots.length)
        note(
          'references_unavailable',
          "This model takes no references, so the picked packs aren't sent.",
        );
    }

    // FR-PRE-22: size 1 only for a target with neither a creature size nor a grid.
    if (v.export) {
      const out: Rec = {
        ...(preset.kind === 'token'
          ? { target_px_per_square: v.export.target_px_per_square ?? null }
          : {}),
        format: v.export.format,
      };
      if (preset.kind === 'token' && v.export.target_px_per_square && input.project_id) {
        type G = { source_px_per_square?: number | null; cols?: number | null };
        const now = (await Promise.resolve(ask('export_get_settings')).catch(() => null)) as
          { creature_size?: number | null; grid?: G } | null | undefined;
        if (!now?.creature_size && !now?.grid?.source_px_per_square && !now?.grid?.cols) {
          out.creature_size = 1;
          note(
            'creature_size_set',
            'The creature size is set to 1, because the target px per square needs one.',
          );
        }
      }
      values.export = out;
    }
    return { model_id: model, values, notices };
  };

  /** The stored state, for tests. */
  w.__pfPreMock = s;
}
