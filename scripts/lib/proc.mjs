// Child-process helpers for the dev scripts.
import { spawnSync } from 'node:child_process';

/**
 * Spawn options that let {@link killTree} end the whole tree. On macOS and Linux the child leads
 * its own process group (`detached`), so the group can be signalled at once; it then no longer
 * gets the terminal's Ctrl+C, so the caller must handle SIGINT and call `killTree` itself.
 */
export const treeSpawnOptions = process.platform === 'win32' ? {} : { detached: true };

/**
 * Kills a child and everything it started. On Windows a `shell: true` child is cmd.exe, and
 * `child.kill()` ends only that shell: the real process (Vite under corepack → pnpm) stays
 * alive, still attached to the console, and swallows the pane's typed input (BL-04). `taskkill
 * /T` ends the whole tree. Elsewhere `child.kill()` likewise ends only corepack and leaves Vite
 * holding the port, so the child's process group (spawned with {@link treeSpawnOptions}) gets
 * the signal.
 */
export function killTree(child) {
  if (child.exitCode !== null || child.signalCode !== null || !child.pid) return;
  if (process.platform === 'win32') {
    spawnSync('taskkill', ['/pid', String(child.pid), '/T', '/F'], { stdio: 'ignore' });
    return;
  }
  try {
    process.kill(-child.pid, 'SIGTERM');
  } catch (e) {
    if (e.code !== 'ESRCH') child.kill();
  }
}
