// A generated token keeps its transparency in an export, also with an edit across its edge
// (export Appendix A rows 16 and 17, FR-EXP-36 to 39, #78).
//
// The fake generate model with a transparent background makes an opaque disc in the middle of a
// square (radius 45 % of its side) with alpha 0 around it, and noise as colour, also under alpha 0.
import { basename, join } from "node:path";

import { readPng } from "../../lib/png.mjs";
import { countPixels, sameRgb } from "../lib/pixels.mjs";
import { step } from "../lib/steps.mjs";
import { filesIn, readJson, sha256 } from "../lib/ui.mjs";

const NAME = "Shield bearer";
const MODEL = "fake-gen-wh";
const WARNING =
  "Part of an edit lies outside the outline and won't be exported.";
const REASON = "JPEG can't store transparency";
const GREY = 128;

const manifest = (w) => readJson(join(w.state.dir, "project.json"));
const png = (w, rel) => readPng(join(w.state.dir, ...rel.split("/")));
const exported = (w) => join(w.state.dir, "exports", `${NAME}.png`);
const box = (w) => w.ui.id("exp-panel-alpha");
const format = (w, f) => w.ui.id(`exp-panel-format-${f}`);
const warnings = (w) => w.ui.id("exp-panel-warnings");

const inRect = (r, x, y) =>
  x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;

/** Ctrl+E, then waits until the plan is full resolution and Start is ready. */
async function openExport(w) {
  const { app, check, ui, state } = w;
  await app.page.keyboard.press("Control+e");
  await check.until(
    "the Export panel plans the full resolution",
    () => ui.text("exp-panel-plan"),
    (t) => t.startsWith(`${state.image.w}×${state.image.h} · Full resolution`),
  );
  await check.until("Start is ready", () =>
    ui.id("exp-panel-start").isEnabled(),
  );
}

/** Clicks Start (Replace when the file exists) and returns the decoded file. */
async function exportPng(w, { replace }) {
  const { check, ui } = w;
  const before = manifest(w).export?.last ?? null;
  const start = ui.id("exp-panel-start");
  await check.until(
    replace ? "the button says Replace" : "the button says Export",
    () => start.innerText(),
    (t) => t.startsWith(replace ? "Replace" : "Export"),
  );
  await start.click();
  const { last } = await check.until(
    "the export is in project.json",
    () => manifest(w).export,
    (e) => !!e?.last && JSON.stringify(e.last) !== JSON.stringify(before),
  );
  const shown = await check.until("the toast names the file", () =>
    ui.id("exp-toast-path").textContent(),
  );
  check.eq(
    "it is the PNG",
    basename(shown.replaceAll("\\", "/")),
    basename(exported(w)),
  );
  await ui.id("exp-toast-close").click();
  return { last, got: readPng(exported(w)) };
}

