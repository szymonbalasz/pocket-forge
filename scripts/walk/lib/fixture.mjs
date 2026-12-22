// The generated map both walks use (KQ-22): 30 × 40 squares of 70 px, made on demand.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join } from 'node:path';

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
