---
feature: region-edit
prefix: RGN
owner: rev-region-edit
status: complete   # unclaimed → claimed → draft → in-review → complete (owner only)
depends_on: [asset-project, editor-canvas, provider, export, reference-packs]
---

# Region edit and patch layers

## 1. Summary
MVP scenario steps 2–5. The user marks a **region** with EDT's region tool, paints a **mask** in it, writes the **final prompt** and picks a model. The controls shown are exactly the **model capabilities** (#37). The **job** runs estimate → confirm → submit → poll → fetch (ADR 0001) inside the **spend cap** (#23). The user compares the **candidates** in place and accepts one. Rust bakes the **feather** and **colour match** into a **patch layer** (ADR 0004, KQ-23) and a **revision** is written. The **original** is never touched.

## 2. Scope
Tier S ([feature-tiers](../feature-tiers.md)): localised edit of a masked region via Scenario · region extraction with context · candidate comparison · accept as a patch layer · visible job status and cost, with user-controlled retry · editing the final prompt · model capability discovery, controls reflect the model (#37) · project references and reference packs sent with a job (#51, FR-RGN-41–45). For the [MCP endpoint](mcp-endpoint.md) (#66, #67): `origin`, the agent confirm, mask shapes, the `agent` badge and read-only request, optional `project_id` (FR-RGN-47–54).

## 3. Goals
- Only the region plus its **context margin** is sent, unresampled whenever it fits the model's input limits.
- Cost is visible before and after a job. Spend is bounded and never surprises the user.
- An accepted patch shows no visible seam at 100 % zoom (FR-RGN-32). Mask to accepted patch takes under 5 minutes.
- No job, candidate or accepted state is lost to a crash, a closed project or a closed app.

## 4. Non-goals
- Prompt drafting or rewriting (#9): prompt helpers and the prompt chat are PRM's ([prompt-helper](prompt-helper.md), #60). Art recipes, text-to-image, free move/scale/rotate of a patch layer (tier A). Several active jobs per asset project (#40). Splitting a region into several jobs (OQ-IMG-06 C).
- Owned elsewhere: the region tool, mask painting, compare and picker (EDT) · storage, trash, conflicts, settings, the decoded original (PRJ) · the wire format, uploads, the **model overlay** and `poll_delay` (PRV) · `compose_rect` and export (EXP) · packs, the References block, choosing and preparing references (REF) · the prompt block, prompt helpers, `prompt::compose` and the prompt chat (PRM, #60).

## 5. User stories
- As a DM preparing a session, I drag a box around one room, paint the floor and type "turn this room into a kitchen", so only that room changes.
- I see only the settings the chosen model really has, the estimated cost and my session total before I spend anything. A large job asks twice.
- I watch the job, can cancel it, and find it still running after I close and reopen the app.
- I flip before/after for each candidate in place, star the ones I like, accept one and can undo it. When a result is poor I retry, maybe with a new prompt. Nothing resubmits by itself.

## 6. Functional requirements
| ID | Requirement (testable) |
|---|---|
| FR-RGN-01 | `rgn_region_fit` takes the `{inner}` rect from EDT's region tool (`onRegionChange`, FR-EDT-27, R18), snaps it to integer image px and clamps it to the image. Below 16×16 → `region_too_small`; fully outside → `out_of_bounds`. EDT draws only the validated result. |
| FR-RGN-02 | Context margin: default 128 px, 0–512 (#40). Outer rect = region + context margin, clamped to the image (may be asymmetric). An outer side > 4096 → `region_too_large` (OQ-CNV-04). |
| FR-RGN-03 | Mask (R1): EDT's region-sized mask is padded with 0 to the outer rect, then resampled by the fit scale (box filter), then validated: 8-bit, exactly the sent size, ≥ 1 px > 0. Else `mask_invalid(size\|depth\|empty)`. Context pixels are always 0. While no mask is handed off or EDT's live mask is empty (`useEditorMaskPainted`, FR-EDT-28), the panel requests no estimate and Generate is disabled with the mask hint (R72). |
| FR-RGN-04 | Region pixels = `compose_rect(current layer stack, outer rect)` (FR-EXP-01, #40) on PRJ's decoded `layers[0]` (the original or a picked base image, alpha over the flatten colour; [new-asset-generation](new-asset-generation.md) §8, #60). With no patch layers they equal a crop of `layers[0]` bit for bit. A project with no image yet → `no_image` (FR-GEN-03). Picking the region tool calls `project_prefetch_original`; until the original is ready → `original_unavailable` (R11). |
| FR-RGN-05 | Fit with `input_px{min,max,multiple_of}` (R20): if a side > `max`, downscale with Lanczos3 by `max ÷ longest side` and round each sent side down to `multiple_of`. Otherwise grow the context margin on sides with room until each side is ≥ `min` and a multiple of `multiple_of`; with no room, resample to the nearest valid size. The panel shows "sent unresampled" or "patch N.N× softer" (outer ÷ sent, 1 decimal). Recomputed on every region, margin or model change. |
| FR-RGN-06 | Before any provider call, RGN checks the sent px and encoded bytes against the capabilities and fails with `input_too_large(field, limit)` (R20). PRV's `invalid_request` is the backstop. |
| FR-RGN-07 | The model picker lists `provider_list_models` (masked-edit capable; PRV already drops models with a required unknown input, FR-PRV-10/11/25; a model with a required reference slot is offered and REF enforces its `min`, FR-PRV-32). Offline → the cached list, marked stale. |
| FR-RGN-08 | Controls (#37) are rendered from `provider_get_capabilities` per [Appendix A](#appendix-a-capability-driven-controls): each `controls[]` entry of a known type maps to one control with its range, step, allowed values and default. The source, mask and prompt are bound by `role`, never by input name (R28). No control outside the capabilities is ever shown. The capability `warnings[]` (e.g. an omitted unknown type) are listed in the panel warning. |
| FR-RGN-09 | (#55, R73; #60, R81) The prompt input (PRM's prompt block) holds the typed prompt. The **final prompt** is PRM's compose (FR-PRM-06/07): the typed prompt, then the ticked **prompt helpers**' texts, then the **blend instruction** when the draft's toggle is on (default on), the non-empty parts joined with `\n\n`. The blend instruction is the Settings text (editable, with Reset; Maps keep #55's default; Tokens and Items default to "Keep everything near the edges of the edited area consistent with the surrounding image: continue the existing shapes, colours, lighting, scale and line style across the boundary so there is no visible seam. Place the new content toward the centre of the edited area.", R94, R95) plus, for Maps, "Top-down battlemap view." (always added; a helper with the same text is skipped, FR-PRM-07). The typed prompt is trimmed at the end only when a helper or the instruction follows; with nothing added it is sent byte for byte (R81). An empty typed prompt sends the added parts alone; the instruction is never appended twice. The block shows it under "Final prompt (as sent)" (FR-PRM-08); while a required prompt is blank it shows "—" and a note of what is added at send (BL-39, R81). The job records the final prompt as sent, `typed_prompt`, `blend_instruction` and `prompt_helpers[]` (FR-PRM-09); the estimate id includes none of them. If `prompt_required`, submit is disabled while the typed prompt is empty. |
| FR-RGN-10 | If the capabilities have `seed: true`, the seed is "random" or pinned. The seed actually used is recorded on the job (KQ-17). |
| FR-RGN-11 | The last model and control values, the blend instruction toggle (#55) and the helper ticks (`prompt_helpers`, FR-PRM-05, #60) are kept per asset project in the **draft**. A new region starts with an empty prompt. A remembered value the current capabilities reject resets to the default, with a notice. |
| FR-RGN-12 | An **estimate** is requested 500 ms after the last change to a cost-affecting input: model, sent size, or any control marked `cost_affecting` (R15). Other edits, the prompt included, don't re-estimate. It shows the cost in provider units, or "unknown". A failed estimate shows its error with **Retry** (`rgn-panel-estimate-retry`), which estimates the same inputs again. An answer or an error that arrives after the inputs changed, or after going offline, is dropped. |
| FR-RGN-13 | Submit carries the estimate id, which hashes the cost-affecting inputs. A mismatch → `estimate_stale` and the panel re-estimates once (R69). It resubmits silently only if the fresh estimate is within the confirmed cap, no dearer than the cost shown and needs no unconfirmed confirmation; otherwise the confirm shows again with the new estimate. Stale a second time → no further retry: the panel re-estimates and the user submits again. A second confirm while the first one runs does nothing. |
| FR-RGN-14 | Session spend = Σ cost of the jobs submitted since app start (actual when known, else the estimate; a `lost` job counts its estimate). Spend + estimate > cap → `over_spend_cap`. The dialog shows spend, estimate and cap and offers an explicit "raise cap" field. |
| FR-RGN-15 | An estimate above the per-job threshold needs a second explicit confirmation. An unknown cost always needs one (ADR 0001). |
| FR-RGN-16 | No cap or threshold set → the first submit asks for both (#40). They are stored in PRJ's settings section `spend` (R8). |
| FR-RGN-17 | Before the provider `submit`, the job record (state `requested`), the region PNG and the mask PNG as sent (after fit, before polarity conversion) are committed (R2). When submit returns, PRV's opaque `provider{}`, which holds the **job handle** (OQ-PRV-22), is committed with state `submitted`; the state alone tells whether a handle exists. `provider{}` is persisted verbatim on every later transition. At most one active job per asset project (#40): a second submit → `job_active`. |
| FR-RGN-18 | The job strip (the active job's entry in the iteration tracker, FR-RGN-40) shows state, progress %, elapsed time and cost (estimate, then actual). A "still running" notice appears when `long_running` is true (FR-PRV-19). Every transition emits `rgn:job-state`. |
| FR-RGN-19 | Cancel is offered in `submitted`, `queued` and `running`. On a provider ack → `canceled`. If not cancellable, the panel says so and the job continues. |
| FR-RGN-20 | A failed job shows the normalised error and hint; `insufficient_balance` gets its own message. Nothing is ever resubmitted automatically. |
| FR-RGN-21 | Retry pre-fills the panel from the job (region, margin, its draft mask, typed prompt and blend instruction toggle (R73), helper ticks per FR-PRM-10 (#60: changed ones badged `changed since NNN`, missing ones listed and not sent), model, controls; a new random seed unless pinned), then estimate → confirm again. (#64) Retry first asks "Retry NNN?" (`rgn-job-retry-ask`, Cancel focused); Cancel leaves the panel as it is. |
| FR-RGN-22 | On project open the job runner resumes non-terminal jobs from their job files (the manifest index is rebuilt, R2): `submitted`, `queued`, `running`, `unknown` → poll; `succeeded` → fetch; `requested` → `lost`, with a possible-charge notice (#40) and `error{code: lost, hint}` (R106). A `requested` job goes `lost` only when this process isn't submitting it and it was recorded more than `LOST_AFTER` ago (PRV's submit timeout of 60 s, plus 60 s). A younger one is watched by the runner and goes `lost` when it ages out, unless its job file has moved on meanwhile (R102). |
| FR-RGN-23 | Submit outcome: an error before the request is sent, or a clear refusal by the provider (a connect failure = `offline`, a 4xx, `insufficient_balance`) → `failed`, no spend. A submit the provider may have accepted without confirming it (a timeout, a transfer interrupted after sending, any 5xx, a 2xx without a job id) comes from PRV as `timeout` (FR-PRV-17) → `lost` with the same notice and `error.code: timeout`. It counts its estimate (FR-RGN-14) (R102, R106). A submit that returns a handle for a job already marked `lost` (FR-RGN-22) saves the handle, clears the error and polls: `lost → submitted` is allowed only for a lost job with no handle that was never `submitted` (R102, R106). Offline mid-job → `unknown`; on reconnect the next status decides the exit ([Appendix B](#appendix-b-job-states)). **Poll errors:** errors other than `offline`, `timeout` and `rate_limited` are counted; 10 in a row → `lost` with the handle kept in `provider{}`, the last error's code and a possible-charge hint. A good poll resets the count (R102, R106). Never resubmitted. |
| FR-RGN-24 | Each candidate is stored untouched as returned, as `results/NNN <slug>/NN.<ext>` of its iteration (FR-RGN-39, #44), with its index and provider metadata (R10). One that won't decode is `invalid`; the others stay usable. All invalid → `failed` with `unreadable_candidates`. Aspect differing from the sent one by > 1 % → a warning badge, resized to the outer rect (#40). **Fetch errors** (R102, R106): a fetch error never makes a job `failed`. `offline`, `timeout` and `rate_limited` retry on the poll schedule. Any other fetch error keeps the job `succeeded`, shows the error and a "paid for" hint on the job strip (`rgn-job-fetch-error`), and fetches again after 10 s, doubling to 10 min. **Fetch again** (`rgn-job-fetch-again`, `rgn_job_fetch_again`) fetches at once; it never submits and is refused with `conflict` while the project's spool holds entries (they may hold these candidates, FR-RGN-37). Storing the candidates clears the error. **Dismiss** after at least one failed fetch (R109): the strip offers Dismiss (`rgn-job-dismiss`) with a confirm (`rgn-job-dismiss-ask`: "You may have paid for this; its results can't be downloaded"). It ends the job `failed` with `error.code: fetch_failed`, its handle kept in `provider{}`, and resolved (FR-RGN-28); it is never fetched again or resubmitted. Refused with `conflict` while the spool holds entries. There is no automatic `succeeded → failed` on a fetch error. |
| FR-RGN-25 | For the selected candidate Rust bakes a preview (resize to the outer rect, colour match, feather, alpha) and registers it with `register_transient_image` (FR-EDT-31); `rgn_candidate_preview` returns `{key, rect}` (R16). EDT's compare toggles before/after. Picker thumbnails use `edt_image_open` with `max_side` 256 (FR-EDT-32). |
| FR-RGN-26 | Blend controls: feather 0–256 px, default 48 (0 = the painted edge only); colour match default on (KQ-23). If < 1 % of the outer rect is unmasked, colour match is skipped with a notice. |
| FR-RGN-27 | Accept is one PRJ commit (R4): the baked RGBA patch (cropped to alpha > 0) as a new patch layer (scale 1, rotation 0, opacity 1, visible) with its job, candidate, feather and colour match; candidate statuses (FR-RGN-28); the job `closed`; a revision with reason `accept` and label = the first 40 chars of the typed prompt (R73). The original's hash is unchanged. Flatten outside the mask equals the pre-accept flatten. The preview goes as after a pick (FR-GEN-27). A candidate whose job's `base_layer_id` differs from the current `layers[0]` id is refused with `invalid_candidate` ("made on a different base image"), checked before the bake and again at commit; the candidate stays as it was. A job without the field (older jobs) is not checked (R97, R98). |
| FR-RGN-28 | Statuses (R10, #56; amends R9/R10): star toggles `starred` (a favourite marker). A job ends on accept, dismiss or the next submit in its project (`resolved_at` set); a `succeeded` job can be dismissed only after a failed fetch, which first makes it `failed` (FR-RGN-24, R109); its other `new` candidates → `dismissed` and **stay** in `results/` (no `trash_id`, [schema §4.7](../architecture/manifest-schema.md#47-candidate-manifest-candidates)). Only an explicit **Discard** → `discarded`, file to the **trash**: X on the selected picker candidate, Delete on a focused one (R67), Discard in PRJ's Results list, or **Discard the rest** in the picker after an accept (`rgn_job_discard_rest`: all but the accepted and starred ones, one commit, one trash item, R65). An accepted candidate can't be discarded (R67); an explicit Discard of a starred one clears its star. The job's region and mask PNGs go to the trash only once it is resolved and every candidate is discarded; invalid candidates count as discarded, and a job with no candidates trashes them on resolve (R66). A trashed result leaves `results/` for `.pforge/trash/`, and an iteration folder left empty is removed; star or restore puts the file back as `dismissed`, without inputs already trashed (R66, FR-PRJ-31, OQ-RGN-16). |
| FR-RGN-29 | Re-tune (#40) re-bakes from the untouched candidate into a **new** layer id and file, replacing the layer in the stack, plus a revision with reason `retune` (R3). The old file stays referenced by its revision. |
| FR-RGN-30 | Accept and re-tune each push one entry onto EDT's undo stack (FR-EDT-23): undo = `project_restore_revision(parent)` (reason `restore`), redo = restore the later revision (R3). Region-edit candidate and job records are unchanged; generate candidates' statuses follow the restored base (FR-GEN-29, R97). The restore brings back the region-edit draft but keeps `draft.generate` (R98). Undo never deletes a file. |
| FR-RGN-36 | **Re-pick** (#41, R32): when the project's most recent job is `closed` with an accept and the current layer stack holds no layer from it (e.g. after undo of that accept), the picker shows its candidates again. Accepting one works as FR-RGN-27 (new layer, `accept` revision, the same base check, R97); a trashed candidate file is restored from the trash in the same commit. The job stays `closed` and earlier `accepted` candidates keep their status. Not available once a newer job exists or after the trash purge (`repick_unavailable`). No provider call, no spend. |
| FR-RGN-31 | Every capability here is a `pf-core` command (§9) that works without the UI, with inputs validated at the boundary. A failed command leaves the asset project unchanged. |
| FR-RGN-32 | No visible seam: with the fake case `offset(12)` on the seam fixture, after the bake the max step of the column-mean luma profile, smoothed by a 3-px moving average, within ±16 px of **each** mask edge is ≤ 0.5 levels/px, and the residual offset ≤ 0.1 levels (R47, R68; ADR 0004 measured 0.28 and 0.03; a hard edge reads ≈ 6/px). |
| FR-RGN-33 | Rules (#37): on every control change the panel calls `rgn_controls_evaluate`, which runs PRV's pure `Capabilities::evaluate` (FR-PRV-30). Hidden controls are neither shown nor sent; a value outside the effective allowed set resets to the default with a notice; required controls are marked and submit is disabled, naming them. Estimate and submit re-evaluate at the boundary: `invalid_control(name, reason)`. |
| FR-RGN-34 | Sent values = visible controls that are required or changed by the user; untouched optional controls are omitted so the provider applies its default. The job records the sent values and the capability snapshot (KQ-17). |
| FR-RGN-35 | The job runner owns the poll loop (R14): PRV `status` + `poll_delay`, a commit per transition, until the job is `fetched` or terminal, also after its project is closed while the app runs. Quitting the app stops it; FR-RGN-22 resumes it. |
| FR-RGN-37 | Conflict or lock during a job (R12, #39): candidate bytes and job updates go to PRJ's pending-write spool and are replayed after resolution; polling continues. User writes fail with `conflict` / `locked` and work again once resolved. |
| FR-RGN-38 | Read-only project (R12): view, region and mask painting work; no estimates are requested; submit is disabled with the reason; accept, star, discard, dismiss and re-tune fail fast with `read_only`. (Was a second FR-RGN-36; renumbered to remove the duplicate.) |
| FR-RGN-39 | (#44) **Iteration** = a job that returned candidates; it gets one folder `results/NNN <slug>/` when its candidates are stored. `NNN` = 1 + the highest iteration number in the project, three digits (more when needed). `<slug>` = the typed prompt (R73) lower-cased, every run of characters other than letters and digits turned into one space, trimmed, cut at a word boundary to ≤ 32 chars, then FR-PRJ-44 rules; empty → `edit`. A taken folder name (e.g. after a sync conflict) gets ` (2)`. Failed, canceled and lost jobs get no number and no folder. |
| FR-RGN-40 | (#44, #45) The **iteration tracker** (bottom strip) lists the project's iterations newest first, plus the active job before it has candidates: `NNN`, slug, state, kept / returned count, cost, and a ✓ on the one with the accepted patch in the current stack. Selecting an iteration shows its non-trashed candidates in EDT's picker; the newest is selected by default. Older iterations allow compare, star and discard; accept follows FR-RGN-36 (`repick_unavailable` otherwise, OQ-RGN-15). Rows carry `operation` and `output`. **Generate iterations** ([new-asset-generation](new-asset-generation.md) FR-GEN-25/30, OQ-GEN-08) get the `new image` badge and are exempt: the picker previews and picks them through `gen_candidate_preview` / `gen_candidate_pick` from any iteration; `rgn_candidate_preview` / `_accept` refuse them with `wrong_operation`. Every final generate iteration offers Retry (R84); region edit rows keep newest-only (R62). |
| FR-RGN-41 | (#51) The draft carries REF's `references` (schema §4.5); estimate and submit take it and call REF's `prepare_for_send` inside `prepare_job`, after the controls check. Its errors (`reference_unavailable`, `references_required`, `too_many_references`) fail the command with no provider call. The prepared images go into `JobRequest.references` (FR-PRV-33). |
| FR-RGN-42 | (#51) Amends FR-RGN-12/13: the estimate id also hashes the ordered `(slot, sent hash)` list of every slot whose control is `cost_affecting` (FR-REF-24). A change in such a slot re-estimates after 500 ms; changes in other slots don't. |
| FR-RGN-43 | (#51) The job record's `references[]` (FR-REF-25) is written in the same `record_job` commit as the `requested` state, before the provider `submit` (amends FR-RGN-17). It never changes afterwards. A job with no references records `[]`. |
| FR-RGN-44 | (#51) `rgn_job_retry_draft` also restores the job's references per FR-REF-26 (packs, ticks, roles, `changed`/`missing` badges). |
| FR-RGN-45 | (#51) The iteration tracker chip shows `N refs` when the job sent any; its tooltip lists each file (name, "project" or the pack name, role). The confirm dialog adds "with N references". |
| FR-RGN-46 | (#61) **Discard all** on an iteration: on each tracker chip with an iteration (`rgn-tracker-discard-all`, next to Retry / Dismiss) and on an opened iteration in PRJ's Results list (`prj-results-discard-all`). `rgn_iteration_discard_all` sends every candidate of the iteration whose file is still in `results/` to the trash in **one commit** and one trash item (30 days, as a single Discard), starred ones included (their star is cleared, #57); the accepted candidate is never binned. (#64) It first asks "Discard all N results of NNN?" (`rgn-tracker-discard-all-ask` / `prj-results-discard-all-ask`, Cancel focused); Cancel bins nothing. The job's region/mask PNGs follow FR-RGN-28 (trashed once it is resolved and nothing is kept). A notice "N results in the trash for 30 days" offers **Undo** (`rgn-tracker-discard-undo` / `prj-results-discard-undo`): `rgn_iteration_discard_all_undo` brings back, in one commit, every file still in that item plus the job's inputs item if they followed, each candidate with its old status and star; one starred back out of the trash meanwhile stays as it is. The Undo works once and lives in memory (a restart drops it; Storage → Restore still works, as `dismissed`). Disabled while the iteration's job is active, when nothing is left to discard (`discardable` = 0) or read-only; the core refuses with `job_active` / `read_only`. A crash mid-commit leaves all or nothing (manifest-schema §3). |
| FR-RGN-47 | (#66, #67) **`origin` and the confirmation rule.** `rgn_job_submit` takes an optional `origin`, whose only value is `"agent"` (absent = the owner's own job), recorded once on the job ([schema §4.6](../architecture/manifest-schema.md#46-job-pforgejobsidjobjson) `origin`). With `origin: "agent"` the input's `confirmations` are ignored: only a window approval held for that estimate id (FR-RGN-48) counts. Spend rules are the owner's (D1 = A): a job that needs no confirmation under FR-RGN-15 and 16 runs without a dialog and counts in session spend with its cost on the chip (FR-RGN-14, 18); `over_spend_cap` stays a refusal. |
| FR-RGN-48 | (#66, #67) **Agent confirm.** `rgn_confirm_request{estimate_id, kind: rgn \| gen}` takes needs, cost and summary from the core's own estimate cache, never from the caller, emits `rgn:confirm-requested` (the request id and what the dialog shows) and waits up to 120 s without holding the state lock. The window shows the §7 confirm dialog titled **Agent job** with the line "Requested by an agent" (GEN's "New image · W × H" line for `gen`, FR-GEN-39), Cancel focused as #64, so Enter and Escape decline, and flashes the taskbar button; for `set_cap` it collects the cap and threshold first (FR-RGN-16). `rgn_confirm_answer{request_id, outcome}` closes it and emits `rgn:confirm-closed{request_id, outcome}`. Approve → an approval held for that estimate id, used once, only by an `origin: "agent"` submit carrying it, and void after 120 s or when the spend settings change; the approval from a `set_cap` dialog is recorded after that dialog's own spend write, so that write doesn't void it. Decline → `declined`; no answer → `timeout`, and the dialog closes. An app restart drops a pending request (it counts as declined). |
| FR-RGN-49 | (#66, #67) **One window dialog at a time.** An agent confirm that arrives while any window dialog is open queues and shows when that one closes, still inside its 120 s, which count from the request. |
| FR-RGN-50 | (#66, #67) **Agent vs the owner's work.** With `origin: "agent"`: a submit while the project has a `fetched` job without `origin: "agent"` → `job_pending{job_id}` (a submit would close it, FR-RGN-28, and the owner's accept would get `repick_unavailable`); `rgn_job_cancel` (which gains `origin`) on a job without `origin: "agent"` → `not_agent_job{job_id}`, and the job runs on. The agent's own `fetched` job doesn't block it: its next submit closes that job even while the owner compares it, and its results stay in `results/`. This is an accepted known limit (#67). |
| FR-RGN-51 | (#66, #67) **Mask shapes.** Estimate and submit take `draft.mask{shapes, invert?}` as an alternative to `draft.mask_id` (exactly one of them). Shapes are `rect{x, y, w, h}`, `ellipse{cx, cy, rx, ry}` and `polygon{points}` in image px; pf-imaging rasterises them over the inner rect (255 = editable, hard edges, clipped to the rect), and the result enters FR-RGN-03's pipeline: shapes with no area inside the inner rect → `mask_empty` before it; a mask that is empty only after the resample → FR-RGN-03's `mask_invalid(empty)`. The submit writes the mask PNG and its `masks[]` record in the job's `requested` commit and never points the draft at it, so no mask is left unreferenced (FR-PRJ-19, R7). A malformed shape → `invalid_input(draft.mask)`. |
| FR-RGN-52 | (#66, #67) **`agent` badge.** `rgn_iterations_list` rows gain `origin`. A chip whose job has `origin: "agent"` shows an `agent` badge (`rgn-tracker-agent-badge`). A new agent job selects itself like any new job (FR-RGN-40). |
| FR-RGN-53 | (#67, D2 = A+) **The agent's request, read-only.** Rows of `origin: "agent"` jobs gain `request{final_prompt, model_id, controls}` from the job record (null on owner jobs). The chip's tooltip shows "Final prompt (as sent)", the model and the sent controls, read-only (`rgn-tracker-agent-prompt`); PRJ's Results list shows the same (FR-PRJ-65). Nothing of it reaches the panel or the draft; Retry takes it over (FR-RGN-21). |
| FR-RGN-54 | (#66, #67) **Optional `project_id`** on `rgn_iterations_list`, `rgn_job_cancel`, `rgn_candidate_star`, `rgn_candidate_discard` and `rgn_candidate_accept`. Absent = today's behaviour. When given, it is checked inside the command under its own lock: another id → `unknown_id(field: project_id)`, no open project → `no_project`; `rgn_job_cancel` then finds only that project's jobs (today it also finds runner jobs of projects that aren't open). |

## 7. UI/UX notes
- Slots per [ui-guidelines](../architecture/ui-guidelines.md). **Generate** section of the right panel (`app/src/features/region-edit/`), top to bottom: Region (size, margin slider, fit label) · Model (picker, capability controls per Appendix A, capability warnings) · References (REF's block, imported from its `index.ts`, R44; hidden when the model has no slots) · Prompt: PRM's **prompt block** (imported from its `index.ts`, #60: typed prompt, helpers row, "Final prompt (as sent)", Chat), with RGN's "Blend with surroundings" toggle as a host row inside it (FR-RGN-09) · Cost (estimate, session spend / cap, balance or "unknown", OQ-PRV-09) · Submit · blend controls (while a candidate is selected).
- **Iteration tracker** (bottom strip, FR-RGN-40): one chip per iteration; the active job's chip is the job strip (state, progress, elapsed, cost, Cancel / Retry / Dismiss, and Fetch again with the error while a fetch fails, FR-RGN-24); every chip with an iteration also has Discard all (FR-RGN-46). Under it, EDT's picker shows the selected iteration's candidates, wired to `onSelect` (preview), `onAccept`, `onStar`, `onDiscard`, `onDiscardRest` (R19, R65). The job state also gets a status bar segment.
- **Confirm dialog:** estimate, spend after this job, cap, threshold or unknown-cost warning (no trash notice: the next submit trashes no candidate, #56). Enter never confirms an over-threshold job. For an agent job it is titled **Agent job**, with "Requested by an agent" and Cancel focused (FR-RGN-48, `rgn-confirm-agent`).
- **States:** *empty* "Drag a box to start a region edit" · *empty mask* "Paint a mask inside the region to choose what changes.", Generate disabled (R72) · *loading* spinner, submit disabled · *job running* strip active, submit disabled, view usable · *error* inline message + hint + Retry; a failed background decode of the original (`project:original-failed`, R104) shows its readable error under Submit · *offline* models stale, no estimate, submit disabled · *provider unavailable* (`auth`) "Set up provider" opens PRV's credential screen · *read-only* FR-RGN-38.
- **Settings section** (registered via `shared/settings.ts`, R73): the blend instruction text with Save and Reset to default, and the result for the open project.
- Test ids: `rgn-panel-{margin,model,estimate,estimate-retry,submit,warning,mask-hint,count-single,blend-instruction}`; the prompt and final prompt are PRM's `prm-block-{prompt,final,final-prompt,…}` (R81, replacing `rgn-panel-prompt` / `rgn-panel-final-prompt`); `rgn-settings-blend-{text,save,reset,result}`, `rgn-control-input` (+ `data-record-id` = input name), `rgn-confirm-{ok,cap}`, `rgn-job-{cancel,retry,dismiss,fetch-again,fetch-error}`, `rgn-tracker-discard-all` (+ `data-record-id` = job id), `rgn-tracker-discard-undo`, `rgn-blend-{feather,colour}`, `rgn-tracker-item` (+ `data-record-id` = job id), `rgn-tracker-agent-badge`, `rgn-tracker-agent-prompt`, `rgn-confirm-agent` (#66, #67). Candidate buttons are EDT's `edt-picker-*` (R19).

## 8. Data and file effects
PRJ owns storage, names and the atomic commit; fields are defined once in [manifest-schema](../architecture/manifest-schema.md). RGN needs:
- **Job** (R2): `.pforge/jobs/<id>/job.json` + `region.png` + `mask.png` as sent. The job file is authoritative. RGN needs `iteration{n, dir}` (FR-RGN-39), `fit`, `region{inner,outer,margin}`, `base_layer_id` (`layers[0]`'s id at submit, optional, add-only, R98), the draft mask id, final prompt as sent, `typed_prompt` and `blend_instruction` (#55), `prompt_helpers[]` (FR-PRM-09, #60), sent control values, `references[]` (FR-RGN-43), `origin` (FR-RGN-47, optional, add-only, #66), `seed{requested, returned}`, capability snapshot, estimate, actual cost, state with timestamps, `resolved_at`, error, and PRV's opaque `provider{}` (it holds the job handle; no top-level handle field, OQ-PRV-22). Recoverable: yes, the source of truth. A shape mask (FR-RGN-51) is written as a `.pforge/masks/` PNG with its `masks[]` record in the job's `requested` commit, referenced by the job, never by the draft.
- **Candidate** (R10): `results/NNN <slug>/NN.<ext sniffed>` (`NN` = index + 1), untouched, visible in Explorer; `index`, `provider_meta`, status, `starred`. Kept unless discarded (#56); a discarded one is trashed (FR-RGN-28) and purged after 30 days (#18).
- **Patch layer:** write-once RGBA PNG plus its placement (ADR 0003), source job + candidate, feather and colour match (with the fitted gain/offset). Re-bakeable from the candidate.
- **Revision:** reasons `accept`, `retune`, `restore` (R24), optional `label`. Display labels `r<seq>`.
- **Settings:** `spend{cap, threshold}` and `region_edit{blend_instruction?}` (absent = the default text, #55) in `<data-dir>/settings.json` (PRJ, R8), per machine. The draft's `blend_instruction` toggle is per project (absent = on). **Memory only:** session spend, previews (transient keys), the job runner; reset per session. The model cache is PRV's.

## 9. Commands and events
| Command | Input → result | Errors (plus `read_only`, `locked`, `conflict` on every write) |
|---|---|---|
| `rgn_region_fit` | project, inner, margin, model → `{inner, outer, margin, sent_w, sent_h, scale}` | `region_too_small`, `out_of_bounds`, `region_too_large`, `unknown_model` |
| `rgn_controls_evaluate` | model id, control values → per control `{visible, allowed, required, error?}` | `unknown_model` |
| `rgn_job_estimate` | draft `{region, mask_id \| mask{shapes, invert?} (FR-RGN-51), model_id, final_prompt, controls, seed, references, blend_instruction, prompt_helpers}` (`final_prompt` = the typed prompt) → `{estimate_id, cost\|unknown, spend, cap, needs[threshold\|unknown_cost\|set_cap], final_prompt}` (`final_prompt` as sent, R127) | `mask_invalid`, `mask_empty`, `invalid_input(draft.mask)` (FR-RGN-51), `invalid_control`, `input_too_large`, `original_unavailable`, `reference_unavailable`, `references_required`, `too_many_references` (REF), every normalised PRV error |
| `rgn_job_submit` | draft, estimate_id, confirmations, `origin?` (FR-RGN-47) → job id | `estimate_stale`, `over_spend_cap`, `confirmation_missing`, `job_active`, `job_pending` (FR-RGN-50), the estimate's errors |
| `rgn_job_cancel` | job id, `project_id?`, `origin?` → `canceled\|not_cancellable` | `not_found`, `offline`, `not_agent_job` (FR-RGN-50), `no_project` / `unknown_id(project_id)` (FR-RGN-54) |
| `rgn_confirm_request` / `rgn_confirm_answer` | `{estimate_id, kind: rgn\|gen}` → `approved\|declined\|timeout` / `{request_id, outcome}` → ok (FR-RGN-48) | `unknown_id(estimate_id)`, `timeout` |
| `rgn_job_fetch_again` | job id → `{job_id}`: a `succeeded` job fetches its candidates now (FR-RGN-24). Never submits (R102, R106) | `not_found`, `invalid_input` (the job isn't `succeeded`), `conflict` (the spool holds entries) |
| `rgn_job_retry_draft` | job id → a pre-filled draft, its `prompt_helpers` = the job's helper ids, plus `prompt_retry{since, changed[], missing[]}` when there is something to badge (FR-PRM-10) | `not_found`, `source_missing` |
| `rgn_job_dismiss` | job id → `{trashed}` (0 for new data, R67). A `succeeded` job after a failed fetch → `failed` with `fetch_failed` first (R109) | `job_active`, `not_found`, `conflict` (that `succeeded` job while the spool holds entries) |
| `rgn_job_discard_rest` | job id → `{trashed}`: discards all but the accepted and starred candidates, one commit (#56, R65) | `job_active`, `not_found` |
| `rgn_iteration_discard_all` | job id → `{trashed, undo_id}`: discards every candidate still in `results/` but the accepted one, starred included, one commit (FR-RGN-46). `undo_id` (the trash item) is `null` when there was nothing to discard (no commit) | `job_active`, `unknown_id`, `read_only` |
| `rgn_iteration_discard_all_undo` | undo id → `{restored}`: that Discard all's candidates back with their status and star, plus the job's inputs item, one commit (FR-RGN-46) | `unknown_id` (already undone, restored or purged from Storage, or a restart), `conflict` (a file exists again at its old path), `read_only` |
| `rgn_candidate_preview` | job, candidate, blend → `{key, rect}` | `invalid_candidate`, `original_unavailable` |
| `rgn_candidate_accept` | job, candidate, blend → `{layer_id, revision_id}` (also a re-pick, FR-RGN-36) | `invalid_candidate` (incl. "made on a different base image", R97), `original_unavailable`, `repick_unavailable` |
| `rgn_candidate_star` / `_discard` | job, candidate, flag → ok | `not_found`, `invalid_input` (discard of the accepted candidate, R67) |
| `rgn_patch_retune` | layer id, blend → `{layer_id, revision_id}` | `source_missing`, `original_unavailable` |
| `rgn_iterations_list` | — → `[{job_id, n, dir, slug, state, kept, returned, discardable, cost, accepted_in_stack, references, reference_files, operation, output, handle_kept, error}]` newest first. `references` is the chip's count and `reference_files` its tooltip (FR-RGN-45). `operation` is `edit_masked` or `generate`, and `output` is a generate job's sent size, else `null` (FR-GEN-25). `handle_kept` is true when the provider handle is saved, so a `lost` job may still finish at the provider. `error` is the job's `{code, hint}` or `null`, the strip's hint after a reopen (R108). `discardable` counts what Discard all would bin (FR-RGN-46). Input `project_id?` (FR-RGN-54); rows gain `origin` and `request` (FR-RGN-52, 53) | `no_project`, `unknown_id(project_id)` |
| `rgn_spend_get` / `_set` | — / `{cap, threshold}` → `{spend, cap, threshold}` | `invalid_value` |
| `rgn_blend_instruction_get` / `_set` | — / `{text}` (≤ 2000 chars; `null` = default) → `{text, default_text, is_default, for_project}` (#55) | `invalid_input`, PRJ settings errors |

- **Uses:** `provider_list_models`, `provider_get_capabilities` (PRV); PRJ store calls `read_project`, `decoded_original`, `record_job`, `update_job`, `add_candidates`, `set_star`, `discard_candidate`, `discard_rest`, `discard_all` / `undo_discard_all` (FR-RGN-46), `accept_candidate`, `resolve_job`, `replace_patch_layer`, `settings_get/put`; PRJ commands `project_prefetch_original` (R11) and `project_restore_revision` (undo); EDT's `register_transient_image` (FR-EDT-31). Resume is a job-runner call made by `project_open`, not a command.
- **Chat context** (#60): RGN implements PRM's `ChatContextSource` for the Region edit tab (FR-PRM-24/41). Until PRM slice 5 it is a text-only stub with no `rgn:overlay` image (R81).
- **Events:** `rgn:job-state {job_id, state, progress, cost, error?}` · `rgn:candidate-ready {job_id, candidate_id, status}` · `rgn:spend {spend, cap}` · `rgn:blend-instruction` (the `_get` output, after a set) · `rgn:confirm-requested`, `rgn:confirm-closed{request_id, outcome}` (FR-RGN-48).
- **Amended (#66, #67):** `rgn_candidate_star` / `_discard` and `rgn_candidate_accept` take `project_id?` (FR-RGN-54).

## 10. Provider interaction
- **Operations** (ADR 0001): `estimate`, `submit` (`edit_masked`), `status`, `cancel`, `fetch_candidates`, `balance`. PRV uploads inside estimate/submit, once per content hash per session (R15). RGN never sees Scenario fields.
- **Mask:** RGN sends the canonical mask (255 = edit). PRV converts to the model's **mask convention** and applies the overlay row's `soft: pass-through | threshold(128)`; alpha-convention masks carry the source RGB (R1).
- **Capabilities used** (PRV Appendix C): `mask`, `input_px`, `max_bytes`, `seed`, `prompt_required`, `controls[]`, `rules[]` via `evaluate`, `warnings[]` (#37), `slots[]` (through REF, FR-PRV-31).
- **Retries:** PRV retries idempotent calls only. RGN runs the poll loop (FR-RGN-35) and the fetch backoff (FR-RGN-24). Submit is never retried. Expired candidate URLs are re-resolved by PRV. RGN asks `pf_provider::has_job_handle` whether a job has a handle; it never reads `provider{}` fields (FR-PRV-26, R106).

## 11. Edge cases
| Case | Behaviour |
|---|---|
| Crash mid-save | Accept is one commit: old or new state. The layer PNG is written first; an orphan goes to the trash on open (FR-PRJ-20). A crash before the handle is saved → `lost` + possible-charge notice (FR-RGN-22). |
| Project or app closed mid-job | Polling continues while the app runs (FR-RGN-35); after an app restart it resumes on project open. |
| Sync conflict / locked / read-only | FR-RGN-37, FR-RGN-38. Paid candidates are spooled, never dropped. |
| Offline / provider error / timeout | §7 *offline*; mid-job FR-RGN-23. Errors show the normalised error + hint and offer Retry. An unconfirmed submit → `lost` (FR-RGN-23). A fetch error keeps the job `succeeded` with Fetch again (FR-RGN-24). |
| Capabilities changed since the draft | Re-read on model pick; the snapshot is taken at submit; invalid remembered values reset (FR-RGN-11). |
| Large image, image edge, odd candidate | 16k uses the decoded original, outer rect ≤ 4096². At an edge the margin is clamped and colour match fits on the context that exists. Corrupt or odd-sized candidates: FR-RGN-24. |
| Undo across the boundary | FR-RGN-30. A job keeps its own mask copy, so mask undo doesn't change it. |

## 12. Performance budget
- Typical (≤ 23.5 MP map, 1–2k region) / worst (16k map, 4096² outer): fit + extraction ≤ 50 ms / ≤ 200 ms · encode region + mask ≤ 300 ms / ≤ 1.5 s · bake a preview ≤ 150 ms / ≤ 1 s · accept (bake + commit + revision) ≤ 1 s / ≤ 3 s.
- Extra memory during a job, beyond PRJ's decoded original: ≤ 64 MiB typical, ≤ 400 MiB worst.
- Mask to accept: ≤ 8 clicks plus typing the prompt (the 5-minute goal).

## 13. Test plan
- **Rust unit** (`fr_rgn_NN_*`): clamping and caps (01, 02); mask pad → resample → validate (03); fit with `input_px` (05); byte pre-check (06); required rules and boundary checks (33, 34); estimate hash (13); spend with cap, threshold, unknown and `lost` (14–16); every transition in Appendix B (17, 22, 23, 35), incl. the `→ lost` edges and the guarded revive; fetch errors, backoff and `rgn_job_fetch_again` (24); statuses, kept-by-default results, Discard / Discard the rest, input retention only when all are discarded, pre-#56 trashed data, trashed results leaving `results/` (28); Discard all and its Undo: one commit, starred included and restored, accepted skipped, inputs trashed and restored, crash mid-commit, read-only, `job_active` (46); final prompt compose (typed + helpers + blend instruction, the lone-typed byte-for-byte rule) and its record, incl. `prompt_helpers[]` (09, FR-PRM-06/09); iteration numbering, slug and folder collisions (39); seam metric (32).
- **Vitest** (`FR-RGN-NN …`): the panel renders exactly `fixtures/rgn/capabilities-all-types.json` (every type, `hidden`/`allowed`/`required` rules, a warning) (07, 08, 33); debounced estimate only on cost-affecting changes (12); confirm-dialog logic; fit label; mask hint and single-output note (03, R72); Settings section (09).
- **Integration** (pf-core + **fake provider**, cases per R17): full loop to an accepted revision; reopen pixel-identical; original hash unchanged (27); resume after recreating the core context mid-`running` (22); `canceled`, `not_cancellable`, `failure`, `insufficient_balance`, `estimate_unknown`, `offline` → reconnect, `slow(n)`, `bad_candidate`, `aspect_mismatch(2)`; prompt received = typed + ticked helpers + blend instruction, and = typed (+ helpers) with the toggle off (09); Retry restores the helper ticks with `changed`/`missing` (21, FR-PRM-10); undo/redo of accept and re-tune (30); undo accept → re-pick another candidate, incl. one from the trash, no provider call (36); spool replay after a conflict (37); `read_only` (38); a kill between candidate files and the manifest, then re-fetch into the same folder (39); references: the fake received the prepared hashes, `references[]` on the job, the estimate id with a cost-affecting slot, retry with a changed file (41–44). (#66) `origin: "agent"` with confirmations in the input still needs a held approval; approval single use, void after 120 s or a spend-settings change, kept after the `set_cap` dialog's own write; `_answer` while a request waits (no lock held) (47, 48); `job_pending`, `not_agent_job`, and the agent's own fetched job closed by its next submit (50); shape masks: rasteriser goldens, `mask_empty`, the mask in the `requested` commit and never in the draft (51); `project_id` mismatch (54). Vitest: tracker ordering, selection and the ✓ marker (40); Discard all with Undo in the tracker and in PRJ's Results (46); the Agent job dialog on `rgn:confirm-requested`, queued behind an open dialog (48, 49); the `agent` badge and the read-only request tooltip, the draft unchanged (52, 53). **Thin e2e** (Playwright, mocked commands, KQ-33): region → controls → prompt → estimate → confirm → progress → pick → accept; over-cap dialog; cancel; picker discard keys and Discard the rest (28).
- **Fixtures** (generated, KQ-22): a synthetic "rooms" battlemap 4200×5600 (16384² for perf, not committed), the seam fixture (texture noise; fake `offset(12)`), a fixture mask, the capabilities fixture above. No recordings: those are Scenario replay only (R17).
- **Walkthrough** (dev build, fake provider, `PF_DATA_DIR=.pf-dev/data`, `PF_LIBRARY_DIR=.pf-dev/library`):

| # | Step | Expected |
|---|---|---|
| 1 | Create a Maps project from the rooms fixture, open it, press `R`, drag a box around a room | Size, margin, "sent unresampled" |
| 2 | Before painting, check Generate; paint the floor, type a prompt, pick each fake model in turn | Disabled with the mask hint (R72); then controls match each fake model's capabilities, warnings shown; estimate in CU; "Final prompt (as sent)" = prompt + ticked helpers + blend instruction (#55, #60) |
| 3 | Set the cap below the estimate, submit | Over-cap dialog; raise the cap, confirm |
| 4 | Quit mid-`running`, reopen | The job resumes and finishes; candidates appear |
| 5 | Before/after, star #2, feather 96, accept #1 | Patch in place, FR-RGN-32 metric (R68) passes on both edges; #2 starred; `results/001 <slug>/` holds every candidate, nothing in `.pforge/trash/` (#56); tracker shows `001` ✓; revision `r1` |
| 5b | Discard the rest | Every candidate but `01` and starred `02` → `.pforge/trash/` as one item; job inputs kept (R65, R66) |
| 5c | Discard all on `001`, then Undo in the notice | `02` and the rest → `.pforge/trash/` as one item, `01` stays; Undo puts them back in `results/001 <slug>/`, `02` starred again (FR-RGN-46) |
| 6 | Undo, redo, re-tune feather to 32, close, reopen | `r2` restore, `r3` restore, `r4` retune; layer and blend values intact |
| 6b | Undo the re-tune and the accept, pick #2, accept | `r5`, `r6` restores; no new estimate or spend; patch from #2; revision `r7` |
| 7 | Retry with a new prompt | Pre-filled panel; a new estimate is required |
| 8 | Submit it, then select `001` in the tracker | `002 <new slug>/` appears; `001`'s kept candidates show; Accept on them → `repick_unavailable` |

## 14. Build split
| # | Slice | Shared files (AGENTS §9) | Depends on |
|---|---|---|---|
| 1 | Region fit, mask pipeline, extraction | command registry (append) | skeleton, PRJ decoded original, EXP slice 1 |
| 2 | Capability rules, estimate, spend guard | command registry (append), settings `spend` (via PRJ) | PRV fake + capabilities |
| 3 | Job runner: submit, poll, cancel, resume, retry draft, spool | command registry (append), job fields (add only, via PRJ) | 2, PRJ store API |
| 4 | Candidate fetch into iteration folders, preview bake, blend | candidate fields (add only) | 3, pf-imaging blend, EDT transient keys |
| 5 | Accept, statuses, dismiss, re-tune, undo entries | patch layer fields (add only) | 4, PRJ revisions + trash |
| 6 | Generate section with Appendix A controls, iteration tracker with job strip, confirm dialog (mocked commands, parallel to 2–5) | UI feature registry (append) | EDT region tool, mask hand-off, picker |
| 7 | (#51) References in draft, estimate, submit, job record, retry, tracker (FR-RGN-41–45); built as REF slice 6 | job + draft fields (add only) | 3, REF slices 4–5 |
| 8 | (#66) FR-RGN-47–54: core and the Agent job dialog in [MCP](mcp-endpoint.md) slice 2 (the shape rasteriser in pf-imaging with MCP slice 4), badge and tooltip in MCP slice 5 | command registry (append), job field `origin` (add only) | MCP slice 1 |

## 15. Open questions
None open. Answered ones are in [Appendix C](#appendix-c-closed-open-questions).

## Appendix A: capability-driven controls
Rendered from PRV's generic `controls[]` (FR-PRV-10, PRV Appendix C). Each control carries PRV's `role` (R28); RGN binds the source, mask and prompt by role, never by input name.

| Control type (`role`) | UI control | Notes |
|---|---|---|
| `image` (`source`), `mask` (`mask`) | none | filled with the region and mask PNGs; never shown |
| `string` (`prompt`) | Prompt textarea | FR-RGN-09 |
| `seed` (`seed`) | Random / pinned number | FR-RGN-10 |
| `int` / `float` with min and max | slider + number field | step snapping |
| `int` / `float` missing a bound | number field | the known bound enforced |
| `enum` | select | the effective allowed values from `evaluate` |
| `bool` | toggle | — |
| `string` (`other`) | single-line text field | sent as typed |
| extra image (`slots[]`, `reference`) | REF's References block | filled from project references and packs (#51, FR-RGN-41); `min` enforced by REF |
| unknown type | none (PRV omits it) | named in the panel warning |

Numeric rows also cover `candidate_count`. A model with no `candidate_count` control gets 1 result per job on estimate and submit, shown as "1 result per job (this model)" (`rgn-panel-count-single`); a count sent anyway → `invalid_control(name, unknown_control)`, never several jobs (R72). Defaults prefill every control. `rules[]` act through `evaluate` (FR-RGN-33): `hidden` hides and drops a control, `allowed` narrows its choices, `required` marks it. Changing a `cost_affecting` control re-estimates (FR-RGN-12).

## Appendix B: job states
Terminal: `failed`, `canceled`, `lost`, `closed` (R2); the one way out of `lost` is the guarded revive (FR-RGN-23, R106). A fetch error keeps a job `succeeded` (FR-RGN-24); only `unreadable_candidates`, or the user's Dismiss after a failed fetch (`fetch_failed`, R109), makes it `failed`. `fetched` waits for accept or dismiss; the next submit dismisses it. A re-pick (FR-RGN-36) keeps a job `closed`; it is not a transition. Dismissing a terminal job only sets `resolved_at` (FR-RGN-28). Every transition is committed.

```mermaid
stateDiagram-v2
  [*] --> requested: record committed
  requested --> submitted: handle committed
  requested --> failed: submit error
  requested --> lost: unconfirmed submit, or not in flight and older than LOST_AFTER
  submitted --> queued
  submitted --> running
  queued --> running
  running --> succeeded
  submitted --> unknown: offline
  queued --> unknown: offline
  running --> unknown: offline
  unknown --> queued: reconnect
  unknown --> running: reconnect
  unknown --> succeeded: reconnect
  submitted --> failed
  queued --> failed
  running --> failed
  unknown --> failed: reconnect
  submitted --> canceled
  queued --> canceled
  running --> canceled
  unknown --> canceled: reconnect
  submitted --> lost: 10 poll errors
  queued --> lost: 10 poll errors
  running --> lost: 10 poll errors
  unknown --> lost: 10 poll errors
  lost --> submitted: handle returned, guarded revive
  succeeded --> fetched: candidates stored
  succeeded --> failed: unreadable_candidates
  succeeded --> failed: user Dismiss after a failed fetch (R109)
  fetched --> closed: accept / dismiss / next submit
  failed --> [*]
  canceled --> [*]
  lost --> [*]
  closed --> [*]
```

## Appendix C: closed open questions
| ID | Question | Answer |
|---|---|---|
| OQ-RGN-01 | How is a region created? | ✅ Drag a box first, with EDT's region tool (R18) |
| OQ-RGN-02 | Region source pixels | ✅ `compose_rect` of the current layers (#40) |
| OQ-RGN-03 | Default context margin | ✅ 128 px, 0–512 (#40) |
| OQ-RGN-04 | Spend defaults | ✅ None; ask on first submit (#40) |
| OQ-RGN-05 | Where spend settings live | ✅ PRJ's `settings.json`, section `spend` (R8) |
| OQ-RGN-06 | Concurrent jobs | ✅ One active job per asset project (#40) |
| OQ-RGN-07 | Candidate aspect differs | ✅ Resize, warn above 1 % (#40) |
| OQ-RGN-08 | Re-tune after accept | ✅ Yes, new layer + `retune` revision (#40, R3) |
| OQ-RGN-09 | Store job inputs | ✅ Yes, `jobs/<id>/`, trashed per R9 (#40, R2) |
| OQ-RGN-10 | Crash before the handle is saved | ✅ `lost` + possible-charge notice (#40) |
| OQ-RGN-11 | Input constraints beyond max px | ✅ PRV exposes `input_px`; RGN fits to it (R20) |
| OQ-RGN-12 | Glossary terms | ✅ Added (R27) |
| OQ-RGN-15 | Accept from an older iteration | ✅ A, no: compare, star and discard only (#49, R32) |
| OQ-RGN-16 | Does a trashed result leave `results/`? | ✅ A, yes: it moves to `.pforge/trash/` (#49) |
| OQ-RGN-13 | Accept another candidate after undoing an accept | ✅ B as a re-pick that keeps `closed` terminal (#41, R32, FR-RGN-36) |
| OQ-RGN-14 | Which control is the source, mask, prompt or candidate count | ✅ PRV's `role` field; RGN binds by role (R28) |
