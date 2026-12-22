// Editor UI state shared by the editor's slot components (toolbar, canvas, status, picker):
// the one view transform (FR-EDT-06), the tool, brush settings, mask visibility and the presets'
// inputs. Session-only (KQ-16, OQ-EDT-11): nothing here is persisted.
import { useSyncExternalStore } from 'react';

import type { MaskStatus } from './maskHandoff';
import { fit, type Size, type View } from './view';

export type Tool = 'pan' | 'region' | 'brush' | 'eraser';

/** Integer image-px rectangle. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** The validated region as RGN returns it (R1, R18): inner rect + context margin. */
export interface RegionState {
  inner: Rect;
  outer: Rect;
}

export interface UndoSummary {
  depth: number;
  redo: number;
  label: string | null;
  /** An entry's call is running (FR-EDT-23). */
  busy: boolean;
  /** Last failed entry's error code (FR-EDT-23). */
  error: string | null;
}

/** What compare shows (R16): an image key's URL over `rect` in image px. */
export interface CompareSource {
  url: string;
  rect: Rect;
  /** GEN (FR-GEN-26, OQ-GEN-13): a whole image of another size than the working image (or with
   *  no image): shown alone, fit to view, instead of split / flip; holding `\` shows the
   *  working image. */
  alone?: boolean;
}

export type CompareMode = 'split' | 'flip';

/** A candidate as the picker shows it (R10 UI statuses, R19). */
export interface PickerCandidate {
  id: string;
  index: number;
  status: 'pending' | 'ready' | 'invalid';
  starred: boolean;
  /** The accepted one can't be discarded (#56). */
  accepted?: boolean;
  /** Thumbnail URL (`edt_image_open` with `max_side` 256, FR-EDT-32); none while pending. */
  thumbUrl?: string | null;
  /** RGN's baked preview, shown by compare while this candidate is selected (R16). */
  preview?: CompareSource | null;
  /** A warning badge on the item, e.g. RGN's aspect mismatch (FR-RGN-24); the text is its tooltip. */
  warning?: string | null;
  /** The candidate's file (absolute), for the item's context menu (#63, `edt-picker-menu`). */
  file?: string | null;
}

export interface PickerHandlers {
  onSelect?: (id: string) => void;
  onAccept?: (id: string) => void;
  onStar?: (id: string, starred: boolean) => void;
  onDiscard?: (id: string) => void;
  /** #56: "Discard the rest"; the button shows only while this is set. */
  onDiscardRest?: () => void;
}

export interface PickerState {
  candidates: PickerCandidate[];
  selectedId: string | null;
  handlers: PickerHandlers;
}

export interface EditorState {
  view: View;
  /** FR-EDT-01: the view is still the one Fit made, so it follows `viewport` and `image`. Every
   *  other write of `view` (zoom, pan, Actual pixels, Display size) clears it. */
  fitted: boolean;
  /** The pointers dragging on the canvas (pan, region, stroke, divider): the view follows once
   *  they are up. */
  dragging: readonly number[];
  viewport: Size;
  image: Size | null;
  dpr: number;
  tool: Tool;
  /** Brush diameter in image px, 1–1024 (FR-EDT-15). */
  brushSize: number;
  /** 0–1 (FR-EDT-15). */
  hardness: number;
  maskVisible: boolean;
  /** Export's px-per-square values (FR-EDT-04, FR-EXP-26); null until set. */
  pxPerSquare: { source: number | null; target: number | null };
  region: RegionState | null;
  /** The project whose draft region the region tool has restored, or found none to restore
   *  (FR-EDT-19); null until then. Before that, `region` isn't this project's yet. */
  regionFor: string | null;
  undo: UndoSummary;
  compare: CompareSource | null;
  compareMode: CompareMode;
  /** Split divider position across the compare rect, 0–1 (FR-EDT-24, default 50 %). */
  split: number;
  /** `\` held in flip mode: show "before". */
  flipBefore: boolean;
  picker: PickerState | null;
  /** The mask hand-off state (`edt-mask-status`, FR-EDT-28/29). */
  maskStatus: MaskStatus;
  /** The live mask has a pixel > 0 (null = no live mask controller). Updated when a change
   *  settles (stroke end, fill, clear, undo, region change), not per dab. */
  maskPainted: boolean | null;
  /** The original is missing (BL-10): no tiles, tools disabled until PRJ relinks it. */
  originalMissing: boolean;
}

