// The images and folders the walks start from, all made on demand (KQ-22).
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { crc32, deflateSync } from 'node:zlib';

import { root } from '../../lib/env.mjs';
import { sha256 } from './ui.mjs';

function chunk(type, data) {
  const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
}

/** An RGBA PNG of `size` × `size`; `pixel(x, y)` gives `[r, g, b, a]`. */
export function squarePng(size, pixel) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header.set([8, 6, 0, 0, 0], 8);
  const row = size * 4 + 1;
  const raw = Buffer.alloc(row * size);
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) raw.set(pixel(x, y), y * row + 1 + x * 4);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** A folder of two pattern swatches in the library's References: a reference pack once the app has
 *  listed it (FR-REF-04). */
export function swatchPack(library, name) {
  const dir = join(library, 'References', name);
  mkdirSync(dir, { recursive: true });
  const ink = [24, 26, 32, 255];
  const paper = [226, 214, 188, 255];
  const swatch = (dark) => squarePng(96, (x, y) => (dark(x, y) ? ink : paper));
  writeFileSync(
    join(dir, 'dots.png'),
    swatch((x, y) => (x % 16) ** 2 + (y % 16) ** 2 < 60),
  );
  writeFileSync(
    join(dir, 'hatching.png'),
    swatch((x, y) => (x + y) % 12 < 4),
  );
  return dir;
}

/** A token as the app wrote it before presets (#79): a 256 px image, `generate` (the New image
 *  draft) and `settings` (the export settings) with none of the new fields. */
export function oldToken(library, name, { generate, settings }) {
  const at = '2026-09-01T10:00:00.000Z';
  const [project, layer, revision, install] = ['P', 'E', 'R', 'N'].map((c) => `01J${c.repeat(23)}`);
  const dir = join(library, 'Tokens', name);
  const inner = join(dir, '.pforge', 'revisions');
  for (const d of [inner, join(dir, 'working')]) mkdirSync(d, { recursive: true });
  const file = join(dir, 'working', `${name}.png`);
  const size = 256;
  const c = (size - 1) / 2;
  const inside = (x, y) => Math.hypot(x - c, y - c) < size * 0.4;
  writeFileSync(
    file,
    squarePng(size, (x, y) => (inside(x, y) ? [70, 120, 60, 255] : [0, 0, 0, 0])),
  );
  const layers = [
    {
      id: layer,
      kind: 'original',
      file: null,
      cx: size / 2,
      cy: size / 2,
      scale: 1,
      rotation: 0,
      opacity: 1,
      visible: true,
    },
  ];
  const draft = {
    final_prompt: '',
    model_id: null,
    controls: {},
    seed: null,
    region: null,
    mask_id: null,
    generate,
    updated_at: at,
  };
  const entry = { id: revision, seq: 0, created_at: at, reason: 'create' };
  const manifest = {
    schema_version: 1,
    project_id: project,
    kind: 'token',
    created_at: at,
    commit: { seq: 1, install_id: install, at },
    original: {
      file: `working/${name}.png`,
      content_hash: sha256(file),
      size: statSync(file).size,
      mtime: statSync(file).mtime.toISOString(),
      width: size,
      height: size,
      format: 'png',
    },
    layers,
    masks: [],
    draft,
    jobs: [],
    candidates: [],
    revisions: [entry],
    head_revision: revision,
    trash: [],
    export: settings,
  };
  const write = (path, value) => writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);
  write(join(inner, `${revision}.json`), {
    schema_version: 1,
    ...entry,
    label: null,
    parent: null,
    layers,
    draft: null,
  });
  write(join(dir, 'project.json'), manifest);
  return dir;
}

// The generated map most walks use: 30 × 40 squares of 70 px.

export function typicalMap() {
  const file = join(root, 'fixtures', 'generated', 'grid-map-2100x2800.png');
  if (!existsSync(file))
    spawnSync(process.execPath, [join(root, 'fixtures', 'gen', 'gen-fixtures.mjs')], {
      stdio: 'ignore',
    });
  if (!existsSync(file)) throw new Error('fixtures/gen made no map');
  return file;
}

/** The map as `<dir>/<name>.png`, with the name as its PNG title: the app skips a second file with
 *  the same bytes ("already in library"). */
export function titledMap(dir, name) {
  const map = readFileSync(typicalMap());
  const title = chunk('tEXt', Buffer.from(`Title\0${name}`, 'latin1'));
  const end = map.length - 12; // IEND
  const file = join(dir, `${name}.png`);
  writeFileSync(file, Buffer.concat([map.subarray(0, end), title, map.subarray(end)]));
  return file;
}