export default {
  title: "Transparent token: export with and without its transparency",
  steps: [
    step("Tokens: + New → Generate new…", async (w) => {
      const { app, check, ui, state } = w;
      await app.start();
      await ui.id("prj-rail-tokens").click();
      await check.until(
        "Home shows Tokens",
        () => ui.text("prj-home-title"),
        "Tokens",
      );
      await ui.id("prj-home-new").click();
      await ui.id("prj-home-new-generate").click();
      await ui.id("gen-new-name").fill(NAME);
      // A preset would set an export target (#79); this walk exports at full resolution.
      await check.until("the dialog offers a preset", () =>
        ui.id("pre-new-select").isEnabled(),
      );
      await ui.id("pre-new-select").click();
      await ui.page
        .locator('[data-testid="pre-new-select-option"][data-record-id="none"]')
        .click();
      await check.until(
        "No preset is chosen",
        () => ui.text("pre-new-select"),
        (t) => t.includes("No preset"),
      );
      await ui.id("gen-new-ok").click();
      await check.until(
        "the project opens on New image",
        () => ui.text("prj-panel-name"),
        (t) => t.includes(NAME),
      );
      await check.until("with its panel", () => ui.id("gen-panel").isVisible());
      state.dir = join(app.library, "Tokens", NAME);
      check.eq("it has no image yet", manifest(w).layers, []);
      await check.until(
        "its Preset row says No preset",
        () => ui.text("pre-row-select"),
        (t) => t.includes("No preset"),
      );
    }),

    step("Generate a token with a transparent background", async (w) => {
      const { check, ui, state } = w;
      await ui.id("gen-panel-model").click();
      await ui.page
        .locator(
          `[data-testid="gen-panel-model-option"][data-record-id="${MODEL}"]`,
        )
        .click();
      const background = ui.page.locator(
        '[data-testid="gen-control-input"][data-record-id="background"]',
      );
      await check.until(
        "a token starts with a transparent background",
        () => background.getByRole("combobox").innerText(),
        (t) => t.includes("transparent"),
      );
      await ui.id("prm-block-prompt").fill("A round shield with a brass rim");
      await ui.generate({ panel: "gen", limits: { cap: 50, threshold: 10 } });
      const m = manifest(w);
      state.results = m.candidates.map((c) => c.id);
      check.ok(`${state.results.length} on disk`, state.results.length > 0);
    }),

    step("Pick a candidate", async (w) => {
      const { app, check, ui, state } = w;
      await check.until(
        "the picker shows it",
        () => ui.id("edt-picker-item").count(),
        state.results.length,
      );
      await app.page.keyboard.press("1");
      await check.until("Accept is ready", () =>
        ui.id("edt-picker-accept").isEnabled(),
      );
      await ui.id("edt-picker-accept").click();
      const m = await check.until(
        "it is the bottom image",
        () => manifest(w),
        (x) => x.layers.length === 1 && x.layers[0].kind === "base",
      );
      const [base] = m.layers;
      check.eq("the first one", base.candidate_id, state.results[0]);
      const job = readJson(
        join(state.dir, ".pforge", "jobs", base.job_id, "job.json"),
      );
      const results = filesIn(join(state.dir, job.iteration.dir)).map((f) =>
        sha256(join(state.dir, job.iteration.dir, f)),
      );
      state.base = join(state.dir, ...base.file.split("/"));
      state.baseHash = sha256(state.base);
      check.ok("byte for byte the result", results.includes(state.baseHash));
      state.token = readPng(state.base);
      state.image = { w: state.token.width, h: state.token.height };
      check.ok("it has an alpha channel", state.token.alpha);
      const clear = countPixels(state.token, (i) => state.token.alpha[i] === 0);
      check.ok(
        `${clear} of its pixels are transparent, not all`,
        clear > 1000 && clear < state.token.alpha.length / 2,
      );
      const { token } = state;
      check.ok(
        "with colour hidden under them",
        countPixels(
          token,
          (i) => token.alpha[i] === 0 && token.rgb[i * 3] !== GREY,
        ) > 1000,
      );
      await check.until(
        "the canvas shows it",
        () => ui.attr("edt-canvas-stage", "data-image-loaded"),
        "true",
      );
    }),

    step("Ctrl+E, export a PNG", async (w) => {
      const { check, state } = w;
      await openExport(w);
      await check.until("Keep transparency shows", () => box(w).isVisible());
      check.eq("it is ticked", await box(w).isChecked(), true);
      check.eq(
        "PNG is chosen",
        await format(w, "png").getAttribute("data-state"),
        "checked",
      );
      check.eq("with no warning", await warnings(w).count(), 0);
      const { last, got } = await exportPng(w, { replace: false });
      check.eq("the record says so", last.alpha, true);
      check.eq(
        "the size is the token’s",
        [got.width, got.height],
        [state.image.w, state.image.h],
      );
      check.ok(
        "every colour is the picked file’s",
        got.rgb.equals(state.token.rgb),
      );
      check.ok("and every alpha", got.alpha?.equals(state.token.alpha));
    }),

    step("Draw a region over the edge, paint and generate", async (w) => {
      const { app, check, ui, state } = w;
      const { w: side } = state.image;
      await ui.page
        .locator('[data-testid="gen-tab"][data-record-id="region"]')
        .click();
      await check.until("Region edit asks for a box", () =>
        ui.id("rgn-panel-empty").isVisible(),
      );
      // The disc's edge at 45°, in the middle of the box.
      const c = {
        x: side * (0.5 + 0.45 * Math.SQRT1_2),
        y: side * (0.5 - 0.45 * Math.SQRT1_2),
      };
      const half = side * 0.15;
      const rect = { x: c.x - half, y: c.y - half, w: 2 * half, h: 2 * half };
      state.region = await ui.drawRegion(state.image, rect);
      // A wide brush: the blend's 48 px feather would leave little of a thin stroke.
      await app.page.keyboard.press("b");
      const size = async () =>
        Number(await ui.attr("edt-toolbar-size", "data-value"));
      for (let i = 0; i < 20 && (await size()) < 150; i++)
        await app.page.keyboard.press("]");
      check.ok("] makes the brush wide", (await size()) >= 150);
      await ui.paint(state.image, state.region);
      await ui.id("prm-block-prompt").fill("A dent in the rim");
      // One seed, so the walk makes the same edit every time.
      await ui.id("rgn-panel-seed-pin").click();
      await ui.id("rgn-panel-seed-value").fill("7");
      await ui.generate({});
      check.eq("two jobs on disk", manifest(w).jobs.length, 2);
    }),

    step("Accept the edit", async (w) => {
      const { app, check, ui, state } = w;
      await check.until(
        "the picker has three",
        () => ui.id("edt-picker-item").count(),
        3,
      );
      await app.page.keyboard.press("1");
      await check.until("Accept is ready", () =>
        ui.id("edt-picker-accept").isEnabled(),
      );
      await ui.id("edt-picker-accept").click();
      const m = await check.until(
        "a patch layer is on disk",
        () => manifest(w),
        (x) => x.layers.length === 2,
      );
      const patch = m.layers[1];
      const drawn = png(w, patch.file);
      check.eq(
        "its file is as big as its place",
        [drawn.width, drawn.height],
        [patch.rect.w, patch.rect.h],
      );
      const { token } = state;
      const under = (x, y) =>
        token.alpha[(patch.rect.y + y) * token.width + patch.rect.x + x];
      const at = (side) =>
        countPixels(
          drawn,
          (i, x, y) => drawn.alpha[i] > 128 && (under(x, y) === 255) === side,
        );
      const [inside, outside] = [at(true), at(false)];
      check.ok(`it covers ${inside} px of the token`, inside > 500);
      check.ok(`and ${outside} px outside its outline`, outside > 500);
      check.eq(
        "the bottom image is untouched",
        sha256(state.base),
        state.baseHash,
      );
      state.patch = patch.rect;
    }),

    step("The plan warns about the part outside the outline", async (w) => {
      const { check, ui } = w;
      const before = sha256(exported(w));
      await openExport(w);
      await check.until(
        "it says what won’t be exported",
        () => warnings(w).innerText(),
        (t) => t.includes(WARNING),
      );
      check.eq("nothing is exported yet", sha256(exported(w)), before);
      await ui.id("exp-panel-start").scrollIntoViewIfNeeded();
    }),

    step("Export it: the edit is cut at the outline", async (w) => {
      const { check, state } = w;
      const { got } = await exportPng(w, { replace: true });
      const { token, patch } = state;
      check.ok(
        "the alpha is still the token’s, pixel for pixel",
        got.alpha?.equals(token.alpha),
      );
      const changed = (test) =>
        countPixels(got, (i, x, y) => !sameRgb(got, token, i) && test(i, x, y));
      check.eq(
        "no pixel outside the patch changed",
        changed((i, x, y) => !inRect(patch, x, y)),
        0,
      );
      check.eq(
        "nor one outside the outline",
        changed((i) => token.alpha[i] === 0),
        0,
      );
      const edited = changed(() => true);
      check.ok(`the edit shows inside it (${edited} px)`, edited > 500);
      state.kept = got;
    }),

    step("JPEG has no Keep transparency", async (w) => {
      const { check, ui } = w;
      await format(w, "jpeg").click();
      await check.until("the box is disabled", () => box(w).isDisabled());
      check.eq("and unticked", await box(w).isChecked(), false);
      check.eq(
        "with the reason",
        await ui.text("exp-panel-alpha-reason"),
        REASON,
      );
      await check.until(
        "nothing is cut, so no warning",
        () => warnings(w).count(),
        0,
      );
    }),

    step("PNG again, without the transparency", async (w) => {
      const { check, state } = w;
      await format(w, "png").click();
      await check.until("the box is as it was: ticked", () =>
        box(w).isChecked(),
      );
      await check.until(
        "and the warning is back",
        () => warnings(w).innerText(),
        WARNING,
      );
      await box(w).uncheck();
      await check.until(
        "without it nothing is cut: no warning",
        () => warnings(w).count(),
        0,
      );
      const { last, got } = await exportPng(w, { replace: true });
      check.eq("the record has no alpha", last.alpha, undefined);
      check.eq("the file has no alpha channel", got.alpha, null);
      const { token, patch, kept } = state;
      const clear = (i) => token.alpha[i] === 0;
      const isGrey = (i) => [0, 1, 2].every((c) => got.rgb[i * 3 + c] === GREY);
      check.eq(
        "every transparent pixel off the patch is #808080",
        countPixels(
          got,
          (i, x, y) => clear(i) && !inRect(patch, x, y) && !isGrey(i),
        ),
        0,
      );
      check.ok(
        "the edit shows outside the outline too",
        countPixels(
          got,
          (i, x, y) => clear(i) && inRect(patch, x, y) && !isGrey(i),
        ) > 500,
      );
      check.eq(
        "the token itself is the same in both exports",
        countPixels(got, (i) => !clear(i) && !sameRgb(got, kept, i)),
        0,
      );
    }),

    step("Close and reopen: the unticked box is remembered", async (w) => {
      const { check, ui } = w;
      await ui.id("prj-panel-close").click();
      await check.until(
        "Home shows Tokens",
        () => ui.text("prj-home-title"),
        "Tokens",
      );
      check.eq("it is saved", manifest(w).export.keep_alpha, false);
      await ui.openMap(NAME);
      await openExport(w);
      await check.until("the box shows", () => box(w).isVisible());
      check.eq("unticked", await box(w).isChecked(), false);
      check.eq("and can be ticked", await box(w).isEnabled(), true);
      check.eq("with no warning", await warnings(w).count(), 0);
    }),
  ],
};