const initial: EditorState = {
  view: { scale: 1, tx: 0, ty: 0 },
  fitted: true,
  dragging: [],
  viewport: { w: 0, h: 0 },
  image: null,
  dpr: typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1,
  tool: 'pan',
  brushSize: 64,
  hardness: 0.5,
  maskVisible: true,
  pxPerSquare: { source: null, target: null },
  region: null,
  regionFor: null,
  undo: { depth: 0, redo: 0, label: null, busy: false, error: null },
  compare: null,
  compareMode: 'split',
  split: 0.5,
  flipBefore: false,
  picker: null,
  maskStatus: { kind: 'none' },
  maskPainted: null,
  originalMissing: false,
};

let state: EditorState = initial;
const listeners = new Set<() => void>();

/** FR-EDT-01: Fit's view for the present canvas and image. Part of every write, so nobody (a wheel
 *  event, a render) sees the new canvas size with the old view. */
function followFit(s: EditorState): EditorState {
  if (!s.fitted || s.dragging.length || !s.image || s.viewport.w <= 0 || s.viewport.h <= 0)
    return s;
  const view = fit(s.image, s.viewport);
  const { scale, tx, ty } = s.view;
  return view.scale === scale && view.tx === tx && view.ty === ty ? s : { ...s, view };
}

export const editorStore = {
  get: (): EditorState => state,
  set(patch: Partial<EditorState> | ((s: EditorState) => Partial<EditorState>)): void {
    const p = typeof patch === 'function' ? patch(state) : patch;
    state = followFit({ ...state, ...(p.view && { fitted: false }), ...p });
    for (const l of listeners) l();
  },
  subscribe(l: () => void): () => void {
    listeners.add(l);
    return () => listeners.delete(l);
  },
  /** Back to defaults (project closed / tests). Keeps the DPR and export values, and `keep`
   *  (a canvas remount for a new bottom image keeps the picker, compare and undo summary). */
  reset(keep: (keyof EditorState)[] = []): void {
    const kept = Object.fromEntries(keep.map((k) => [k, state[k]])) as Partial<EditorState>;
    editorStore.set({ ...initial, dpr: state.dpr, pxPerSquare: state.pxPerSquare, ...kept });
  },
};

/** FR-EDT-01: a drag on the canvas starts; the view doesn't follow the canvas until it ends. */
export function dragStarted(pointerId: number): void {
  editorStore.set((s) => ({
    dragging: [...s.dragging.filter((id) => id !== pointerId), pointerId],
  }));
}

/** The drag ended (pointer up or cancelled, or its element is gone). */
export function dragEnded(pointerId: number): void {
  if (!editorStore.get().dragging.includes(pointerId)) return;
  editorStore.set((s) => ({ dragging: s.dragging.filter((id) => id !== pointerId) }));
}

export function useEditor<T>(select: (s: EditorState) => T): T {
  return useSyncExternalStore(
    editorStore.subscribe,
    () => select(editorStore.get()),
    () => select(editorStore.get()),
  );
}

export const BRUSH_MIN = 1;
export const BRUSH_MAX = 1024;
export const clampBrush = (n: number) => Math.min(BRUSH_MAX, Math.max(BRUSH_MIN, Math.round(n)));
export const clampHardness = (h: number) => Math.min(1, Math.max(0, Math.round(h * 100) / 100));
