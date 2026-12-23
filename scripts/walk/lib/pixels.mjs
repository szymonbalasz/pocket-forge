// Pixel checks on decoded images (`{width, height, rgb, alpha}` from scripts/lib/png.mjs). Pure.

/** Pixels that differ by more than `tolerance` in a channel, inside and outside `rect`. */
export function diffAround(a, b, rect, tolerance = 0) {
  if (a.width !== b.width || a.height !== b.height)
    throw new Error(`sizes differ: ${a.width}x${a.height} and ${b.width}x${b.height}`);
  let inside = 0;
  let outside = 0;
  for (let y = 0, i = 0; y < a.height; y++) {
    const inRows = y >= rect.y && y < rect.y + rect.h;
    for (let x = 0; x < a.width; x++, i += 3) {
      if (
        Math.abs(a.rgb[i] - b.rgb[i]) <= tolerance &&
        Math.abs(a.rgb[i + 1] - b.rgb[i + 1]) <= tolerance &&
        Math.abs(a.rgb[i + 2] - b.rgb[i + 2]) <= tolerance
      )
        continue;
      if (inRows && x >= rect.x && x < rect.x + rect.w) inside++;
      else outside++;
    }
  }
  return { inside, outside };
}

/** Pixels that differ between two images of one size. */
export const differing = (a, b, tolerance = 0) =>
  diffAround(a, b, { x: 0, y: 0, w: 0, h: 0 }, tolerance).outside;

/** How many pixels `test(i, x, y)` accepts; `i` is the pixel's index. */
export function countPixels({ width, height }, test) {
  let n = 0;
  for (let y = 0, i = 0; y < height; y++)
    for (let x = 0; x < width; x++, i++) if (test(i, x, y)) n++;
  return n;
}

/** Whether pixel `i` has the same colour in both images. */
export const sameRgb = (a, b, i) =>
  a.rgb[i * 3] === b.rgb[i * 3] &&
  a.rgb[i * 3 + 1] === b.rgb[i * 3 + 1] &&
  a.rgb[i * 3 + 2] === b.rgb[i * 3 + 2];

/** Every second pixel of every second row: a 200 % view back at 100 %. */
export function everyOther({ width, height, rgb }) {
  const w = width >> 1;
  const h = height >> 1;
  const out = Buffer.alloc(w * h * 3);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++)
      rgb.copy(out, (y * w + x) * 3, (y * 2 * width + x * 2) * 3, (y * 2 * width + x * 2) * 3 + 3);
  return { width: w, height: h, rgb: out };
}

/**
 * Where the screenshot `shot` (1 screen px = 1 image px) sits in `image`: the image px at its
 * top left corner, within `radius` of `guess`. Null unless exactly one place matches every pixel
 * within `tolerance`.
 */
export function locate(shot, image, guess, { radius = 3, tolerance = 2 } = {}) {
  const hits = [];
  for (let oy = guess.y - radius; oy <= guess.y + radius; oy++)
    for (let ox = guess.x - radius; ox <= guess.x + radius; ox++)
      if (matchesAt(shot, image, ox, oy, tolerance)) hits.push({ x: ox, y: oy });
  return hits.length === 1 ? hits[0] : null;
}

function matchesAt(shot, image, ox, oy, tolerance) {
  if (ox < 0 || oy < 0 || ox + shot.width > image.width || oy + shot.height > image.height)
    return false;
  for (let y = 0; y < shot.height; y++) {
    let i = y * shot.width * 3;
    let j = ((oy + y) * image.width + ox) * 3;
    for (let n = shot.width * 3; n > 0; n--, i++, j++)
      if (Math.abs(shot.rgb[i] - image.rgb[j]) > tolerance) return false;
  }
  return true;
}

/** The canvas around the image (`--pf-bg-0`). The darkest rock on the walks' map is 40, 40, 40. */
const SURROUND = [0x1b, 0x1b, 0x1b];

/** Where the image is on a picture of the canvas: the box around every pixel that isn't surround. */
export function imageOn({ width, height, rgb }) {
  let [left, top, right, bottom] = [width, height, 0, 0];
  for (let y = 0, i = 0; y < height; y++)
    for (let x = 0; x < width; x++, i += 3) {
      if (SURROUND.every((v, c) => Math.abs(rgb[i + c] - v) <= 4)) continue;
      left = Math.min(left, x);
      right = Math.max(right, x + 1);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y + 1);
    }
  return { left, top, right, bottom };
}
