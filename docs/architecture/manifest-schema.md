# Manifest schema

> Owner: [asset-project](../specs/asset-project.md) (PRJ). Status: **in review** with that spec.
> Single source of truth for every field PRJ stores. Other specs say what they **need**; the shapes live here (R2, R26).
> Shared-file rule (AGENTS §9): **add fields only.** Never rename or drop a field once real projects exist; add a new one and migrate on load.
> #44 redefined v1 in place (project-as-folder). No real projects existed, so there is no migration code.

## 1. Conventions

- **IDs:** ULIDs from the ID seam. **Times:** UTC RFC 3339 with ms, from the clock seam. **Hashes:** `sha256:<hex>` (#38).
- **Rects:** `{x, y, w, h}`, integer image px. **Region** = the inner rect; outer rect = region + **context margin** (R1).
- **Paths:** relative to the project folder, `/` separators (e.g. `working/crypt.png`, `.pforge/layers/<id>.png`). Never absolute, never credentials (FR-PRJ-12). `<data-dir>` files are the only exception (per machine, never synced).
- **JSON:** UTF-8, LF, pretty-printed (2 spaces), fields in the declared order below; unknown fields are kept and written after the known ones (FR-PRJ-27).
- Every mutable file (`project.json`, `job.json`, `settings.json`, `thumb.jpg`) is written temp → flush → rename. Write-once files are never rewritten.

## 2. Files

```
<library-root>/                          synced (#5, #13)
  Maps/  Tokens/  Items/                 sections (#44); kind map | token | item
  Maps/Crypt/                            project folder; folder name = project name (FR-PRJ-44)
    project.json                         the manifest: mutable, current state + indexes (commit point)
    working/crypt.png                    the original, copied in: never written (FR-PRJ-15); absent in a project made by Generate new
    working/001 crypt 02.png             a picked generate candidate (base image): write-once (FR-GEN-27)
    references/  structure/  parts/      user-owned: listed, never moved or deleted (FR-PRJ-47)
    results/001 kitchen/01.png           candidates: write-once, untouched, ext sniffed; one folder per iteration (§4.7)
    exports/Crypt_70px.png               EXP output (export spec)
    .pforge/                             hidden (dot name, plus the hidden attribute on Windows)
      revisions/<rev-id>.json            write-once
      layers/<layer-id>.png              write-once, baked patch RGBA8, cropped to alpha > 0
      masks/<mask-id>.png                write-once, 8-bit grey, 255 = editable, inner-rect size
      jobs/<job-id>/job.json             mutable: job state + provider data (authoritative)
      jobs/<job-id>/region.png           write-once, outer rect as sent (after fit)
      jobs/<job-id>/mask.png             write-once, padded + resampled, before polarity conversion
      trash/<item-id>/<project path>     trashed files, 30-day purge
      chat/<thread-id>.json              mutable: the prompt chat thread (§4.14, PRM)
      chat/brief.json                    mutable: the project brief (§4.14, PRM, #77)
      thumb.jpg                          home-grid thumbnail, ≤ 512 px, rebuildable (FR-PRJ-50)
      project.v<N>.json                  pre-migration copy (§6)
      broken/project.<stamp>.json        a broken manifest's bytes, copied before any rebuild (R102)
  Maps/.Crypt.pf-tmp-<ulid>/             a project being created (FR-PRJ-09)
  References/                            reference packs (#51); not a section (FR-PRJ-51)
    Swords/                              a pack; folder name = pack name (FR-REF-02)
      pack.json                          mutable: pack id, notes, roles (§4.12)
      longsword.png                      pack images, user files, top level only
      .pforge/thumb.jpg                  pack thumbnail, rebuildable (FR-REF-13)
    .pforge/trash/<item-id>/             References trash: item.json + files, 30-day purge (§4.13)
    .Swords.pf-tmp-<ulid>/               a pack being created (FR-REF-07)
  .pforge/trash/<item-id>/               library trash: item.json + a deleted project folder, 30-day purge (§4.15)
<data-dir>/                              local, per machine, never synced (#19)
  settings.json                          §5
  cache/tiles/…                          tile pyramids; key, cap, eviction owned by EDT (R5)
  cache/provider/…                       model list + capabilities, owned by PRV
  pending/<project-id>/…                 write spool (§4.9, R12)
  pending/<project-id>/quarantine/      spool entries that can't replay, with their bytes (R105)
```

**Lose it?** Caches rebuild. `settings.json` is per-machine config (re-pick roots, re-enter spend cap). `pending/` holds not-yet-committed candidate bytes and job updates: losing it before replay loses those only.

## 3. Write rules

| Change | Order (each file temp → rename) | Commit point | Rolled forward on open |
|---|---|---|---|
| Project created | in `.<name>.pf-tmp-<ulid>/`: original copy, folders, `r0`, `project.json`; then rename the folder | folder rename | temp folder removed (FR-PRJ-09) |
| Any manifest change | new write-once files → `project.json` | manifest rename | trash moves (§4.8) |
| Mask submitted (`put_mask`) | mask PNG → manifest (mask record + `draft.mask_id`, one commit) | manifest rename | — |
| Job created (`record_job`) | `region.png`, `mask.png` → `job.json` (`requested`) → manifest | `job.json` rename (the job exists); manifest adds the index row | — |
| Job state change (`update_job`) | `job.json` only | `job.json` rename | — |
| Candidates stored (`add_candidates`) | `job.json` (`iteration` set) → candidate files in `results/NNN <slug>/` → manifest → `job.json` (`fetched`) | manifest rename | `succeeded` job whose candidates are in the manifest → `fetched`; otherwise the re-fetch replaces only that folder's unreferenced files |
| Accept / dismiss / re-tune | layer PNG + revision → manifest → `job.json` (`closed`) | manifest rename | `fetched` job with an accepted candidate or none left `new` → `closed` |
| Pick (GEN, FR-GEN-27) | `working/NNN <slug> NN.<ext>` (write-once copy; an existing file with the same hash is reused, one with other bytes gets ` (2)`) + revision → manifest → `job.json` (`closed`, first pick only) | manifest rename | as accept; an unreferenced `working/` copy is harmless and `working/` is never swept |

- Before every manifest write: compare on-disk `commit{seq, install_id}` with the last loaded/written values (FR-PRJ-35).
- On open: delete `*.pf-tmp-*` (in `exports/` and `.pforge/chat/` only those ≥ 1 h old, FR-PRJ-20); move files in `.pforge/` referenced by **no** manifest field, revision or job file to the trash (`kind: orphan`). `thumb.jpg` and `project.v<N>.json` are known files. User-owned folders, and files the app didn't name, are never swept (FR-PRJ-47).
- Superseded draft masks (referenced by no draft, job or revision) go to the trash at the next commit (R7).

## 4. Records

### 4.1 Manifest (`project.json`)
| Field | Type | Notes |
|---|---|---|
| `schema_version` | int | 1 |
| `project_id` | ULID | |
| `kind` | `map\|token\|item` | from the section; follows the folder (FR-PRJ-46) |
| `created_at` | time | project creation |
| `commit` | `{seq, install_id, at}` | `seq` +1 per manifest write |
| `original` | §4.2 \| null | `null` for a project made by Generate new (FR-GEN-02, #60) |
| `layers[]` | §4.3 | **current** stack, draw order; `[0]` is the original or a base image (FR-GEN-27); empty in a project with no image (FR-GEN-03). EXP and EDT read this (R6) |
| `masks[]` | §4.4 | |
| `draft` | §4.5 \| null | |
| `jobs[]` | `{id, state, iteration}` | index, rebuilt from `.pforge/jobs/*/job.json` on open (R2); `iteration` = the job's `iteration.n` \| null, so a home card counts iterations from this file alone |
| `candidates[]` | §4.7 | |
| `revisions[]` | `{id, seq, created_at, reason, label?}` | index, rebuilt from `.pforge/revisions/*.json` on open |
| `head_revision` | ULID | the revision the current state descends from |
| `trash[]` | §4.8 | |
| `export` | §4.10 \| null | OQ-EXP-04 |

### 4.2 Original
`file` (`working/<source file name>`), `content_hash`, `size`, `mtime`, `width`, `height`, `format` (`png|jpeg|webp`).

### 4.3 Layer
| Field | Type | Notes |
|---|---|---|
| `id`, `kind` | ULID, `original\|patch\|base` | `base` = a picked generate candidate (FR-GEN-27); `[0]` is `original` or `base` |
| `file` | path \| null | `.pforge/layers/<id>.png`; `working/NNN <slug> NN.<ext>` for `base`; null for `original` (uses §4.2) |
| `cx`, `cy`, `scale`, `rotation`, `opacity`, `visible` | number, bool | ADR 0003; patches: scale 1, rotation 0 (FR-RGN-27) |
| **patch only:** `job_id`, `candidate_id`, `mask_id` | ULID | |
| `region` | `{inner, outer, margin}` | rects + margin px (R1) |
| `rect` | rect | placement of the cropped PNG |
| `blend` | `{feather_px, colour_match{on, gain[3], offset[3]}}` | fitted gain/offset stored |
| `retune_of` | ULID \| null | the layer this re-tune replaced (R3: new id + new file) |
| **base only:** `content_hash`, `width`, `height`, `job_id`, `candidate_id` | hash, int, int, ULID, ULID | the picked file's hash and size, and where it came from (FR-GEN-27); centred, scale 1, rotation 0. `job_id` and `candidate_id` are absent for an image dropped on Working (FR-PRJ-55) |

### 4.4 Mask
`id`, `file` (`.pforge/masks/<id>.png`), `rect` (the region, inner), `created_at`.

### 4.5 Draft
`final_prompt`, `model_id`, `controls{}` (keyed by capability control `name`, #37), `seed` (int \| null), `region` (`{inner, margin}` \| null), `mask_id` (latest mask, R7) \| null, `references` (#51, REF: `{packs: [{pack_id, name}], items: [{key, on, role \| null, retry_of?, changed?}]}` \| null; null = REF's defaults, FR-REF-17; an item's `role` is set only when the user chose one, null = the model's default, R53; `retry_of` = the iteration `NNN` a Retry restored the item from, `changed: true` when its bytes differ from what that job sent, FR-REF-26), `blend_instruction` (bool, optional; absent = on; whether submit appends the blend instruction, #55), `prompt_helpers` (`[id]` \| null, optional; absent or null = the defaults: every visible helper of the kind with `default_on`; the ticks of [prompt-helper](../specs/prompt-helper.md) FR-PRM-05; GEN's `draft.generate` carries the same field), `generate` (object, optional: the New image tab's draft `{model_id, controls, seed, size{mode, cols?, rows?, pps?, aspect?, long_side?}, structure{file} \| null, references, typed_prompt, prompt_helpers, preset?{id, name, changed} \| null}`, GEN owns the meaning, FR-GEN-19; `preset` is the last applied preset, FR-PRE-12, #79; `project_put_draft` without `draft` or with a draft holding only `generate` changes nothing else, and a region-edit save that omits it keeps it), `updated_at`.

### 4.6 Job (`.pforge/jobs/<id>/job.json`)
| Field | Type | Notes |
|---|---|---|
| `schema_version`, `id`, `created_at`, `updated_at` | | |
| `state`, `state_times{}` | enum, `{<state>: time}` | written on **every** transition (R2) |
| `resolved_at` | time \| null | set when the job is resolved: accept, dismiss or the next submit ([region-edit](../specs/region-edit.md) FR-RGN-28); resolving trashes no candidate; inputs go to the trash only once every candidate is discarded, or on resolve when the job has none (#56, R66) |
| `operation`, `model_id` | string | `edit_masked`, or `generate` for a New image job ([new-asset-generation](../specs/new-asset-generation.md) FR-GEN-22, #60) |
| `origin` | `"agent"`; optional | #66, #67: set only on a job an agent submitted through the [MCP endpoint](../specs/mcp-endpoint.md) (FR-RGN-47, FR-GEN-37). Written with `requested`, never changed. Absent = the owner's own job (and every job from before #66). The core keeps it in the job's unknown-field map (`extra.origin`), which is written flat, so it is a top-level field like `typed_prompt`. Add-only: `schema_version` stays 1 |
| `capability_snapshot` | object | KQ-17 |
| `final_prompt`, `controls{}`, `candidate_count` | | as submitted; `final_prompt` is the prompt as sent, blend instruction included (#55) |
| `typed_prompt`, `blend_instruction` | string, bool; optional | #55, R73: the prompt as typed and whether the instruction was appended. `typed_prompt` drives Retry, the iteration slug and the accept label. Absent on jobs from before #55 (typed = `final_prompt`). Always `false` on a `generate` job |
| `output` | `{mode: wh\|aspect, w?, h?, aspect?, grid?{cols, rows, pps}}`; `generate` only | FR-GEN-22: the size as sent (`pps` after a model-limit lowering). A candidate more than 1 % off it is badged, never resized (FR-GEN-24) |
| `size` | `{mode: grid, cols, rows, pps}` \| `{mode: ratio, aspect, long_side}`; `generate` only | the size as asked (`draft.generate.size`); Retry restores it |
| `prompt_helpers[]` | `{id, label, text, skipped?}` | [prompt-helper](../specs/prompt-helper.md) FR-PRM-09: each ticked helper, in order; `skipped` (`duplicate` \| `in_blend_instruction`) marks one the dedupe didn't send (R94, add-only; jobs from before R94 list only the helpers sent). Written with `requested`, never changed. Absent on jobs from before PRM (reads as `[]`) |
| `seed` | `{requested, returned}` | int \| null each |
| `region` | `{inner, outer, margin}` \| null | null for `generate` (FR-GEN-22) |
| `fit` | `{sent_w, sent_h, scale}` \| null | null for `generate` |
| `mask_id` | ULID \| null | the draft mask the job was built from; null for `generate` |
| `base_layer_id` | ULID \| null; optional | R97: `layers[0]`'s id when a region-edit job was submitted. Accept refuses a candidate whose job names a different base. Absent on older jobs (not checked); null for `generate` |
| `inputs` | `{region: "region.png", mask: "mask.png"}` \| null | as sent (R2); null for `generate`, which writes no input files (absent = the default names) |
| `references[]` | `{source: project\|pack\|structure, pack_id \| null, pack_name \| null, path, content_hash, slot, role \| null, sent: {w, h, bytes, hash, resized}}` | #51, FR-REF-25: the files sent, in request order; `path` = `references/<file>` or `References/<pack>/<file>`; hashes only, no copies (OQ-REF-02). `[]` when none. A `generate` job's sketch is the first row, `source: structure`, `path` = `structure/<file>` (FR-GEN-15). Written with `requested`, never changed |
| `estimate`, `cost` | `{amount \| unknown, unit}` | PRV's generic `Cost` |
| `provider` | object | **opaque**; shape in [provider](../specs/provider.md) Appendix B (incl. the job handle, OQ-PRV-22 pick A). Persisted verbatim on every transition |
| `iteration` | `{n, dir}` \| null | set by `add_candidates` before any candidate file is written: `n` = 1 + the highest `n` in the project, `dir` = `results/NNN <slug>` ([region-edit](../specs/region-edit.md) FR-RGN-39) |
| `candidate_ids[]` | ULID | in provider order |
| `error` | `{code, hint}` \| null | normalised (ADR 0001) |

```mermaid
stateDiagram-v2
  [*] --> requested: record_job (no handle)
  requested --> submitted: handle saved
  requested --> failed: submit error
  requested --> lost: unconfirmed submit (R106), or not in flight and older than the submit timeout + 60 s on open (R102)
  submitted --> queued
  submitted --> running
  submitted --> failed
  submitted --> canceled
  submitted --> unknown: offline
  queued --> running
  queued --> failed
  queued --> canceled
  queued --> unknown: offline
  running --> succeeded
  running --> failed
  running --> canceled
  running --> unknown: offline
  submitted --> lost: 10 poll errors in a row (R106)
  queued --> lost: 10 poll errors in a row
  running --> lost: 10 poll errors in a row
  unknown --> lost: 10 poll errors in a row
  lost --> submitted: a submit returns a handle for a lost job never submitted (R102)
  unknown --> queued: reconnect
  unknown --> running: reconnect
  unknown --> succeeded: reconnect
  unknown --> failed: reconnect
  unknown --> canceled: reconnect
  succeeded --> fetched: candidates stored
  succeeded --> failed: all candidates invalid (a fetch error never fails a succeeded job, R102)
  succeeded --> failed: user Dismiss after a failed fetch (R109)
  fetched --> closed: accept, dismiss or next submit
  failed --> [*]
  canceled --> [*]
  lost --> [*]
  closed --> [*]
```
Terminal = `failed | canceled | lost | closed`, except the guarded `lost → submitted` revive (R102). A `lost` job's `error.code` says why: `lost` (found on open), `timeout` (unconfirmed submit) or the last poll error's code (R106). A re-pick (RGN FR-RGN-36) accepts another candidate of a `closed` job without a transition. Handle rule: `requested` has no handle; `submitted` and every state reached from it have one inside `provider{}`. PRJ never reads it. RGN's job runner drives the transitions (R14); PRJ persists them.

### 4.7 Candidate (manifest `candidates[]`)
| Field | Type | Notes |
|---|---|---|
| `id`, `job_id`, `index` | ULID, ULID, int | `index` = provider order |
| `file` | path | `results/NNN <slug>/NN.<ext>`, `NN` = `index` + 1, two digits |
| `format`, `width`, `height` | | sniffed / returned px |
| `seed` | int \| null | |
| `provider_meta` | object | opaque (PRV) |
| `status` | `new\|accepted\|dismissed\|discarded\|trashed\|invalid` | R10 |
| `starred` | bool | separate from status, a favourite marker; skipped by Discard the rest, and an explicit Discard clears it (#56, R65) |
| `trash_id` | ULID \| null | set while the file is in the trash; after a purge it still names the purged item |
| `purged_at` | timestamp, optional | set when the 30-day purge deleted the file, and only once it is really gone; a file the purge couldn't delete keeps its trash item (FR-PRJ-32, BL-23, R102) |

- `new` = ready to compare · `accepted` · `dismissed` = left over when its job was resolved; the file stays in `results/` (`trash_id` null, #56), and a restored discarded candidate returns as `dismissed` (R66) · `discarded` = the user discarded it · `trashed` = moved by a sweep (orphan, conflict) · `invalid` = won't decode. UI statuses (`pending|ready|invalid`) are EDT/RGN's only.
- A rebuild (FR-PRJ-24, conflict) adds candidates listed in a job's `candidate_ids[]` but missing here, as `new` (or `invalid` if the file won't decode).

### 4.8 Trash item (manifest `trash[]`)
`id`, `kind` (`candidates|job_inputs|mask|layer|manifest|orphan|conflict_copy`), `files[]` (from → `.pforge/trash/<id>/<from>`; a restore moves it back to `<from>`, recreating its folder), `trashed_at`, `reason`. The manifest records the item first; the file moves follow the commit and are rolled forward on open. Purged when `trashed_at` + 30 days < now (at open).

### 4.9 Spool entry (`<data-dir>/pending/<project-id>/`)
`<seq>.json` = `{seq, op: add_candidates|update_job, job_id, payload, created_at}`, plus `<seq>-<cand-id>.<ext>` bytes. Replayed in `seq` order once the project is writable; each entry is deleted after its commit (its .json first, then its bytes, R102). One the store refuses for good is deleted too, and `project:spool-dropped` tells the user (BL-25). An entry that can't replay (unparseable, bytes gone, files taken, candidates refused while the job waits) moves to `quarantine/` with its bytes and fires `project:spool-quarantined`, so later entries go on (R105).

### 4.10 Export (manifest `export`, EXP owns the meaning)
| Field | Type | Notes |
|---|---|---|
| `grid` | `{mode: px\|cells, source_px_per_square?, cols?, rows?}` | |
| `creature_size` | `0.5\|1\|2\|3\|4` \| null, optional | Tokens only, #79: squares a side. When set, source px per square = the image's long side ÷ this, and `grid` is ignored (FR-PRE-20). Absent or null = the grid |
| `target_px_per_square` | number \| null | |
| `format` | `png\|jpeg\|webp` | |
| `keep_alpha` | bool, optional | absent = on; keep the base image's transparency in PNG and WebP (FR-EXP-37) |
| `last` | object \| null | `{at, revision_id, layers_hash, path, format, width, height, bytes, fallback, strip_h, compose_version, alpha?}`; `alpha` is `true` when transparency was kept (FR-EXP-36) |

- `grid`, `creature_size`, `target_px_per_square`, `format` and `keep_alpha` are written by PRJ's debounced draft save (R30) and at `export_start` (R6); `last` only after a successful export. `last.path` is relative to the project folder (e.g. `exports/Crypt_70px.png`).
- `layers_hash` = SHA-256 of the canonical JSON (declared field order, no whitespace) of `layers[]` at export time.

### 4.11 Revision file (`revisions/<id>.json`, write-once)
`schema_version`, `id`, `seq` (`r<seq>`; `r0` = 0), `created_at`, `reason` (`create|accept|save|restore|retune|conflict`), `label` \| null, `parent` (ULID \| null: the revision it descends from; undo restores it, FR-PRJ-43), `layers[]` (§4.3, the stack at that point), `draft` (§4.5 \| null). The manifest's `revisions[]` row is `{id, seq, created_at, reason, label?}` of this file.

### 4.12 Reference pack (`pack.json`)
Owner of the meaning: [reference-packs](../specs/reference-packs.md) (REF). In `<library-root>/References/<pack>/`, mutable, temp → rename, unknown fields kept.

| Field | Type | Notes |
|---|---|---|
| `schema_version` | int | 1 |
| `pack_id` | ULID | stable across renames; a duplicate gets a new one (FR-REF-05) |
| `created_at`, `updated_at` | time | `updated_at` decides a conflict copy (FR-REF-28) |
| `notes` | string | ≤ 2000 chars; never sent (#9) |
| `images` | `{<file name>: {role: style\|structure\|identity}}` | optional per-image default role; entries for absent files are kept |

No `name`: the folder name is the pack name (OQ-REF-01).

### 4.13 References trash item
`<library-root>/References/.pforge/trash/<item-id>/item.json` = `{schema_version, id, kind: pack|images, pack_id, from, files[], trashed_at, restored_at?}` (`from` = `References/<pack>` for a pack, the file names for images), plus the moved files under the same folder. `item.json` is written first; the move is rolled forward at startup. `restored_at` is set before a restore moves files back, so a restore interrupted by a crash is finished at startup (R50). Purged when `trashed_at` + 30 days < now and `restored_at` is unset (FR-REF-12). A failed move is rolled back, and a failed restore clears `restored_at` (R102).

### 4.14 Chat thread (`.pforge/chat/<thread-id>.json`)
Owner of the meaning: [prompt-helper](../specs/prompt-helper.md) (PRM, FR-PRM-22, §8). One shown thread per asset project, created at the first send; New chat (FR-PRM-46/47, #61) starts another, and the old file stays, hidden. Written temp → rename after the user's message and again after each reply (not through a manifest commit). Never holds image bytes, credentials, session ids, the email or other `auth status` fields.

| Field | Type | Notes |
|---|---|---|
| `schema_version` | int | 1 |
| `id` | ULID | the file name |
| `created_at`, `updated_at` | time | `updated_at` decides a sync conflict copy |
| `backend` | `fake\|claude-code` | |
| `previous_thread_id?` | ULID | #61: the thread this one replaced (New chat, or after an accept or a pick); that file is kept, hidden |
| `started_after?` | object | #61: `{reason: accepted\|picked\|dropped, revision_id, seq}` when the core started this thread after an accept or a pick (the chat's divider, "New chat after accepting r12") |
| `retired_at?` | time | #61: a newer thread replaced this one; never the current thread again (History shows it read-only, #77), never swept |
| `continued_from?` | ULID | #77: Continue copied this thread's turns from that thread (FR-PRM-59); that file is unchanged |
| `turns[]` | object | `{id, at, role: user\|assistant, host: rgn\|gen, text, state: pending\|done\|canceled\|failed\|interrupted, error?{code, message, fix?}, context?{summary, images[{id, role, w, h, hash}], dropped[], final_prompt, model_id, controls{}}, proposals[{id, text, kind?: prompt\|brief, inserted_at?, saved_at?}], usage?{input_tokens, output_tokens, cost_usd?, notional}, fresh_session?}`; #77 adds `context.brief_updated_at?` and the proposal's `kind` (absent = `prompt`) and `saved_at` (a brief proposal saved to the brief), all add-only. User turns carry `context` (and `fresh_session` when they started a new backend session); replies carry the text, `error`, `proposals` and `usage`. A turn still `pending` when the file is read is `interrupted` |

- A file that won't parse is renamed `<id>.corrupt-<UTC>.json` (kept, not swept) and a new thread starts (§11).
- PRJ's orphan sweep never touches `.pforge/chat/` (FR-PRJ-20). Conflict copies (FR-PRJ-34): per thread id, the later `updated_at` stays `<id>.json` (settled like `job.json` copies), the other file goes to the trash as `conflict_copy`; so does a thread file that is neither the shown thread (the newest one nothing replaced) nor one it replaced, with the project warning `chat_conflict_copy`. Nothing is merged.
- The turn images live outside the project, in `<data-dir>/chat/<thread-id>/` (this turn's only; emptied at startup).
- **Project brief** (#77, FR-PRM-52): `.pforge/chat/brief.json` = `{schema_version: 1, text (≤ 4000 chars), updated_at, previous_text?}`, temp → rename. Thread listing, the stray rule and thread conflict detection skip it. Its own conflict copy: the later `updated_at` stays, the other goes to the trash as `conflict_copy`. A file that won't parse → `brief.corrupt-<UTC>.json`, read as empty.

### 4.15 Library trash item
Owner of the meaning: [asset-project](../specs/asset-project.md) (FR-PRJ-57, 58, #62). `<library-root>/.pforge/trash/<item-id>/item.json` = `{schema_version, id, kind: project, project_id, section, name, trashed_at, restored_at?, purging_at?}` (`project_id` is null when `project.json` couldn't be read; `section` = `maps|tokens|items`), plus the project folder, whole, as `<item-id>/<name>/`. `item.json` is written first (temp → rename); the folder move is one rename. An item without its folder (an interrupted delete, or a sync still under way) is kept, never listed, and startup never moves a project to match it (R111). Purged 30 days after `trashed_at`: `purging_at` is set first, then the files go, retried at the next startup; skipped while `restored_at` is set. Unknown fields are kept.

## 5. `settings.json` (R8)
| Section | Fields | Owner of the meaning |
|---|---|---|
| (top) | `schema_version`, `install_id` (ULID, made on first run) | PRJ |
| `library` | `roots[]` (absolute, per machine; the first receives new projects). `import_dest` is retired (#44): an old value is kept as an unknown field and ignored | PRJ |
| `spend` | `cap`, `threshold` (provider units; null = not set, asked on first submit) | RGN |
| `provider` | `team_id?`, `project_id?` (never credentials; those are in the OS store) | PRV |
| `region_edit` | `blend_instruction?` (string ≤ 2000 chars; absent = the built-in default text, #55) | RGN |
| `prompt_helpers` | `helpers[]` in settings order: a built-in is `{id, label?, text?, kinds?, default_on?, hidden?}` (overrides only; `{id}` = unmodified), a user-made one `{id (ULID), label, text, kinds[], default_on, hidden?}`. Absent = the starter set. Invalid → the starter set + a warning; the section is kept until the next save ([prompt-helper](../specs/prompt-helper.md) FR-PRM-01/02, §11) | PRM |
| `presets` | `items[]{id (ULID), kind, name, values}` (presets the user made), `last{token?, item?}` (the last choice for a new project: a preset id or `none`). Absent = built-ins only. Invalid → built-ins only + a warning; the next write starts a new section and keeps the unreadable one as `presets_unreadable` (`presets_unreadable_2`, … if that is taken) ([token-item-presets](../specs/token-item-presets.md) FR-PRE-04, #79) | PRE |
| `export` | `last_save_dir?` (absolute folder of the last successful Save as, #63; absent or missing on disk = the project's `exports/`) | EXP |
| `mcp` | `enabled` (bool; absent = off). #66, #67: the Agent connections toggle, written only by `mcp_settings_set` ([mcp-endpoint](../specs/mcp-endpoint.md) FR-MCP-02, FR-PRJ-64) | MCP |
| `prompt_chat` | `enabled` (bool), `consent?{accepted_at, notice_version}` (set only by `prm_chat_consent`), `claude_path?`, `dock?{open, width, brief_open?}` (the chat panel, 320–720 px, #61; `brief_open` the brief section's state, #77; an old `window{x, y, w, h}` is kept as an unknown field and ignored). Absent = off, not consented ([prompt-helper](../specs/prompt-helper.md) FR-PRM-20/21, §8) | PRM |

Corrupt or unreadable → defaults + a warning; the bad file is kept as `settings.corrupt-<UTC>.json`. Unknown sections are kept.

## 6. Versioning and migration
- `schema_version` is an integer on `project.json`, `job.json`, revision files, `settings.json`, `pack.json`, References trash `item.json` and library trash `item.json`. v1 is the first (redefined in place by #44 before any real project existed).
- Load runs pure migrations vN → vN+1 in order. A mutable file is written migrated at its next write; the pre-migration manifest is kept once as `.pforge/project.v<N>.json`. Write-once files are migrated in memory only.
- Newer than supported → the project opens **read-only** ("Made by a newer Pocket Forge"); nothing is written (FR-PRJ-26).
- Each migration has a fixture from the previous version and a `fr_prj_25_*` test.
