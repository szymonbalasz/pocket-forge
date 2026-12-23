// The preset row at the top of the New image tab (token-item-presets §7): the select, the menu
// (Save as preset…, Update, Rename, Delete), one line with what was set, and the notices. GEN
// renders it and does the applying; the row holds only its own dialogs.
import { useRef, useState } from 'react';
import { DropdownMenu } from 'radix-ui';

import type { Preset, PresetKind, PresetLabel, PresetNotice } from '../../api';
import { labelText, presetError, type PresetSetup } from './logic';
import { NO_PRESET, PickList } from './PickList';
import { SaveDialog, type SaveMode } from './SaveDialog';
import { presets, usePresets } from './store';
import './presets.css';

export interface PresetRowProps {
  kind: PresetKind;
  /** The last applied preset (FR-PRE-12); null = No preset. */
  label: PresetLabel | null;
  /** What the last apply set, in one line. */
  summary: string | null;
  notices: readonly PresetNotice[];
  /** Why nothing was applied. */
  error: string | null;
  /** The name of the preset being applied. */
  pending: string | null;
  /** Why no preset can be picked now; null = one can. */
  blocked: string | null;
  /** The tab's setup now, for Save as preset and Update (FR-PRE-17). */
  setup(): PresetSetup;
  /** Null = No preset. */
  onPick(preset: { id: string; name: string } | null): void;
  /** The labelled preset was updated with this setup, or renamed. */
  onSaved(preset: Preset, how: 'update' | 'rename'): void;
}

export function PresetRow(props: PresetRowProps) {
  const { kind, label, pending } = props;
  const { list, error: listError } = usePresets();
  const [dialog, setDialog] = useState<{ mode: SaveMode; setup: PresetSetup } | null>(null);
  const [asking, setAsking] = useState<Preset | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const menu = useRef<HTMLButtonElement>(null);
  /** An item opened a dialog or the question: the menu must not take the focus back. */
  const picked = useRef(false);
  const mine = (list?.presets ?? []).filter((p) => p.kind === kind);
  const current = (label && mine.find((p) => p.id === label.id)) || null;
  const own = current && !current.builtin ? current : null;
  const blocked =
    props.blocked ??
    (list
      ? null
      : listError
        ? `The presets couldn't be read: ${presetError(listError)}`
        : 'Loading the presets…');
  const text = pending ?? (label ? labelText(label, current) : NO_PRESET.label);
  const error = props.error ?? failed;

  const pick = (id: string) => {
    setFailed(null);
    setAsking(null);
    const preset = mine.find((p) => p.id === id);
    props.onPick(preset ? { id, name: preset.name } : null);
  };
  const open = (mode: SaveMode) => {
    picked.current = true;
    setDialog({ mode, setup: props.setup() });
  };
  const remove = async (preset: Preset) => {
    setAsking(null);
    try {
      await presets.remove(preset.id);
    } catch (e) {
      setFailed(`“${preset.name}” wasn't deleted. ${presetError(e)}`);
    }
  };

  return (
    <div className="rgn-section" data-testid="pre-row" aria-busy={pending ? true : undefined}>
      <label className="rgn-control-label" htmlFor="pre-row-select">
        Preset
      </label>
      <div className="pre-row-line">
        <PickList
          id="pre-row-select"
          testId="pre-row-select"
          label="Preset"
          // No option is marked, so the shown preset can be applied again.
          value=""
          text={text}
          options={[NO_PRESET, ...mine.map((p) => ({ value: p.id, label: p.name }))]}
          disabled={blocked !== null}
          onPick={pick}
        />
        <DropdownMenu.Root modal={false}>
          <DropdownMenu.Trigger asChild>
            <button type="button" ref={menu} aria-label="Preset menu" data-testid="pre-row-menu">
              ⋯
            </button>
          </DropdownMenu.Trigger>
          <DropdownMenu.Portal>
            <DropdownMenu.Content
              className="prj-menu"
              align="end"
              sideOffset={4}
              onCloseAutoFocus={(e) => {
                if (picked.current) e.preventDefault();
                picked.current = false;
              }}
            >
              <MenuItem id="save" onSelect={() => open('new')}>
                Save as preset…
              </MenuItem>
              {/* FR-PRE-03, 18: a built-in can't be changed. */}
              <MenuItem id="update" disabled={!own} onSelect={() => open('update')}>
                Update…
              </MenuItem>
              <MenuItem id="rename" disabled={!own} onSelect={() => open('rename')}>
                Rename…
              </MenuItem>
              <MenuItem
                id="delete"
                disabled={!own}
                onSelect={() => {
                  picked.current = true;
                  setAsking(own);
                }}
              >
                Delete…
              </MenuItem>
            </DropdownMenu.Content>
          </DropdownMenu.Portal>
        </DropdownMenu.Root>
      </div>
      {blocked && (
        <p className="muted small" data-testid="pre-row-blocked">
          {blocked}
          {pending && ` “${pending}” is applied after that.`}
        </p>
      )}
      {asking && (
        <div className="rgn-warning pre-row-ask" data-testid="pre-row-delete" role="alert">
          <span>Delete “{asking.name}”? Projects that used it keep their settings.</span>
          <button type="button" autoFocus onClick={() => setAsking(null)}>
            Cancel
          </button>
          <button
            type="button"
            className="pre-danger"
            data-testid="pre-row-delete-ok"
            onClick={() => void remove(asking)}
          >
            Delete
          </button>
        </div>
      )}
      {error && (
        <p className="error small" data-testid="pre-row-error" role="alert">
          {error}
        </p>
      )}
      {label && props.summary && (
        <p className="muted small tabular" data-testid="pre-row-summary">
          {props.summary}
        </p>
      )}
      {props.notices.length > 0 && (
        <ul className="rgn-warning" role="status">
          {props.notices.map((n, i) => (
            <li key={i} data-testid="pre-row-notice" data-code={n.code}>
              {n.message}
            </li>
          ))}
        </ul>
      )}
      {dialog && (
        <SaveDialog
          mode={dialog.mode}
          kind={kind}
          preset={dialog.mode === 'new' ? null : own}
          setup={dialog.setup}
          onClose={() => setDialog(null)}
          returnFocus={() => menu.current?.focus()}
          onSaved={(p) => {
            if (dialog.mode !== 'new') props.onSaved(p, dialog.mode);
          }}
        />
      )}
    </div>
  );
}

function MenuItem(props: {
  id: string;
  disabled?: boolean;
  onSelect(): void;
  children: React.ReactNode;
}) {
  return (
    <DropdownMenu.Item
      className="prj-menu-item pre-menu-item"
      data-testid={`pre-row-menu-${props.id}`}
      disabled={props.disabled}
      onSelect={props.onSelect}
    >
      {props.children}
    </DropdownMenu.Item>
  );
}
