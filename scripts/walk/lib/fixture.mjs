// The generated map both walks use (KQ-22): 30 × 40 squares of 70 px, made on demand.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { crc32 } from 'node:zlib';

import { root } from '../../lib/env.mjs';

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
  const body = Buffer.from(`tEXtTitle\0${name}`, 'latin1');
  const chunk = Buffer.alloc(body.length + 8);
  chunk.writeUInt32BE(body.length - 4, 0);
  body.copy(chunk, 4);
  chunk.writeUInt32BE(crc32(body), body.length + 4);
  const end = map.length - 12; // IEND
  const file = join(dir, `${name}.png`);
  writeFileSync(file, Buffer.concat([map.subarray(0, end), chunk, map.subarray(end)]));
  return file;
}
