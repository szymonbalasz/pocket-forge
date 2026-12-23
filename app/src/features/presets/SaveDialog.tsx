// Save as preset…, Update and Rename (FR-PRE-17, 18). Save and Update list what will be saved;
// the packs and the model are the user's choice. The dialog reads the export settings when it opens.
import { useEffect, useState, type FormEvent } from 'react';
import { Checkbox, Dialog } from 'radix-ui';

import { api, type Preset, type PresetKind } from '../../api';
import { usePromptHelpers } from '../prompt-helper';
import {
  MAX_NAME_CHARS,
  presetError,
  savedLines,
  valuesOf,
  type PresetSetup,
  type SavedExport,
} from './logic';
import { presets } from './store';

export type SaveMode = 'new' | 'update' | 'rename';

export interface SaveDialogProps {
  mode: SaveMode;
  kind: PresetKind;
  /** Update and Rename: the user's preset. */
  preset: Preset | null;
  setup: PresetSetup;
  onClose(): void;
  returnFocus(): void;
  onSaved(preset: Preset): void;
}

const TITLE: Record<SaveMode, string> = {
  new: 'Save as preset',
  update: 'Update preset',
  rename: 'Rename preset',
};
const OK: Record<SaveMode, string> = { new: 'Save', update: 'Update', rename: 'Rename' };

/** `undefined` until read, null when it failed. */
function useExportSettings(): SavedExport | undefined {
  const [ex, setEx] = useState<SavedExport | undefined>(undefined);
  useEffect(() => {
    let live = true;
    api.export.getSettings().then(
      (s) =>
        live &&
        setEx({ target_px_per_square: s.target_px_per_square ?? null, format: s.format ?? 'png' }),
      () => live && setEx(null),
    );
    return () => {
      live = false;
    };
  }, []);
  return ex;
}

export function SaveDialog(props: SaveDialogProps) {
  return (
    <Dialog.Root open onOpenChange={(open) => !open && props.onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="rgn-overlay" />
        <Dialog.Content
          className="rgn-dialog"
          data-testid="pre-save"
          data-mode={props.mode}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            props.returnFocus();
          }}
        >
          <Body {...props} />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Body({ mode, kind, preset, setup, onClose, onSaved }: SaveDialogProps) {
  const [name, setName] = useState(preset?.name ?? '');
  const [packs, setPacks] = useState(
    setup.packs.length > 0 && (mode === 'new' || !!preset?.values.packs),
  );
  const [model, setModel] = useState(!!setup.model && mode !== 'new' && !!preset?.values.model_id);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { helpers, error: helpersError } = usePromptHelpers();
  const ex = useExportSettings();
  const values =
    mode === 'rename'
      ? (preset?.values ?? null)
      : helpers && ex !== undefined
        ? valuesOf(kind, setup, helpers, ex, { packs, model })
        : null;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    e.stopPropagation(); // a portalled form still bubbles to the tab's handlers
    if (busy || !values) return;
    setBusy(true);
    setError(null);
    try {
      const id = mode === 'new' ? {} : { id: preset!.id };
      const saved = await presets.save({ ...id, kind, name: name.trim(), values });
      onSaved(saved);
      onClose();
    } catch (err) {
      setError(presetError(err));
      setBusy(false);
    }
  };

  return (
    <form className="pre-save-form" onSubmit={(e) => void submit(e)}>
      <Dialog.Title className="rgn-dialog-title">{TITLE[mode]}</Dialog.Title>
      <Dialog.Description className="muted small">
        {mode === 'rename'
          ? 'Projects that used it keep their settings.'
          : mode === 'update'
            ? `Replaces what “${preset?.name}” holds. Projects that used it keep their settings.`
            : 'New projects and other projects can start from this setup.'}
      </Dialog.Description>
      {mode !== 'update' && (
        <label className="gen-field">
          <span className="muted small">Name</span>
          <input
            data-testid="pre-save-name"
            aria-label="Name"
            value={name}
            maxLength={MAX_NAME_CHARS}
            autoFocus
            onFocus={(e) => e.currentTarget.select()}
            onChange={(e) => {
              setName(e.target.value);
              setError(null);
            }}
          />
        </label>
      )}
      {mode !== 'rename' && (
        <>
          {values && (
            <dl className="pre-save-list small" data-testid="pre-save-list">
              {savedLines(values).map((l) => (
                <div key={l.what}>
                  <dt>{l.what}</dt>
                  <dd>{l.value}</dd>
                </div>
              ))}
            </dl>
          )}
          <Tick
            testId="pre-save-packs"
            label="Reference packs"
            value={setup.packs.map((p) => p.name).join(', ') || 'none picked'}
            checked={packs}
            disabled={setup.packs.length === 0}
            onChange={setPacks}
          />
          <Tick
            testId="pre-save-model"
            label="Model"
            value={setup.model?.name ?? 'none picked'}
            checked={model}
            disabled={!setup.model}
            onChange={setModel}
          />
          {ex === null && (
            <p className="muted small">
              The export settings couldn&apos;t be read, so they aren&apos;t saved.
            </p>
          )}
          {helpersError && !helpers && (
            <p className="error small">The prompt helpers couldn&apos;t be read.</p>
          )}
        </>
      )}
      {error && (
        <p className="error small" data-testid="pre-save-error" role="alert">
          {error}
        </p>
      )}
      <div className="rgn-dialog-buttons">
        <button type="button" data-testid="pre-save-cancel" onClick={onClose}>
          Cancel
        </button>
        <button
          type="submit"
          className="primary"
          data-testid="pre-save-ok"
          disabled={busy || !values || !name.trim()}
        >
          {OK[mode]}
        </button>
      </div>
    </form>
  );
}

function Tick(props: {
  testId: string;
  label: string;
  value: string;
  checked: boolean;
  disabled: boolean;
  onChange(on: boolean): void;
}) {
  return (
    <label className="rgn-check pre-save-tick small">
      <Checkbox.Root
        className="rgn-checkbox"
        aria-label={props.label}
        data-testid={props.testId}
        checked={props.checked}
        disabled={props.disabled}
        onCheckedChange={(v) => props.onChange(v === true)}
      >
        <Checkbox.Indicator>✓</Checkbox.Indicator>
      </Checkbox.Root>
      <span>{props.label}</span>
      <span className="muted pre-save-tick-value">{props.value}</span>
    </label>
  );
}
