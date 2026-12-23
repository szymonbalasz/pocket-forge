---
feature: token-item-presets
prefix: PRE
owner: spec-token-item-presets
status: complete   # unclaimed → claimed → draft → in-review → complete (owner only)
depends_on: [new-asset-generation, prompt-helper, reference-packs, export, asset-project, mcp-endpoint]
---

# Token and item presets

> Accepted 2026-12-23 with every bold pick in [§15](#15-open-questions) (#79).

## 1. Summary
A **preset** is a named set of choices the app already has: prompt helper ticks, shape, background, reference packs and export settings. Picking one on a Tokens or Items project fills in the New image tab and the Export panel in one step. Everything it sets stays visible and can be changed. Tokens also get a **creature size**: how many squares a side the creature takes, which sets the export size. Presets add nothing hidden to the prompt.

## 2. Scope
Tier A (#78, #79): "Token workflow and presets" and "Item art workflow and presets" ([feature-tiers](../feature-tiers.md)). Maps have no presets.

## 3. Goals
- A new token or item starts with a good setup, with no more clicks than today.
- Two tokens made weeks apart with the same preset ask for the same framing, shape and background, and come out at the same px per square.
- What a preset set is visible before any spend, and the final prompt preview shows every word (#58).
- One system: a preset only points at helpers, packs and settings that exist without it.

## 4. Non-goals
- Art recipes, cards, frames or borders drawn by the app, batch generation, new providers or models.
- Presets for Maps or for Region edit. Presets per campaign or per project.
- Style text or images inside a preset (see the table below). Other model controls, such as quality.
- Sharing or syncing presets between machines (OQ-PRE-02). Removing a background. Settings for a particular third-party VTT (KQ-21).

**Where things belong**

| What | Where it lives |
|---|---|
| Framing and layout words ("centred, seen from above") | a prompt helper |
| The look of a campaign (palette, line, mood) | a reference pack; style words go into a helper you write |
| Which of these go together, plus shape, background and export | a preset, which holds only their ids and settings |
| Creature size | the project: a goblin and a dragon can share a preset |
| Approved references, constraints and tested settings as one guide | an art recipe (tier A, later) |

## 5. User stories
- As a DM preparing a session, I click + New on Tokens, type "Goblin archer", keep **Token, top-down** and size 1, write a prompt and generate.
- My ogre takes 2 squares a side. I set that once, and the export is 280 × 280 px at 140 px per square.
- I tick my "Ink style" pack, set up an item the way I like and save it as "Loot card art". The next twenty items start from it.
- I pick a preset that wants a transparent background on a model that can't make one, and the app tells me so before I pay.

## 6. Functional requirements

### Presets
| ID | Requirement (testable) |
|---|---|
| FR-PRE-01 | A **preset** is `{id, kind: token \| item, name (1–40 chars), values, builtin}`. `values` holds the groups of FR-PRE-02. Ids are `builtin:<slug>` or a ULID. Names are unique per kind, ignoring case, built-ins included. At most 40 user-made presets. |
| FR-PRE-02 | **Groups in `values`:** `helpers[]{id, label}` · `shape{aspect, long_side}` · `background: transparent \| opaque` · `packs[]{pack_id, pack_name}` · `model_id` (OQ-PRE-06) · `export{target_px_per_square (tokens only), format}`. A group that is absent is left alone when the preset is applied. A preset never holds the typed prompt, seed, sketch, creature size, single reference ticks or roles, or any other control. |
| FR-PRE-03 | **Built-ins** are the four in [Appendix A](#appendix-a-built-in-presets) (OQ-PRE-07). They can't be edited, hidden or deleted (OQ-PRE-11). To change one, apply it, adjust, and save under a new name. |
| FR-PRE-04 | User-made presets are stored in `<data-dir>/settings.json`, section `presets` (OQ-PRE-02). An absent section means built-ins only. An invalid section means built-ins only plus a warning. The next write starts a new section and keeps the unreadable one beside it as `presets_unreadable`, so you can go on and nothing is lost. If that place is taken, it goes to `presets_unreadable_2`, and so on. |

### Applying
| ID | Requirement (testable) |
|---|---|
| FR-PRE-05 | **Applying copies values** (OQ-PRE-01). Each group in the preset replaces the matching choice in the New image tab or the export settings. Everything else keeps its value. Editing or deleting a preset later changes no project. |
| FR-PRE-06 | `pre_resolve{preset_id, model_id, project_id?}` works out the values for that model and returns them with `notices[]`. It writes nothing. The window puts them into `draft.generate` and the export settings through the existing saves (FR-GEN-19, FR-EXP-25). Applying never submits. The estimate updates as after any change (FR-GEN-20). |
| FR-PRE-07 | **Helpers** (OQ-PRE-12): your own preset sets the ticks to exactly its helpers. A built-in preset also ticks the helpers you made "On by default" (FR-PRM-05), so your style words stay on. A deleted, hidden or wrong-kind helper is skipped, with a notice naming it. The texts sent are the current ones and show in "Final prompt (as sent)" (FR-PRM-08). |
| FR-PRE-08 | **Shape:** on a width/height model, the aspect and long side go through `gen_size_fit` (FR-GEN-10), with its notices. On an aspect model that lacks the ratio, the nearest one is used (FR-GEN-09's rule), with a notice. |
| FR-PRE-09 | **Background:** sets the control with role `background`. If the preset wants transparent and the model has no such control or value, nothing is set and a notice says "This model can't make a transparent background" (OQ-PRE-08). Nothing is added to the prompt instead. For opaque there is no notice, because such a model always fills the background. |
| FR-PRE-10 | **Packs:** the picked packs become the preset's packs. Which images are ticked follows FR-REF-17 and 18. A pack is found by `pack_id` in any library root; one that isn't found is skipped, with a notice naming it. If the model takes no references, the packs stay picked, nothing is sent (FR-REF-15) and a notice says so. The project's own references are untouched. |
| FR-PRE-11 | **Model** (OQ-PRE-06): a model in the preset is selected first, and the other groups are resolved for it. If it isn't offered, the current model stays, with a notice. |
| FR-PRE-12 | **Label:** `draft.generate.preset{id, name, changed}` records the last applied preset. When the user edits anything a group of it set, `changed` becomes true and the tab shows "<name> · changed". |
| FR-PRE-13 | **Model change:** while the label isn't "changed", picking another model resolves the preset's shape, background and pack notices again for the new model. That doesn't mark it changed, unless the preset holds a model. |
| FR-PRE-14 | **Retry** (FR-GEN-32) fills the tab from the job and clears the label. The job record has no preset field, because it already holds every value that was sent. `gen_job_estimate` and `gen_job_submit` don't change. |
| FR-PRE-15 | **New project** (OQ-PRE-03): on Tokens and Items, the Generate new… dialog has a preset select. It starts on the kind's last choice, "No preset" included, and on the first built-in the first time or when the last choice was deleted. On Tokens it also has the creature size, starting at 1. Both are applied once the new project is open and its model is loaded. If that fails or the app closes first, the project stays valid with GEN's defaults. |
| FR-PRE-16 | Choosing "No preset" clears the label and changes nothing else. |

### Saving
| ID | Requirement (testable) |
|---|---|
| FR-PRE-17 | **Save as preset…** takes the tab's current helper ticks, shape, background and export format, on Tokens also the target px per square. Two checkboxes add the picked packs (on when there are any) and the model (off). The dialog lists what will be saved. A background is saved only when the model has that control. |
| FR-PRE-18 | On a user-made preset, **Update** saves the current setup over it, and **Rename** and **Delete** are offered. Delete asks first, inline. There is no trash. A project whose label names a deleted preset keeps its values and shows the stored name. |

### Creature size
| ID | Requirement (testable) |
|---|---|
| FR-PRE-19 | **Creature size** is ½, 1, 2, 3 or 4 squares a side, on Tokens projects only. It belongs to the project and is saved with its export settings as `creature_size` (OQ-PRE-04). It never changes the prompt, the size asked from the model or the cost. |
| FR-PRE-20 | With a creature size, source px per square = the image's **long side** ÷ squares, so the whole token fits in its squares. The grid inputs are hidden and ignored but keep their values. "Use the grid" clears the creature size; if no grid is set, it clears the target too (full resolution), because a target needs a source (FR-EXP-07). Output size, limits, warnings and file name stay EXP's (FR-EXP-07, 08, 14). Example: 1024 × 1024 at size 2 and 140 px per square → 280 × 280, `Ogre_140px.png`. |
| FR-PRE-21 | EDT's display size (`Ctrl+2`) uses this source value, so it shows the token as large as in the VTT (FR-EXP-26). |
| FR-PRE-22 | Applying a token preset with a target to a project that has neither a creature size nor a grid sets the size to 1, with a notice. An existing size or grid is kept. `pre_resolve` decides this when it gets a `project_id`, so it is the same for the window and for agents. In the new-project dialog the size chosen there wins. |

### General
| ID | Requirement (testable) |
|---|---|
| FR-PRE-23 | Read-only project: the preset select is disabled and nothing is applied. Saving the shown setup as a preset still works. |
| FR-PRE-24 | Every capability is a `pf-core` command (§9), with inputs checked at the boundary. A failed command changes nothing. |
| FR-PRE-25 | **Agents** (OQ-PRE-10): the MCP endpoint gets two read-only tools, `presets_list{kind}` and `preset_resolve{project_id, preset_id, model_id}`. The agent puts the values into its own estimate, submit and export inputs. The owner's draft, settings and presets are never written (FR-MCP-13). |

## 7. UI/UX notes
- **Ownership:** `app/src/features/presets/` holds the preset row, the dialog fields and the save dialog, exported from its `index.ts`. GEN renders them in its tab and dialog, as it does REF's and PRM's blocks. The creature size select in the Export panel is EXP's own.
- **New image tab, Tokens and Items:** a **Preset** row at the top, above Model: a select (`pre-row-select`: No preset, built-ins, then yours by name) and a menu (`pre-row-menu`: Save as preset…, Update, Rename, Delete). Under it one line says what was set, for example "2 helpers · 1:1 · transparent · 140 px per square PNG" (`pre-row-summary`), and then the notices (`pre-row-notice`). A new apply replaces both.
- **Generate new… dialog:** `pre-new-select` and, on Tokens, `pre-new-size`. The focus stays on the name.
- **Save dialog:** `pre-save-{name,packs,model,ok,cancel}`.
- **Export panel, Tokens:** `exp-panel-creature-size`, above the grid inputs: Tiny ½ · Small or Medium 1 · Large 2 · Huge 3 · Gargantuan 4 · Use the grid.
- **States:** *empty* (no presets of your own) built-ins only · *loading* (capabilities) the select is disabled · *job running* the select works, because the job keeps its own inputs · *offline* resolves against the cached model list; with none, the select is disabled with the reason · *error* one line under the row, nothing applied · *provider unavailable* as offline · *read-only* FR-PRE-23.

## 8. Data and file effects
All fields are new and optional. PRJ owns the schema.

| What | Where | Recoverable |
|---|---|---|
| User-made presets | `settings.json` `presets{items[]{id, kind, name, values}, last{token?, item?}}`; `last` is a preset id, or `none` | per machine; lost with the settings file |
| Label | `project.json` `draft.generate.preset{id, name, changed} \| null` | with the project |
| Creature size | `project.json` `export.creature_size`: 0.5, 1, 2, 3, 4 or null | with the project |
| Job, results, revisions | no new field | — |

**Existing projects and drafts:** nothing is migrated. No label reads as "No preset". No creature size means today's export. Nothing is applied when a project opens. An older app version ignores the new fields. It keeps the creature size, but drops the label when it saves the New image draft. That does no harm, because the values themselves were copied.

**Changes to accepted text** (made 2026-12-23, #79; the target texts count)

| Where | Today | Change | OQ |
|---|---|---|---|
| GEN §4 | presets "beyond the defaults in §6" are a non-goal | point here | 14 |
| FR-GEN-01 | the dialog asks for a name | adds the preset and creature size (FR-PRE-15) | 03, 14 |
| FR-GEN-10, 12 | defaults 1:1, 1024, transparent on Tokens | unchanged with no preset; an applied preset counts as the user's choice | 14 |
| FR-GEN-19, 32 | the draft's fields; what Retry fills | add `preset`; Retry clears it | 14 |
| FR-GEN-03, FR-EXP-04 | `export_set_settings` fails with `no_image` | it works with no image: ranges are checked, and the limits that need the image are checked by plan and start, which still fail with `no_image` | 13 |
| FR-EXP-06, 07, 25, 26 | source from px (8–1024) or whole cells | adds `creature_size` as a third source (FR-PRE-20). Neither of today's two can express ½ on a 1024 px token | 04, 13 |
| PRM Appendix A | nine starter helpers | adds two (Appendix A) | 07 |
| FR-PRJ-39, schema §4.5, §4.10, §5 | — | the fields above | 15 |
| MCP Appendix A, FR-MCP-10 | tool, never and not-in-v1 lists | tools `presets_list` (`pre_list`) and `preset_resolve` (`pre_resolve`); never: `pre_save`, `pre_delete`, `pre_set_last`; `creature_size` in the export tools' settings | 10 |

## 9. Commands and events
| Command | Input → result | Errors |
|---|---|---|
| `pre_list` | `{kind?}` → `{presets[]{id, kind, name, values, builtin}, last{token?, item?}}`, built-ins first | — |
| `pre_save` | `{id?, kind, name, values}` → preset; no `id` = new, an `id` = update or rename | `invalid_input(field)` (also for a built-in id), `name_taken`, `too_many`, `not_found`, settings errors |
| `pre_delete` | `{id}` → ok | `invalid_input` (a built-in), `not_found`, settings errors |
| `pre_set_last` | `{kind, preset_id \| null}` → ok; written when a new project is made. `null` = "No preset" | `not_found`, settings errors |
| `pre_resolve` | `{preset_id, model_id, project_id?}` → `{model_id, values{prompt_helpers?, size?, controls?, packs?, export?}, notices[]{code, message, name?}}`; writes nothing. With `project_id` (checked as FR-EXP-35), `export` may carry `creature_size` (FR-PRE-22) | `not_found`, `invalid_input(preset_id)` (the project is of another kind), `unknown_model`, `no_project`, `unknown_id(project_id)`, PRV errors when no capabilities are cached |

- **Order:** `pre_list` gives the built-ins in Appendix A's order, then yours by name.
- **`last`:** a key is absent (never chosen, or that preset was deleted), `"none"` (No preset) or the id of a preset that exists. Absent means the first built-in. `pre_delete` clears it in the same write.
- **Notices:** `message` is a plain sentence for the window and for agents. `name` is the helper's label, the pack's or the model's name, or for `ratio_changed` the ratio the preset asked for.
- **Notice codes:** `helper_missing`, `pack_missing`, `model_missing`, `ratio_changed`, `background_unavailable`, `references_unavailable`, `creature_size_set`, plus `gen_size_fit`'s own.
- **`values.size`** is `{mode: "ratio", aspect, long_side}`: what the preset asks for, not the fitted px. Where the model lacks the ratio, `aspect` is the nearest one.
- **`values.controls`** holds only the background control. Opaque is set when the model has that value.
- **`values.packs`** is `{pack_id, name}` with the pack's name now. A pack is found by id only. `[]` = the preset's packs are all gone.
- **`values.export.target_px_per_square`:** always there for a token preset with an export group, and `null` means full resolution. Never there for an item preset.
- **Kinds:** `pre_list{kind: map}` is an empty list; elsewhere `map` is `invalid_input(kind)`, and so is another `kind` with an existing `id`. `pre_set_last` with a preset of the other kind is `not_found`.
- **Event:** `pre:changed` after a save or a delete, with the full `pre_list` result. `pre_set_last` sends none.
- **A deleted preset on a label:** `pre_resolve` answers `not_found`. On a model change (FR-PRE-13) the window then resolves nothing and shows no error; the project keeps its values and its label (FR-PRE-18).

## 10. Provider interaction
No calls of its own beyond the model list and capabilities, which PRV caches. Applying a preset can change the estimate, which GEN asks for as usual. The spend rules don't change (FR-GEN-21).

## 11. Edge cases
| Case | Behaviour |
|---|---|
| Crash mid-save | `settings.json` is written temp → rename: the old or the new list. An applied preset not yet saved to the draft is lost with the last seconds of typing (FR-PRJ-19). |
| Sync conflict or locked project file | The draft save's own handling. Presets aren't in the library, so they never conflict. |
| Offline, provider error or timeout | FR-PRE-06 uses cached capabilities. With none: an error line, nothing applied. |
| Very large image | No effect. EXP's limits apply (scale ≤ 4, side ≤ 16384 px). |
| Invalid `presets` section | FR-PRE-04. |
| Non-square token | The long side fills the squares: 4:5 at size 1 and 140 → 112 × 140 px. |
| Pick of an image with another size | The creature size stays, and the source px per square follows the new image. |
| A helper or pack edited after saving | The current text and images are used. That is intended: tune once, and every preset follows. |
| Two windows save presets | The last write wins, as for helpers. |
| Undo | Applying isn't on the undo stack, like every New image draft change (R98). |

**Transparent export** (FR-EXP-36–39, [ADR 0008](../architecture/adr/0008-export-transparency.md)): a token made with a transparent preset exports as a transparent PNG at its creature size. A preset never touches **Keep transparency**.

**Animated tokens later (#27).** A single creature, whole in frame, on a transparent background is a natural starting still. Creature size and target px per square belong to the project's export, so they can apply to an animated export too. New preset groups can be added without changing saved presets. Nothing else is assumed here.

## 12. Performance budget
`pre_list` and `pre_resolve` with cached capabilities: < 10 ms. Applying updates the tab in < 100 ms, without the estimate. No image is read.

## 13. Test plan
- **Rust unit** (`fr_pre_NN_*`): validation, limits and names (01, 02); built-ins point at existing helpers and pass validation (03); absent, invalid and unknown-field sections (04); resolve per group on `fake-gen-wh` and `fake-gen-aspect`, with every notice code (06–11); a built-in keeps default-on helpers and your own preset doesn't (07); size 1 only with neither size nor grid (22); an unreadable section is set aside on the next write (04); Use the grid with and without a grid; source px per square for every size, square and 4:5, with ½ on 1024 px (20); Tokens only (19).
- **Integration** (pf-core + fake provider): new token → resolve → draft and export settings saved with no image → generate → pick → export at 280 × 280; the job's `final_prompt` equals the preview; reopen keeps label and size; an old project and draft without the fields behave as before; a failed settings write changes nothing (24).
- **pf-mcp:** both tools; each `pre_*` command is in one list; the draft and settings are unchanged after a resolve (25).
- **Vitest:** the label and "changed" (12); a model change resolves again (13); Retry clears the label (14); No preset (16); save, update and delete (17, 18); display size (21); read-only (23).
- **Thin e2e** (Playwright, mocked commands): + New → preset and size → the tab is filled → Save as preset… → a second project starts from it (15).
- **Fixtures:** generated only (KQ-22): the fake models, REF's pattern swatches as a pack, and a `settings.json` with two user-made presets. No personal art.
- **App walkthrough** (scripted: [`presets`](../../scripts/walk/walks/presets.mjs); dev build, fake provider, `PF_DATA_DIR=.pf-dev/data`, `PF_LIBRARY_DIR=.pf-dev/library`, `PF_SHELL_LOG` set):

| # | Step | Expected |
|---|---|---|
| 1 | Tokens → + New → Generate new…, name "Ogre", size 2, keep Token, top-down | The tab opens with the preset's name, 2 helpers ticked, 1:1, 1024 |
| 2 | Pick `fake-gen-wh`, type "an ogre with a club" | Background transparent; the final prompt shows the typed text and both helper texts |
| 3 | Generate, pick a candidate, open Export | Size 2, 140 px per square, PNG; plan 1024×1024 → 280×280, `exports/Ogre_140px.png` |
| 4 | Export; `Ctrl+2` | The file is 280 × 280 and transparent; the canvas shows the token at that size |
| 5 | Set the size to ½, then Use the grid | Plan 70×70; then the grid inputs are shown empty, and the target is cleared: 1024×1024, full resolution |
| 6 | Untick a helper | The label says "· changed" |
| 7 | Pick a pack of swatches, Save as preset… "Ink tokens" with packs on | It is in the list; `settings.json` holds ids and names, no text and no images |
| 8 | New token with "Ink tokens" | Preselected after its first use; the pack is picked, the helper is unticked |
| 9 | Items: on `fake-gen-aspect`, apply Item, illustration, then Item, icon | First ratio 3:4 with a notice, because the model has no 4:5; then 1:1 with the background notice |
| 10 | Delete the pack, then apply "Ink tokens" again | A notice names the missing pack; the rest is applied |
| 11 | Restart; open Ogre, then a token made before presets | Label and settings are kept (Ogre: changed, full resolution); the old token shows No preset and today's export |

## 14. Build split
| # | Slice | Shared files (AGENTS §9) | Depends on |
|---|---|---|---|
| 1 | Presets core: settings section, built-ins, the two helpers, `pre_*` commands, their MCP classification | command registry (append), schema §5 (add) | — |
| 2 | Creature size: source px per square, settings with no image, the Export panel select, the MCP export field | schema §4.10 (add) | — |
| 3 | UI: preset row, dialogs, apply, label, model change, Retry | schema §4.5 (add) | 1, 2 (it can start against §9 with mocked commands) |
| 4 | MCP tools `presets_list` and `preset_resolve`; the walkthrough script | none | 1, 2; the walkthrough also needs 3 |

Slices 1 to 3 can run in parallel. FR-PRE-22 needs the field of slice 2 inside slice 1's command.

## 15. Open questions
All picks below were accepted as written (#79).

| ID | Question | Options (pick in **bold**) | Blocking? | Affects |
|---|---|---|---|---|
| OQ-PRE-01 | Does a project stay linked to its preset? | **A. No, applying copies the values**: an old project never changes by itself, but editing a preset doesn't update projects / B. A live link: one edit reaches every project, including finished ones | Yes | 1, 3 |
| OQ-PRE-02 | Where your own presets live | **A. `settings.json`, per machine, like helpers (#60)**: simple, but you make them again on a second machine / B. In the library, synced: they travel, but your own helpers don't, so ticks would go missing there | Yes | 1 |
| OQ-PRE-03 | What a new token or item starts with | **A. A preset in the name dialog: your last choice, at first the top built-in**: no extra click, but new projects start with helpers ticked, where #60 has them all off / B. "No preset" until you pick one: today's start, one more step each time | Yes | 3 |
| OQ-PRE-04 | Where creature size lives | **A. On the project, in its export settings, measured on the long side**: one preset serves every creature / B. In the preset: one choice less per token, but you need a preset per size | Yes | 2, EXP |
| OQ-PRE-05 | Target px per square in the token built-ins | **A. 140**: the top of your usual map range (#30), and up to size 4 nothing is enlarged from 1024 px / B. 70: smaller files, softer when zoomed in / C. None: full resolution, and creature size has no effect until you set a target | No | 1 |
| OQ-PRE-06 | Can a preset hold the model? | **A. Yes, if you tick it when saving; built-ins never do**: the most consistent results, but applying may change the cost, which the estimate shows / B. No: simpler, but the same preset looks different on each model | No | 1, 3 |
| OQ-PRE-07 | The built-in presets and two new helpers | **A. The four in Appendix A**: a start for you to tune / B. Only top-down token and icon: no new helper for portraits, which then need your own | No | 1, PRM |
| OQ-PRE-08 | A preset wants transparency and the model can't make it | **A. Keep the model and say so**: you decide / B. Switch to the first model that can: fewer steps, but the cost and look change without asking | No | 1, 3 |
| OQ-PRE-09 | Glossary | **A. Add *Preset* (a named set of helper ticks, shape, background, packs and export settings for tokens or items) and *Creature size* (the squares a side a token takes)**, and stop using "presets" for helpers in feature-tiers and "Presets" for zoom levels in FR-EDT-04 / B. Another name, such as *Setup*: no clash, but #78 says presets | No | glossary, EDT |
| OQ-PRE-10 | Presets for agents (names [mcp-endpoint](mcp-endpoint.md)) | **A. Two read-only tools**: an agent's tokens match yours / B. None for now: less to build, and the agent copies the settings by hand | No | 4, MCP |
| OQ-PRE-11 | Can you edit the built-in presets? | **A. No, save your own version**: no edit and reset screens to build, but the four always stay in the list / B. Edit, hide and reset, like helpers: more consistent with them, more to build | No | 1, 3 |
| OQ-PRE-12 | Which helpers does a preset tick? | **A. Your own preset: exactly its helpers. A built-in: its helpers plus the ones you set "On by default"**: your style words stay on, but the two kinds differ a little / B. Always exactly the preset's: one rule, but your default helpers go off on every new token / C. Always add to what is ticked: nothing is lost, but the result depends on what was ticked before | No | 1 |
| OQ-PRE-13 | Changes to [export](export.md) | **A. Accept §8's: `creature_size` as a third source, and export settings that can be saved before the first image**: one home for the size / B. Keep the size in the New image draft until the first pick, then move it: `no_image` stays as it is, but the size lives in two places | Yes | 2, EXP |
| OQ-PRE-14 | Changes to [new-asset-generation](new-asset-generation.md) | **A. Accept §8's: the dialog fields, the row and `draft.generate.preset`** / B. Only the row in the tab: the dialog stays as it is, but a new token takes one more step | Yes | 3, GEN |
| OQ-PRE-15 | Changes to [asset-project](asset-project.md) and the schema | **A. Accept §8's new optional fields and the `presets` settings section** / B. A `presets.json` of its own: damage to one file can't touch the other, but one more file to guard | Yes | 1–3, PRJ |

## Appendix A: built-in presets
The first of each kind is the one a new project starts with. Every shape has a long side of 1024 px, and every export is PNG. Helper ids are shown without their `builtin:` prefix.

| id | Name | Helpers | Aspect | Background | Target |
|---|---|---|---|---|---|
| `builtin:token-top-down` | Token, top-down | `token-single`, `no-text` | 1:1 | transparent | 140 |
| `builtin:token-portrait` | Token, portrait | `token-portrait` (new), `no-text` | 1:1 | transparent | 140 |
| `builtin:item-icon` | Item, icon | `item-single`, `item-icon` (new), `no-text` | 1:1 | transparent | — |
| `builtin:item-illustration` | Item, illustration | `item-single`, `item-plain-bg`, `no-text` | 4:5 | opaque | — |

**New starter helpers** (off by default, like the rest). The portrait needs its own, because `token-single` says "seen from above".

| id | Kinds | Label | Text |
|---|---|---|---|
| `builtin:token-portrait` | token | Portrait | A head-and-shoulders portrait of a single character, centred, facing the viewer. |
| `builtin:item-icon` | item | Icon | A clear silhouette and simple shapes that read well at a small size. |
