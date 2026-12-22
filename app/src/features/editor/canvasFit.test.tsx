// FR-EDT-01 on the mounted canvas: while the view is Fit's it follows the canvas size; after a
// zoom or a pan it stays; it never moves under a drag. jsdom has no layout and no 2D canvas, so
// the tests set the element's size and read the view from the props the Stage is given.
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { Tooltip } from 'radix-ui';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import type { ProjectSnapshot } from '../../api';
import { baseSnapshot, installFakeTauri, type FakeTauri } from '../../api/mocks/tauri';
import { projectStore } from '../../store/project';
import { actions } from './actions';
import { EditorPanel } from './EditorPanel';
import { editorStore } from './store';
import { fit, screenToImage, type Size, type View } from './view';

const stage = vi.hoisted(() => ({ props: {} as Record<string, number> }));
vi.mock('react-konva', () => ({
  Stage: (props: Record<string, number>) => {
    stage.props = props;
    return null;
  },
  Layer: () => null,
}));

const IMAGE = { w: 2100, h: 2800 };
/** The canvas before and after the iteration tracker and the picker take their height. */
const TALL = { w: 700, h: 880 };
const SHORT = { w: 700, h: 600 };

let size: Size;
let observers: Set<() => void>;
let fake: FakeTauri;

/** The canvas gets a new size, as when the picker or a panel appears. */
function resize(to: Size) {
  size = to;
  for (const notify of observers) notify();
}
const drawn = (): View => ({
  scale: stage.props.scaleX!,
  tx: stage.props.x!,
  ty: stage.props.y!,
});
const canvas = () => screen.getByTestId('edt-canvas-stage');
const pointer = (type: 'pointerDown' | 'pointerMove' | 'pointerUp', x: number, y: number) =>
  fireEvent[type](canvas(), { pointerId: 1, button: 0, clientX: x, clientY: y });
const wheel = (deltaY: number, x = 350, y = 300, deltaX = 0) =>
  fireEvent.wheel(canvas(), { deltaY, deltaX, clientX: x, clientY: y });

function snapshot(patch: Partial<ProjectSnapshot> = {}): ProjectSnapshot {
  return { ...baseSnapshot(IMAGE), original_image_id: 'img-1', ...patch };
}

/** Opens (or, while one is open, switches to) `snap`; the canvas mounts at `at`. */
async function open(snap = snapshot(), at = TALL) {
  size = at;
  const handlers = (window as unknown as { __pfMockHandlers: Record<string, unknown> })
    .__pfMockHandlers;
  handlers.project_open = () => snap;
  await act(() => projectStore.open(snap.project_dir));
  act(() => resize(at)); // the observer's first report
}

