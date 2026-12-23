// The Export section of the right panel (EXP §7): grid input, target px per square, format,
// the plan line, Start / Replace, progress with Cancel, errors with Retry, and the done toast.
// `Ctrl+E` expands the section and focuses it.
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Collapsible, RadioGroup, Select, Toast, ToggleGroup, Tooltip } from 'radix-ui';

import type { CreatureSize, ExportFormat } from '../../api';
import { useSlotIdle } from '../../shared/slot';
import { projectHasImage } from '../../shared/generateTabs';
import { useProjectState } from '../../store/project';
import { MenuToastView } from './Menus';
import { exportStore, useExportState, type AgentExport } from './store';
import {
  alphaBox,
  closeQuestion,
  CREATURE_SIZE_LABELS,
  fileNameOf,
  formatBytes,
  formHasSource,
  PHASE_TEXT,
  planKnown,
  planLine,
  replaceNote,
  startState,
  type FieldName,
  type TextField,
} from './view';
import './export.css';

const FORMATS: { format: ExportFormat; label: string }[] = [
  { format: 'png', label: 'PNG' },
  { format: 'jpeg', label: 'JPEG' },
  { format: 'webp', label: 'WebP' },
];

/** True for Ctrl+E (Meta counts as Ctrl) without Shift or Alt. */
export function isExportChord(e: KeyboardEvent): boolean {
  return (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'e';
}

function Field({
  id,
  label,
  value,
  disabled,
  error,
  inputMode,
  testId,
}: {
  id: TextField;
  label: string;
  value: string;
  disabled?: boolean;
  error: string | null;
  inputMode: 'decimal' | 'numeric';
  testId: string;
}) {
  return (
    <label className="exp-field">
      <span className="exp-field-label small muted">{label}</span>
      <input
        type="text"
        inputMode={inputMode}
        className="tabular"
        name={id}
        value={value}
        disabled={disabled}
        aria-invalid={error ? true : undefined}
        data-testid={testId}
        onChange={(e) => void exportStore.edit({ [id]: e.target.value })}
      />
      {error && (
        <span className="small error" data-testid={`${testId}-error`}>
          {error}
        </span>
      )}
    </label>
  );
}

const USE_GRID = 'grid';
const SIZE_OPTIONS = [
  ...CREATURE_SIZE_LABELS.map((s) => ({ value: String(s.size), label: s.label })),
  { value: USE_GRID, label: 'Use the grid' },
];

/** FR-PRE-19, 20: the squares a side a token takes. It takes the grid's place. */
function CreatureSizeSelect({
  value,
  disabled,
  error,
}: {
  value: CreatureSize | null;
  disabled: boolean;
  error: string | null;
}) {
  const id = 'exp-panel-creature-size';
  const at = value === null ? USE_GRID : String(value);
  return (
    <div className="exp-field">
      <span className="exp-field-label small muted">Creature size (squares a side)</span>
      <Select.Root
        value={at}
        disabled={disabled}
        onValueChange={(v) =>
          void exportStore.edit({
            creatureSize: v === USE_GRID ? null : (Number(v) as CreatureSize),
          })
        }
      >
        <Select.Trigger
          className="exp-select"
          aria-label="Creature size"
          aria-invalid={error ? true : undefined}
          data-testid={id}
          data-value={at}
        >
          <Select.Value />
          <Select.Icon className="muted">▾</Select.Icon>
        </Select.Trigger>
        <Select.Portal>
          <Select.Content className="exp-select-content" position="popper" sideOffset={2}>
            <Select.Viewport>
              {SIZE_OPTIONS.map((o) => (
                <Select.Item
                  key={o.value}
                  className="exp-select-item"
                  value={o.value}
                  data-testid={`${id}-option`}
                  data-record-id={o.value}
                >
                  <Select.ItemText>{o.label}</Select.ItemText>
                </Select.Item>
              ))}
            </Select.Viewport>
          </Select.Content>
        </Select.Portal>
      </Select.Root>
      {error && (
        <span className="small error" data-testid={`${id}-error`}>
          {error}
        </span>
      )}
    </div>
  );
}

function ExportToast() {
  const { done } = useExportState();
  const [copied, setCopied] = useState<'idle' | 'copied' | 'failed'>('idle');
  useEffect(() => setCopied('idle'), [done]);

  const copy = async () => {
    if (!done) return;
    try {
      await navigator.clipboard.writeText(done.path);
      setCopied('copied');
    } catch {
      setCopied('failed');
    }
  };

  return (
    <Toast.Root
      className="exp-toast"
      data-testid="exp-toast"
      open={!!done}
      duration={10_000}
      onOpenChange={(open) => !open && exportStore.dismissDone()}
    >
      {done && (
        <>
          <Toast.Title className="exp-toast-title">Exported {fileNameOf(done.path)}</Toast.Title>
          <Toast.Description className="small muted tabular" data-testid="exp-toast-detail">
            {done.width}×{done.height} · {formatBytes(done.bytes)}
            <span className="exp-toast-path" data-testid="exp-toast-path">
              {done.path}
            </span>
          </Toast.Description>
          {done.fallback === 'lossless' && (
            <p className="small warning" data-testid="exp-toast-fallback">
              Saved as lossless WebP: the lossy encoder couldn't handle this image.
            </p>
          )}
          {!done.record_saved && (
            <p className="small warning" data-testid="exp-toast-unsaved">
              The file is saved, but the project's export record isn't yet. Retrying.
            </p>
          )}
          <div className="row">
            <button type="button" data-testid="exp-toast-copy" onClick={() => void copy()}>
              {copied === 'copied' ? 'Copied' : copied === 'failed' ? "Couldn't copy" : 'Copy path'}
            </button>
            <Toast.Close asChild>
              <button type="button" className="link" data-testid="exp-toast-close">
                Close
              </button>
            </Toast.Close>
          </div>
        </>
      )}
    </Toast.Root>
  );
}

/** FR-EXP-34: an agent's export of this project, a non-blocking line: its phase and progress,
 *  then "Agent export: <file>", its error or "canceled" (`exp-panel-agent-run`). */
function AgentRunLine({ run }: { run: AgentExport }) {
  const o = run.outcome;
  const line = useRef<HTMLParagraphElement>(null);
  // walk-mcp L5: a new agent run expands the section (R131); scroll the right panel to its line
  // so its progress and result are in view without scrolling.
  useEffect(() => {
    const id = requestAnimationFrame(() => line.current?.scrollIntoView({ block: 'nearest' }));
    return () => cancelAnimationFrame(id);
  }, [run.exportId]);
  const text = !o
    ? `Agent export · ${PHASE_TEXT[run.phase] ?? run.phase} · ${Math.round(run.fraction * 100)} %`
    : o.kind === 'done'
      ? `Agent export: ${o.file}`
      : o.kind === 'failed'
        ? `Agent export failed: ${o.text}`
        : 'Agent export canceled';
  return (
    <p
      ref={line}
      className={`small exp-agent-run ${o?.kind === 'failed' ? 'error' : 'muted'}`}
      role="status"
      data-testid="exp-panel-agent-run"
      data-record-id={run.exportId}
      data-state={o?.kind ?? 'running'}
    >
      <span className="tabular">{text}</span>
      {o && (
        <button
          type="button"
          className="link small"
          aria-label="Dismiss"
          onClick={() => exportStore.dismissAgentRun()}
        >
          ×
        </button>
      )}
    </p>
  );
}

export function ExportPanel() {
  const { project } = useProjectState();
  const s = useExportState();
  const body = useRef<HTMLDivElement>(null);
  /** Set from a focus until the plan is known or the person does something: the section is kept
   *  in view down to the Export button, with this control winning when both don't fit (EXP §7). */
  const follow = useRef<{ control: HTMLElement | null } | null>(null);
  // FR-GEN-03: Export is disabled with `no_image` until the first pick; nothing is prefetched.
  // The settings are followed all the same: they can be set before it (FR-EXP-04, #79).
  const noImage = !!project && !projectHasImage(project);
  const projectId = project?.project_id ?? null;
  useSlotIdle(!project);

  function keepInView() {
    if (!follow.current) return;
    const { control } = follow.current;
    body.current?.lastElementChild?.scrollIntoView({ block: 'nearest' });
    control?.scrollIntoView({ block: 'nearest' });
    if (planKnown(exportStore.get())) follow.current = null;
  }

  useEffect(() => {
    void exportStore.listen();
  }, []);
  useEffect(() => {
    void exportStore.bind(projectId, !noImage);
  }, [projectId, noImage]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!isExportChord(e)) return;
      e.preventDefault();
      exportStore.focus();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  useEffect(() => {
    if (!s.focusTick) return;
    const id = requestAnimationFrame(() => {
      const el = body.current?.querySelector<HTMLElement>(
        '[data-testid="exp-panel-creature-size"], [data-testid="exp-panel-grid-mode"] [data-state="on"], input:not(:disabled)',
      );
      // A modifier chord doesn't count as keyboard modality in Chromium, so ask for the ring
      // (ui-guidelines: focus ring always visible).
      el?.focus({ focusVisible: true });
      follow.current = { control: el ?? null };
      keepInView();
    });
    return () => cancelAnimationFrame(id);
  }, [s.focusTick]);
  // What comes in after the focus (Keep transparency, the plan line) pushes the button down.
  useLayoutEffect(keepInView);
  useEffect(() => {
    const stop = () => {
      follow.current = null;
    };
    // Captured, so the Ctrl+E that focuses the section again starts after it.
    const events = ['wheel', 'pointerdown', 'keydown'] as const;
    for (const e of events) window.addEventListener(e, stop, { capture: true, passive: true });
    return () => {
      for (const e of events) window.removeEventListener(e, stop, { capture: true });
    };
  }, []);

  // An accept, a pick, an undo or a hidden layer changes what an export writes, and so the plan
  // (FR-EXP-38).
  const stack = JSON.stringify(project?.layers.map((l) => [l.id, l.visible, l.opacity]) ?? []);
  const planned = useRef({ projectId, stack });
  useEffect(() => {
    const was = planned.current;
    planned.current = { projectId, stack };
    if (projectId && was.projectId === projectId && was.stack !== stack)
      void exportStore.refreshPlan();
  }, [projectId, stack]);

  const { form, plan, run } = s;
  const alpha = alphaBox(form, s.transparent);
  const hasSource = formHasSource(form);
  const err = (f: FieldName) => (s.fieldError?.field === f ? s.fieldError.message : null);
  const start = startState({
    hasProject: !!project,
    noImage,
    readOnly: project?.read_only ?? null,
    original: s.original,
    plan,
    format: form.format,
    running: !!run,
    blocked: !!s.fieldError || !!s.planError || s.planFor !== s.settings,
    menuBusy: s.menuBusy,
    agentBusy: !!s.agentRun && s.agentRun.outcome === null,
  });
  const note = plan ? replaceNote(plan, Date.now()) : null;
  const panelState = !project
    ? 'empty'
    : noImage
      ? 'no-image'
      : project.read_only
        ? 'read-only'
        : run
          ? 'running'
          : s.error
            ? 'error'
            : s.original.kind === 'loading'
              ? 'loading'
              : 'ready';

  return (
    <Toast.Provider swipeDirection="right">
      <Collapsible.Root
        open={s.expanded}
        onOpenChange={(open) => exportStore.setExpanded(open)}
        className="exp-panel"
        data-testid="exp-panel"
        data-state-panel={panelState}
      >
        <Collapsible.Trigger asChild>
          <button type="button" className="exp-panel-header" data-testid="exp-panel-toggle">
            <span className="exp-chevron" aria-hidden>
              {s.expanded ? '▾' : '▸'}
            </span>
            <span>Export</span>
            {run && (
              <span className="small muted tabular exp-header-progress">
                {Math.round(run.overall * 100)} %
              </span>
            )}
          </button>
        </Collapsible.Trigger>
        <Collapsible.Content className="exp-panel-body" ref={body}>
          {!project && (
            <p className="small muted" data-testid="exp-panel-empty">
              Open a project to export.
            </p>
          )}
          {noImage && (
            <p className="small muted" data-testid="exp-panel-no-image" data-reason="no_image">
              No image yet. Generate one in New image.
            </p>
          )}
          <fieldset className="exp-fieldset" disabled={!project || noImage}>
            {project?.kind === 'token' && (
              <div className="exp-row">
                <CreatureSizeSelect
                  value={form.creatureSize ?? null}
                  disabled={noImage}
                  error={err('creatureSize')}
                />
              </div>
            )}
            {!form.creatureSize && (
              <>
                <div className="exp-row">
                  <span className="small muted">Grid</span>
                  <ToggleGroup.Root
                    type="single"
                    className="exp-toggle"
                    value={form.mode}
                    aria-label="Grid input"
                    data-testid="exp-panel-grid-mode"
                    onValueChange={(v) => v && void exportStore.edit({ mode: v as 'px' | 'cells' })}
                  >
                    <ToggleGroup.Item value="px" data-testid="exp-panel-grid-mode-px">
                      Px per square
                    </ToggleGroup.Item>
                    <ToggleGroup.Item value="cells" data-testid="exp-panel-grid-mode-cells">
                      Cells
                    </ToggleGroup.Item>
                  </ToggleGroup.Root>
                </div>
                {form.mode === 'px' ? (
                  <div className="exp-row">
                    <Field
                      id="source"
                      label="Source px per square"
                      value={form.source}
                      inputMode="decimal"
                      error={err('source')}
                      testId="exp-panel-grid-source"
                    />
                  </div>
                ) : (
                  <div className="exp-row">
                    <Field
                      id="cols"
                      label="Columns"
                      value={form.cols}
                      inputMode="numeric"
                      error={err('cols')}
                      testId="exp-panel-grid-cols"
                    />
                    <Field
                      id="rows"
                      label="Rows (optional)"
                      value={form.rows}
                      inputMode="numeric"
                      error={err('rows')}
                      testId="exp-panel-grid-rows"
                    />
                  </div>
                )}
              </>
            )}
            <div className="exp-row">
              <Field
                id="target"
                label="Target px per square"
                value={form.target}
                inputMode="numeric"
                disabled={!hasSource}
                error={
                  err('target') ?? (s.fieldError?.field === null ? s.fieldError.message : null)
                }
                testId="exp-panel-target-ppsq"
              />
            </div>
            <RadioGroup.Root
              className="exp-formats"
              value={form.format}
              aria-label="Format"
              orientation="horizontal"
              onValueChange={(v) => void exportStore.edit({ format: v as ExportFormat })}
            >
              {FORMATS.map(({ format, label }) => {
                const f = plan?.formats.find((x) => x.format === format);
                const unavailable = f && !f.available ? (f.reason ?? 'Unavailable') : null;
                const item = (
                  <label className="exp-format" data-disabled={unavailable ? '' : undefined}>
                    <RadioGroup.Item
                      value={format}
                      className="exp-radio"
                      disabled={!!unavailable}
                      data-testid={`exp-panel-format-${format}`}
                      aria-description={unavailable ?? undefined}
                    >
                      <RadioGroup.Indicator className="exp-radio-dot" />
                    </RadioGroup.Item>
                    <span>{label}</span>
                  </label>
                );
                return unavailable ? (
                  <Tooltip.Root key={format}>
                    <Tooltip.Trigger asChild>
                      <span data-testid={`exp-panel-format-${format}-reason`} title={unavailable}>
                        {item}
                      </span>
                    </Tooltip.Trigger>
                    <Tooltip.Portal>
                      <Tooltip.Content className="pf-tooltip" side="top">
                        {unavailable}
                      </Tooltip.Content>
                    </Tooltip.Portal>
                  </Tooltip.Root>
                ) : (
                  <span key={format}>{item}</span>
                );
              })}
            </RadioGroup.Root>
            {alpha && (
              <label className="exp-alpha" data-disabled={alpha.reason ? '' : undefined}>
                <input
                  type="checkbox"
                  checked={alpha.checked}
                  disabled={!!alpha.reason}
                  aria-description={alpha.reason ?? undefined}
                  data-testid="exp-panel-alpha"
                  onChange={(e) => void exportStore.edit({ keepAlpha: e.target.checked })}
                />
                <span>Keep transparency</span>
                {alpha.reason && (
                  <span className="small muted" data-testid="exp-panel-alpha-reason">
                    {alpha.reason}
                  </span>
                )}
              </label>
            )}
          </fieldset>

          {project && (
            <div className="exp-plan">
              <p className="small tabular" data-testid="exp-panel-plan">
                {plan
                  ? planLine(project.width, project.height, plan)
                  : (s.planError ?? (s.fieldError ? 'Fix the settings above' : '…'))}
              </p>
              {plan && plan.warnings.length > 0 && (
                <ul className="exp-warnings small warning" data-testid="exp-panel-warnings">
                  {plan.warnings.map((w) => (
                    <li key={w.code} data-record-id={w.code}>
                      {w.message}
                    </li>
                  ))}
                </ul>
              )}
              {note && !run && (
                <p className="small muted" data-testid="exp-panel-replace-note">
                  {note}
                </p>
              )}
            </div>
          )}

          {(run || s.menuBusy) && s.closeAsk && (
            <div
              className="banner banner-warning small exp-close-ask"
              role="alert"
              data-testid="exp-panel-close-ask"
            >
              <span data-testid="exp-panel-close-question">
                {closeQuestion(s.closeWhy).question}
              </span>
              <button
                type="button"
                data-testid="exp-panel-close-confirm"
                onClick={() => void exportStore.confirmClose()}
              >
                {closeQuestion(s.closeWhy).confirm}
              </button>
              <button
                type="button"
                data-testid="exp-panel-close-keep"
                onClick={() => exportStore.keepExporting()}
              >
                Keep exporting
              </button>
            </div>
          )}

          {s.agentRun && <AgentRunLine run={s.agentRun} />}

          {run ? (
            <div className="exp-progress-row">
              <div
                className="exp-progress"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(run.overall * 100)}
                data-testid="exp-panel-progress"
                data-phase={run.phase}
              >
                <div className="exp-progress-fill" style={{ width: `${run.overall * 100}%` }} />
              </div>
              <span className="small muted tabular" data-testid="exp-panel-phase">
                {run.canceling
                  ? 'Canceling…'
                  : `${PHASE_TEXT[run.phase] ?? run.phase} · ${Math.round(run.overall * 100)} %`}
              </span>
              <button
                type="button"
                data-testid="exp-panel-cancel"
                disabled={run.canceling || !run.exportId}
                onClick={() => void exportStore.cancel()}
              >
                Cancel
              </button>
            </div>
          ) : (
            project && (
              <div className="exp-actions">
                <button
                  type="button"
                  className="primary"
                  data-testid="exp-panel-start"
                  disabled={!start.enabled}
                  onClick={() => void exportStore.start()}
                >
                  {start.label}
                </button>
                {start.reason && (
                  <span className="small muted" data-testid="exp-panel-start-reason">
                    {start.reason}
                  </span>
                )}
              </div>
            )
          )}

          {s.error && !run && (
            <div
              className="exp-error banner banner-error small"
              data-testid="exp-panel-error"
              data-code={s.error.code}
            >
              <span>{s.error.message}</span>
              {s.error.code !== 'read_only' && (
                <button
                  type="button"
                  data-testid="exp-panel-retry"
                  onClick={() => void exportStore.retry()}
                >
                  Retry
                </button>
              )}
            </div>
          )}
        </Collapsible.Content>
        {/* Inline under the section, never over it: the toast must not cover Replace while
            the user tweaks and re-exports (walkthrough D1). Shown even when collapsed. */}
        <Toast.Viewport className="exp-toast-viewport" data-testid="exp-toast-viewport" />
      </Collapsible.Root>
      <ExportToast />
    </Toast.Provider>
  );
}

/** Status-bar segment: export progress while one runs (ui-guidelines: long operations). */
export function ExportStatus() {
  const { run } = useExportState();
  return (
    <>
      {run && (
        <span className="small tabular" data-testid="exp-status-progress">
          Exporting {Math.round(run.overall * 100)} %
        </span>
      )}
      {/* #63: the menu exports' toast lives with the always-mounted status bar. */}
      <MenuToastView />
    </>
  );
}
