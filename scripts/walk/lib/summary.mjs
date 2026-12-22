// The job summary of a walk run: one table of steps per walk. Pure.

/** Table cells: no pipes, line breaks or HTML from an error or a file name. */
export const cell = (s) =>
  String(s)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/\|/g, '\\|')
    .replace(/\s*\r?\n\s*/g, ' ');

const ICON = { passed: '✅', failed: '❌', 'not run': '⬜' };

/** Markdown for `result.json`'s object: `{ ok, environment, walks: [runWalk's result + name] }`. */
export function summary({ ok, environment = {}, walks }) {
  const out = [`## App walkthroughs: ${ok ? 'passed' : 'failed'}`, ''];
  const env = Object.entries(environment).map(([k, v]) => `${k}: ${cell(v)}`);
  if (env.length) out.push(env.join(' · '), '');
  for (const walk of walks) {
    const passed = walk.steps.filter((s) => s.status === 'passed').length;
    out.push(
      `### ${ICON[walk.ok ? 'passed' : 'failed']} ${cell(walk.title)} (\`${walk.name}\`)`,
      '',
      `${passed} of ${walk.steps.length} steps, ${walk.seconds} s`,
      '',
      '| # | Step | Result | Checks | Time |',
      '|---|---|---|---|---|',
    );
    walk.steps.forEach((s, i) => {
      const name = `${cell(s.name)}${s.dialog ? ' 🗂️' : ''}`;
      const checks = s.error
        ? `**${cell(s.error)}**${s.checks.length ? ` (${s.checks.length} passed before it)` : ''}`
        : cell(s.checks.join('; '));
      out.push(
        `| ${i + 1} | ${name} | ${ICON[s.status]} ${s.status} | ${checks} | ${s.seconds} s |`,
      );
    });
    if (walk.error) out.push('', `**${cell(walk.error)}**`);
    if (walk.steps.some((s) => s.dialog))
      out.push(
        '',
        "🗂️ The native file dialog can't be driven: the walk replaced its answer in the page. Everything else in the step is real.",
      );
    out.push('');
  }
  return `${out.join('\n')}\n`;
}