beforeEach(() => {
  observers = new Set();
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(private readonly notify: () => void) {}
      observe() {
        observers.add(this.notify);
      }
      unobserve() {}
      disconnect() {
        observers.delete(this.notify);
      }
    },
  );
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => size.w);
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockImplementation(() => size.h);
  HTMLElement.prototype.setPointerCapture ??= () => undefined;
  size = TALL;
  projectStore.reset();
  editorStore.reset();
  fake = installFakeTauri(snapshot());
  render(
    <Tooltip.Provider>
      <EditorPanel />
    </Tooltip.Provider>,
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

test('FR-EDT-01 a reopened project stays fitted when the tracker and the picker take their height', async () => {
  await open();
  expect(drawn()).toEqual(fit(IMAGE, TALL));
  act(() => resize({ w: 700, h: 800 }));
  act(() => resize(SHORT));
  expect(drawn()).toEqual(fit(IMAGE, SHORT));
  act(() => resize(TALL));
  expect(drawn()).toEqual(fit(IMAGE, TALL));
});

test.each<[string, () => void]>([
  ['a wheel zoom', () => void wheel(-100)],
  ['a zoom button', () => actions.zoomBy(2)],
  ['Actual pixels', () => actions.actual()],
  ['Display size', () => actions.display()],
  [
    'a pan',
    () => {
      pointer('pointerDown', 300, 300);
      pointer('pointerMove', 340, 320);
      pointer('pointerUp', 340, 320);
    },
  ],
])('FR-EDT-01 after %s the view stays where it is, until Fit', async (_name, change) => {
  await open();
  act(() => editorStore.set({ pxPerSquare: { source: 140, target: 70 } }));
  act(change);
  const mine = drawn();
  expect(mine).not.toEqual(fit(IMAGE, TALL));
  act(() => resize(SHORT));
  expect(drawn()).toEqual(mine);

  fireEvent.keyDown(window, { key: '0', code: 'Digit0', ctrlKey: true });
  expect(drawn()).toEqual(fit(IMAGE, SHORT));
  act(() => resize(TALL));
  expect(drawn()).toEqual(fit(IMAGE, TALL));
});

test('FR-EDT-01 Actual pixels counts as chosen even where it looks the same as Fit', async () => {
  await open(snapshot({ width: 700, height: 880 }));
  act(() => actions.actual());
  expect(drawn()).toEqual({ scale: 1, tx: 0, ty: 0 });
  act(() => resize(SHORT));
  expect(drawn()).toEqual({ scale: 1, tx: 0, ty: 0 });
});

test('FR-EDT-01 a region drag keeps its view when results arrive; the view follows on pointer up', async () => {
  await open();
  const before = drawn();
  act(() => actions.setTool('region'));
  pointer('pointerDown', 200, 200);
  pointer('pointerMove', 250, 260);
  act(() => resize(SHORT));
  expect(drawn()).toEqual(before);
  pointer('pointerMove', 300, 320);
  expect(drawn()).toEqual(before);
  await act(async () => void pointer('pointerUp', 300, 320));
  expect(drawn()).toEqual(fit(IMAGE, SHORT));

  // The region is the box that was drawn, in the view it was drawn in.
  const a = screenToImage(before, { x: 200, y: 200 });
  const b = screenToImage(before, { x: 300, y: 320 });
  const { inner } = fake.callsOf('rgn_region_fit')[0] as {
    inner: { x: number; y: number; w: number; h: number };
  };
  expect(Math.abs(inner.x - a.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(inner.y - a.y)).toBeLessThanOrEqual(1);
  expect(Math.abs(inner.x + inner.w - b.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(inner.y + inner.h - b.y)).toBeLessThanOrEqual(1);
});

test('FR-EDT-01 a stroke keeps its view when results arrive, and a cancelled one lets it go too', async () => {
  await open();
  act(() => actions.setTool('brush'));
  pointer('pointerDown', 200, 200);
  act(() => resize(SHORT));
  pointer('pointerMove', 240, 240);
  expect(drawn()).toEqual(fit(IMAGE, TALL));
  pointer('pointerUp', 240, 240);
  expect(drawn()).toEqual(fit(IMAGE, SHORT));

  pointer('pointerDown', 200, 200);
  act(() => resize(TALL));
  expect(drawn()).toEqual(fit(IMAGE, SHORT));
  fireEvent.pointerCancel(canvas(), { pointerId: 1 });
  expect(drawn()).toEqual(fit(IMAGE, TALL));
});

test('FR-EDT-01 a pan under way when results arrive stays the user’s; a press without a move does not', async () => {
  await open();
  const { tx, ty, scale } = drawn();
  pointer('pointerDown', 300, 300);
  pointer('pointerMove', 320, 310);
  act(() => resize(SHORT));
  pointer('pointerMove', 330, 315);
  pointer('pointerUp', 330, 315);
  expect(drawn()).toEqual({ scale, tx: tx + 30, ty: ty + 15 });

  act(() => actions.fit());
  pointer('pointerDown', 300, 300);
  pointer('pointerMove', 300, 300);
  act(() => resize(TALL));
  expect(drawn()).toEqual(fit(IMAGE, SHORT));
  pointer('pointerUp', 300, 300);
  expect(drawn()).toEqual(fit(IMAGE, TALL));
});

test('FR-EDT-01 FR-GEN-29 a pick with an image of another size is fitted, even in the middle of a drag', async () => {
  await open();
  wheel(-400);
  pointer('pointerDown', 300, 300);
  const picked = { w: 1024, h: 768 };
  await open(snapshot({ original_image_id: 'img-2', width: picked.w, height: picked.h }), SHORT);
  expect(drawn()).toEqual(fit(picked, SHORT));
  act(() => resize(TALL));
  expect(drawn()).toEqual(fit(picked, TALL));
});

test('FR-EDT-01 a second project opened right after the first is fitted, whatever the first’s view was', async () => {
  await open();
  wheel(-400);
  const second = { w: 1000, h: 500 };
  await open(
    snapshot({
      project_id: '01JPROJECT0000000000000002',
      project_dir: 'C:/pf-test/library/Maps/second',
      original_image_id: 'img-9',
      width: second.w,
      height: second.h,
    }),
  );
  expect(drawn()).toEqual(fit(second, TALL));
  act(() => resize(SHORT));
  expect(drawn()).toEqual(fit(second, SHORT));
});

test('FR-EDT-01 FR-EDT-24 the split divider moves with the view, but not while it is dragged', async () => {
  await open();
  const rect = { x: 400, y: 400, w: 600, h: 400 };
  act(() => editorStore.set({ compare: { url: 'http://pf-tiles.localhost/i/pv1.png', rect } }));
  const divider = () => screen.getByTestId('edt-compare-divider');
  const left = () => parseFloat(divider().style.left);
  /** Where the divider belongs in `at`, at `split` of the rect. */
  const place = (at: Size, split: number) => {
    const v = fit(IMAGE, at);
    return v.tx + (rect.x + rect.w * split) * v.scale;
  };
  act(() => resize(SHORT));
  expect(left()).toBeCloseTo(place(SHORT, 0.5), 2);

  const x = left();
  fireEvent.pointerDown(divider(), { pointerId: 1, button: 0, clientX: x, clientY: 200 });
  act(() => resize(TALL));
  fireEvent.pointerMove(divider(), { pointerId: 1, clientX: x + 10, clientY: 200 });
  expect(drawn()).toEqual(fit(IMAGE, SHORT));
  expect(left()).toBeCloseTo(x + 10, 2);
  fireEvent.pointerUp(divider(), { pointerId: 1, clientX: x + 10, clientY: 200 });
  expect(drawn()).toEqual(fit(IMAGE, TALL));
  expect(left()).toBeCloseTo(place(TALL, editorStore.get().split), 2);

  // It goes away under the pointer: the view isn't held for a pointer up that never comes.
  fireEvent.pointerDown(divider(), { pointerId: 1, button: 0, clientX: x, clientY: 200 });
  act(() => editorStore.set({ compareMode: 'flip' }));
  act(() => resize(SHORT));
  expect(drawn()).toEqual(fit(IMAGE, SHORT));
});

test('FR-EDT-01 FR-EDT-02 a zoom straight after an automatic fit is anchored in the fitted view', async () => {
  await open();
  const at = { x: 420, y: 500 };
  act(() => {
    resize(SHORT);
    wheel(-100, at.x, at.y); // before anything has rendered
  });
  const fitted = fit(IMAGE, SHORT);
  expect(drawn().scale).toBeCloseTo(fitted.scale * 2 ** 0.25, 9);
  const [was, is] = [screenToImage(fitted, at), screenToImage(drawn(), at)];
  expect(is.x).toBeCloseTo(was.x, 6);
  expect(is.y).toBeCloseTo(was.y, 6);
});

test('FR-EDT-01 a sideways scroll is no zoom: the view keeps following', async () => {
  await open();
  wheel(0, 350, 300, 40);
  act(() => resize(SHORT));
  expect(drawn()).toEqual(fit(IMAGE, SHORT));
});
