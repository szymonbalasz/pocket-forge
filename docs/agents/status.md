# Status (scratch board, overwritten as things change)

## #78 improvement batch (2026-12-22)

At most 5 worker sessions at once. Workers are interactive Claude Code sessions in `hc` terminals. Briefs and reports are in the home-folder working area (#69), as `briefs/78-<slug>.md` and `briefs/78-<slug>-report.md`.

| Lane | Task | Branch | State |
|---|---|---|---|
| 1 now | BL-60: read the show deadline before the event | `fix/show-deadline` | next |
| 1 now | BL-59 (a): the open sweep keeps fresh chat temp files | `fix/chat-temp-sweep` | next |
| 1 now | macOS CI split, `pf-core` on Windows, dependency audit, lock bumps, hygiene in `check` | `fix/ci-balance` | next |
| 1 now | Release hold and promote ([ADR 0007](../architecture/adr/0007-release-promotion.md)) | `build/release-hold` | next |
| 2 spike | BL-61: can Playwright drive the real app over CDP on the Windows runner? | `spike/ci-cdp` | next |
| 2 | The walkthrough harness and its first two walks | `build/ci-walk` | waits for the spike |
| 1 | Folder copies outside the state lock | `fix/copy-lock` | waits for a slot |
| 1 | Log file and Copy diagnostics | `build/diagnostics` | waits for a slot |
| 1 | Library search (index only if a measurement says so) | `build/library-search` | waits for a slot |
| 1 | Mac wording on macOS | `fix/mac-wording` | waits for a slot |
| 1 | One spend flow for Region edit and New image | `build/spend-flow` | last of lane 1, nothing else in those stores meanwhile |
| 3 gate | Transparent project Export (needs an ADR 0004 change) | `build/alpha-export` | build on the branch; the merge waits for the owner |
| 3 gate | Token and item presets: spec | `spec/token-item-presets` | after the spend flow; the build waits for the owner |
| — | Docs cleanup, gate doc with the 2026-11-10 owner questions | `main` | orchestrator |

**Reserved FR numbers:** FR-UPD-23–26 release hold · FR-UPD-27–32 log file and diagnostics · FR-EXP-36–39 transparent Export · FR-PRJ-67–70 library search · FR-PRJ-71–72 folder copies.

**Integrator rulings**
- R150: worktrees live in `.claude/worktrees/<slug>` (git-excluded, inside the folder the owner already trusts). `herdr worktree create` belongs to the older `herdr`; this session runs herdr-core (`hc`).
- R151: workers update by merging `main` into their branch, never by rebasing a pushed one, so no `-r2` branches and no force-push (R134, R149).
- R152: the log file and Copy diagnostics go into the app-updates spec, because they sit in its Settings section **App**. No new spec file.
- R153: items that amend a complete spec follow the #77 pattern: amend, build, report the picks. A new spec and an ADR change go to a gate.

## #77 project-aware prompt chat (2026-12-17)

| Task | Agent | Branch | State | Next |
|---|---|---|---|---|
| Step 0: decision, PRM amendment, schema, glossary | orchestrator | main | done (f2a7da3) | — |
| Slice 7: map context (FR-PRM-48–51, notice v2) | — | merged (2d5e783) | done, CI green | — |
| Slice 9: history + replay (FR-PRM-57–60) | — | merged (d341461, via `build/chat-history-r2`) | done, CI green | — |
| Slice 8: brief (FR-PRM-52–56, system prompt v2) | — | merged (4890d62, via `build/chat-brief-r3`) | done, CI green | owner check BL-67 (no macOS walk, BL-61) |

Integrator rulings (#77 design picks, report to the owner):
- R138: the overview is the plain flattened image; the region is a text line (FR-PRM-50), so the overview's hash changes only when the map does.
- R139: the overview is 2nd on Region edit and last on New image (dropped first at the 6-image cap).
- R140: the edit log comes from the head's `layers[]` (patch layers carry `job_id`), so undone accepts are never listed; newest 40, typed prompt cut at 300 chars.
- R141: the project block is built by the chat core for both hosts, not by each `ChatContextSource`.
- R142: the brief lives in `.pforge/chat/brief.json` (already outside the orphan sweep), 4000 chars, one level of Undo via `previous_text`.
- R143: a brief proposal is the first ```brief block only, a whole replacement, never a diff.
- R144: Continue copies the old thread into a new one (`continued_from`) instead of reviving the file, so the #61 chain and the stray rule stay as they are.
- R145: the replay is text only, oldest dropped first, 24 000-char cap, sent once per fresh session.
- R146: privacy notice v2 asks again (it now names the overview, edit list, brief and replay).
- R147: Continue from an empty shown thread retires it (no deletes); the History list leaves out retired threads without turns.
- R148: the overview reads the layer PNGs (patches) besides the image cache; FR-PRM-23's read list names them.
- R149: no force-pushes after rebases: rebased slices went up as `-r2` / `-r3` branches (as R134).
- Builders' own technical rulings are appended to FR-PRM-48–60 as "Slice 7:" / "Clarified in build" notes (overview source ladder, where-word ties, empty brief block skipped, Undo toast without timeout, replay counts chars, error order busy → not_found → invalid_input).

## MCP endpoint (#36, #66), started 2026-12-04

| Task | Agent | Branch | State | Next |
|---|---|---|---|---|
| Spec: mcp-endpoint (MCP) | — | merged (47cc00b) | in-review; review fixes applied | owner gate: [gate-mcp.md](gate-mcp.md) |
| Spike: MCP transport on Windows | — | `spike/mcp-transport` (local, code never merged) | done: pick stdio bridge (`--mcp-stdio`) + lock file + per-launch token; docs commit 32a7e9f goes in via the spec branch | — |
| Review: MCP spec | — | — | done; re-review done | — |
| Gate MCP | — | — | **closed (#67)**: D1 A, D2 A+, rest accepted, ADR 0005, deps hyper/hyper-util/getrandom | — |
| Step 0: consolidate (MCP spec + PRJ/RGN/EXP/GEN/REF/schema amendments) | — | merged (7be5c5c) | done: FR-MCP-28/29, FR-PRJ-60–65, FR-RGN-47–54, FR-EXP-34–35, FR-GEN-37–39, FR-REF-30 | owner sets MCP `complete` |
| Slice 1: seam (pf-mcp, deps, bridge, Settings, read tools, mcp:call) | — | merged (785c1c0) | done, CI green | — |
| Slice 3: generate tools | — | merged (fbd5d80, via `build/mcp-gen-r2`, R134) | done, CI green; FR-MCP-10 exact; R116 closed (R133) | combined walk |
| Slice 6: library, project, reference, export tools | — | merged (5d5389d) | done, CI green | — |
| Slice 2: core amendments (spend confirm, guards, project_id, events, mcp_image_get) | — | merged (504479d) | done, CI green | — |
| Slice 4: region-edit tools (rasteriser + shape masks first) | — | merged (86dbdfb) | done, CI green (R130; confirm-before-submit accepted, #69) | combined walk |
| Slice 5: window follows (UI) | — | merged (5ee7dab) | done, CI green (R131) | combined walk; check the taskbar flash |
| Walk: combined Appendix C on merged main (#69) | — | — | **PASS** on 19ef684 (steps 1–12; step 9 per R135); M1 was the owner closing the app; M2 + L1–L8 found | owner step 13 + taskbar flash after the fixes |
| Walk fixes M2, L4 (raised to MED), L1, L2, L5, L6, L8 | — | merged (via `fix/mcp-walk`) | done, CI green (R136, R137) | L7 → BL-57; L4 queue edge → BL-58 |
| Owner probe | orchestrator (owner asked) | — | **PASS**: one long-lived Claude Code session (stream-json); turn 1 app closed → "isn't running"; app started; turn 2 same session, no `/mcp` → app_info answered | slice 1 |


**Phase:** 3, wave 3 (agent cap 8, #50). Specs complete, including reference packs (#54).

| Task | Agent | Worktree / branch | State | Blockers |
|---|---|---|---|---|
| Specs: asset-project, editor-canvas, region-edit, provider, export, reference-packs | — | merged | complete (#54) | — |
| Skeleton; provider 2–4; editor-canvas 1–4, 6; export 1–2, 4; region-edit 1–2, 6 | — | merged | done | provider slice 5 needs the owner |
| Asset-project core + UI (slices 1–4) | — | merged | done | walkthrough pending |
| Native file dialog (#53) | — | merged | done | — |
| Region-edit jobs (RGN 3–5) | — | merged | done | walkthrough needs fake job persistence (R48) |
| Export commands (EXP 3, 5) | — | merged | done | — |
| Export walkthrough (steps 1–2, 6–12) | — | — | passed; D1–D5 UX | steps 3–5 in the RGN walk |
| Export walk fixes D1–D5 | — | merged | done | — |
| Editor mask hand-off (EDT 5 + BL-10/14/16) | — | merged | done | — |
| Asset-project retention + conflicts (PRJ 5–6) | — | merged | done | walkthrough steps 7–8 pending |
| Reference packs core (REF 1, 4) | — | merged | done | — |
| Provider references (REF 2) | — | merged | done | — |
| Packs UI + References block (REF 3, 5) | — | merged | done | — |
| Asset-project walkthrough (steps 1–6, 9) | — | — | passed with defects (spinner race, draft rewrite, rename-while-open) | — |
| Walkthrough fixes (spinner, draft) | — | merged | done | — |
| Asset-project re-walk | — | — | spinner fixed (44 opens); N1–N4 found | — |
| Re-walk fixes N1–N4 | — | merged | done | — |
| REF 6 (RGN integration) | — | merged | done | — |
| Generate-loop walkthrough (RGN, EDT 5, PRV fake, EXP 3–5) | — | — | passed with defects D1–D7 | — |
| RGN walk fixes D1–D7 + BL-34 | — | merged | done | — |
| **Provider real calls (PRV 5)** | `prv-real` (kept for the session) | merged | owner's first real edit works (upload `entityId` fix merged) | drafting PRV gate amendments |
| Reference packs walkthrough | — | — | passed with defects R1–R7 | — |
| REF walk fixes R1–R7 | — | merged | done | BL-34 open |
| Single-output cap, empty-mask hint, Mask whole region, blend instruction (#55) | — | merged | done (R72, R73); walkthrough PASS; fixes merged (R74); BL-38/39 done | — |
| Keep every result, easy discard (#56) | — | merged | done (R65–R67) | walkthrough with rgn-ux |
| Backlog BL-30/31/32/35/36, BL-27 StrictMode | — | merged | done (R69, R70) | — |
| Seam asymmetry (BL-33) | — | merged | done: no asymmetry; smoothed metric (R68) | FR-RGN-32 / EXP step 5 wording at the gate |
| Conflict view draws layer stacks (BL-22) | — | merged | done (R71) | walkthrough step 7 later |

## Integrator rulings (MCP phase)
- R137: walk fixes: the bridge copy counts as stale when missing, a different size or older than the running exe (not just a different mtime: copies on Linux get a fresh mtime); it is made at every debug start, after the endpoint is installed. L4: an agent's confirm takes setup, over-threshold and unknown cost from the event's `needs` and shows the event's cap, threshold and spend; in a `set_cap` request, the typed threshold still decides. The owner's dialog is unchanged.
- R136: walk L6: the dev setup line points at `<PF_DATA_DIR's parent>/mcp-bridge/pocket-forge.exe` (the bridge copy, so a connected bridge never blocks a rebuild, §11). Dev and test builds make sure the copy exists when the endpoint starts: copy the running exe if it's missing or differs; a copy locked by a running bridge is kept, never an error. `mcp:call` follows the same rule. Release builds keep the installed exe path.
- R135: combined walk, step 9: the spec has no way to change the threshold by hand after the first setup (FR-RGN-16; the dialog only raises the cap), so the walk lowers it with `rgn_spend_set` as setup, and Decline/Approve stay real clicks. Appendix C's "by hand" wording is a LOW doc finding, not an app defect.
- R134: slice 3's rebase onto slices 4 + 5 went up as a new branch `build/mcp-gen-r2` instead of a force-push of `build/mcp-gen` (the guard hook held the force-push; a new branch rewrites nothing). The old branch goes at cleanup.
- R133: R116 closed: `image_view` at 2048 works in Claude Code (worst case: 3000 px noise, 5.3 MB JPEG accepted). Above about 1932 px the client downscales again and gives the model its own coordinate factor (1.06 at 2048). FR-MCP-30's range (256–2048, default 1024) stays. The first call after an open is `original_unavailable` while the decode runs; a retry about 15 s later works. In one of three probe runs, the second project in a run got `app_not_running`; not reproduced (BL-55).
- R132: slice 3: `image` becomes a dev-dependency of `pf-mcp` (test images, decoding `image_view`'s JPEG). It is already a workspace dependency, so no new crate enters the lock. `max_px` default 1024 lives in the core (`DEFAULT_PX`). A test for the default and the 256/2048 bounds at the tool layer is BL-56.
- R131: slice 5: a failed `project_open` after the old project closed → `refused{owner_cancelled}`; a show request that expires while a guard question is open stops holding, and a later "proceed" doesn't open the project; an agent export's first event expands the Export section; `gen-pick-undo` is a window restore of the held revision, so it brings back that revision's draft (the FR-MCP-26 hazard, same as the own-pick undo); the status segment "off" = not serving (covers `other_instance`, `start_failed`); testid `prj-results-agent-badge`. CI fix was test-only: `editor-handoff.spec.ts` faked a History restore as a foreign head, which FR-PRJ-60 now (correctly) doesn't re-apply; it now drives a real History restore. The taskbar flash is only callable-tested: check it in the walk.
- R130: slice 4: `draft.mask` wire format is externally tagged (`{"shapes": [{"rect": {x,y,w,h}} | {"ellipse": {cx,cy,rx,ry}} | {"polygon": {"points": [[x,y],…]}}], "invert": false}`); polygons fill non-zero, shapes unite; zero size = no area (valid), negative = malformed, 1–64 shapes, 3–1000 points, coordinates within ±1e6 px; `mask_empty` is judged after invert; a pixel is in when its centre is; `region_fit` takes an optional `model_id`; estimate adds `controls{unknown, warnings}`, submit adds `confirmed_in_window`; tool `prompt` → core `final_prompt` (GEN: `prompt` → `typed_prompt`); a confirm on an unknown `estimate_id` → `estimate_stale`.
- R113: herdr isn't running this session, so worktrees are plain `git worktree add` under the herdr worktrees folder (`pocket-forge/<agent>`), not `../pocket-forge-wt/`, because that folder is inside the session's allowed working directories. Sub-agents run as background agents of the orchestrator session.
- R129: slice 6: path inputs must be absolute; `export_file` waits like `export_run`; past 120 s an export result is `state: running`, not an error; no `replace` field in v1 (`exists` goes back to the agent, which picks another name); `project_create_empty` suggests then creates (a taken name gets ` (2)`); an `export_file` source in another project → `invalid_input(source)`; at most 1000 paths per call. The last of slices 3/4 to merge makes the FR-MCP-10 test exact.
- R128: slice 3: `gen_job_estimate` output gains `final_prompt` too (as R127); `operation` is required on `model_capabilities` and `references_list`; `candidate_star` takes optional `starred` (default true); `job_wait` returns at once for a fetched or terminal job; `image_view.source` is a flat `{kind: working|candidate|region|file, ...}`.
- R127: `rgn_job_estimate` output gains `final_prompt` (as sent, from `prepare_job`, add-only); `region_edit_estimate` returns it instead of calling `prm_compose_preview` (Appendix A row), so the blend-instruction rule stays in the core.
- R126: seam calls: `PF_MCP=1` switches on at start only, the toggle can still turn it off; one kept connection per bridge; `mcp_settings_*` add `reason: other_instance|start_failed` + detail; `mcp:call` also takes `key=value` / `@file` (PowerShell strips JSON quotes); the FR-MCP-10 tool test is a subset of Appendix A until slices 3/4/6, then exact; the bridge never resends a sent call; new in the lock: `httpdate` 1.0.3. The seam builder got its branch onto main without a force-push by building the merge commit with `git commit-tree` after the guard held `reset --hard` (result checked: a normal merge of main, nothing rewritten).
- R125: show-request answers from the window: open failed after the old project closed → `refused owner_cancelled`; PRJ's close refused unsaved → `unsaved`; a cancelled guard (e.g. Keep exporting) → `owner_cancelled`. The status segment lives in slice 1's `features/mcp`, added after slice 1 merges.
- R124: slice 4 owns the core side of `draft.mask{shapes, invert}` (slice 2 left it): an optional new-mask payload on `record_job` + `SubmitJob`, `mask_empty`; `{painted: true}` is resolved by pf-mcp to the draft's `mask_id` (a repaint in between gives `unknown_id(mask_id)`, never a wrong write).
- R123: slices 4 and 5 start before slice 1 merges on their pf-mcp-free parts (rasteriser + core shape masks; window reactions except the status segment); they rebase and finish when slice 1 lands. Slices 3 and 6 wait (pure pf-mcp).
- R122: slice 2 calls: `rgn_confirm_request` returns `{outcome: approved|declined|timeout, request_id}` (pf-mcp maps declined/timeout to `confirm_declined`/`confirm_timeout`); no needs → approved without a dialog; `over_cap` → `over_spend_cap`, no dialog; a show answered "opened" while another project is open → refused `owner_cancelled`; `mcp_image_get` requires `project_id`; a late answer → `unknown_id(request_id)`; the 5 new commands also appended to `app_commands.rs` + `capabilities/default.json` (the ACL test requires it); `head_revision` optional in the TS Events map; the agent dialog waits only behind Radix dialogs/alert dialogs. FR-RGN-48's taskbar flash (`core:window:allow-request-user-attention` capability) goes to slice 5 with the orchestrator's OK.
- R121: seam picks: `httpdate` (transitive, non-optional with hyper `server`) counts as covered by #67; no `http-body-util` (frame reads, `String` bodies); `pf-mcp` row in `scripts/check.mjs`; the classification list names slice 2's commands up front; `project_get` also calls `rgn_iterations_list` for its active job (Appendix A row gains it); pf-core gains `mcp.rs` (runtime status + on/off switch), a `settings.json` `mcp` section, a Core field and `data_dir_from_env()` in context.rs.
- R120: pf-mcp may enable hyper `server`+`client`+`http1` and tokio `net`/`rt`/`time`/`sync`: all already compiled via `reqwest`, no new crates. #67's "not tokio net" meant the named-pipe transport, not TCP.
- R119: slices 1 and 2 run in parallel (slice 2's core work doesn't need pf-mcp); `mcp:activity` / `mcp:status` and the second event sink move to slice 1. Agents run as interactive Claude Code sessions in hc terminals (`--permission-mode auto`), worktrees as in R113.
- R118: the owner asked the orchestrator to run the probe; it ran as one long-lived `claude -p --input-format stream-json` session (the interactive-session lifecycle), PASS.
- R117: consolidation calls accepted: schema version stays 1 (add-only fields never bumped it; `origin` is top-level in `job.json`); "result details" = PRJ's Results list (FR-PRJ-65); iteration rows carry `origin` + `request{final_prompt, model_id, controls}` for the tooltip; `library:changed` from every command that adds a project; the pick Undo notice comes from the foreign-head reload (`gen-pick-undo`); `origin` is `"agent"` or absent; shapes with no area → `mask_empty`, empty only after resample → `mask_invalid(empty)` (FR-RGN-51).
- R116: the probe can't size image results (the spike has no image tool); that check moves to slice 3, which builds `image_view`.
- R115: the owner probe drops the default-data-dir check (the spike exe must not touch real app data); it moves to the owner's final check with the real build.
- R114: the spec agent may edit the spike's `0005-mcp-transport.md` to align option letters and terms with the spec (the spike is finished). OQ-MCP-26 (dependencies) keeps no pick, as the owner asked.

## Pending owner decisions
- OQ-IMG-12: file the image-webp bug upstream? (not urgent)

## Integrator rulings (since last gate)
- R32–R46 (see `rulings-phase1b.md`)

## Shared-file locks
- _none_

## Reserved FR ranges
- FR-PRM-48–51 slice 7, 52–56 slice 8, 57–60 slice 9 (#77)

## Phase 4 (#58, #59)

| Task | Agent | Branch state | Result | Next |
|---|---|---|---|---|
| Spec: new-asset generation (GEN) | — | merged | complete (#60) | — |
| Spec: prompt helper (PRM) | — | merged | complete (#60) | — |
| GEN 1: PRV `generate` op, fake gen models | — | merged | done (R76) | owner: free dry-run-generate recordings |
| GEN 2: image-less project, base layer, pick commit | — | merged | done (R79) | — |
| GEN 3: core generate jobs | — | merged | done (R80) | — |
| GEN 4: preview, pick, re-pick, undo | — | merged | done (R82) | — |
| GEN 6: prompt block in New image, GenContextSource | — | merged | done (R83) | — |
| GEN walkthrough (fake) + fixes | — | merged | PASS with defects; all fixed (R84, R85) | BL-40 done (R86); owner: dry-run-generate, 2 paid checks |
| GEN 5: + New menu, New image tab (mocked) | — | merged | done (R77) | slice 4 picker routing, slice 6 prompt block |
| PRM 0: `pf-chat` crate + probe | — | merged | done; owner probe passed (R87, R88; min 2.1.319) | — |
| PRM 4: pf-chat adapter | — | merged | done (R89) | — |
| PRM 5: chat core | — | merged | done (R90) | — |
| PRM 6: chat window + Settings login | — | merged | done (R92); BL-41/42 (R93); walkthrough PASS, fixes merged (R94, R95) | owner: try the real chat |
| PRM 1: helpers core | — | merged | done (R78) | — |
| PRM 2: prompt block + Settings UI (mocked) | — | merged | done | — |
| PRM 3: prompt block in Region edit | — | merged | done (R81) | PRM 4 waits on the owner's probe |

**Phase 4 state (2026-11-09):** GEN slices 1–6 and PRM slices 0–6 merged; both walkthroughs passed and their fixes are merged (R76–R95). No agents running. Owner next: real-provider generation (dry-run-generate recording, 2 cheap paid checks) and the real prompt chat (`corepack pnpm dev:real`).

## Overnight hardening (2026-11-09/10)

| Task | Result |
|---|---|
| Phase 4 security review | 3 med + 5 low; fixed (R96, R99) |
| Phase 4 correctness review | 16 findings; fixed (R97, R98, R100) |
| Phase 4 FR-to-test audit | 4 missing + 5 weak; closed |
| pf-chat Windows hardening | npm `.cmd` shim `%` expansion bug fixed; process tree, error mapping, caps (R99) |
| Old-UI review (phases 1–3) | 12 + 8 unverified; fixed (R101) |
| Old-core review (phases 1–3) | 16 incl. 3 money + 2 data HIGH; fixed (R102, R104–R106) |
| Regression walk (phase 4) | PASS; 6 low fixed (R103) |
| Night walk (all fixes) | PASS; 2 med + 4 low fixed (R107, R108) |
| Review of the night's own fixes | 2 HIGH (X could wedge; X dead after a UI crash) + 5 MED; fixed (R109) |
| R109 walk | PASS; 2 MED fixed (R110: a locked project.json is never a conflict; quit deadline) |
| Flaky BL-43 | fixed (test timing); chat thread stale-reply guard added |
| Spec + schema sync | specs follow R96–R110 |

**State (2026-11-10 ~03:30):** everything merged, main CI green, no agents running. Rulings R96–R110 await your confirmation.

**Open owner questions (picks in bold):**
- Chat child environment (FR-PRM-34): **strip `ANTHROPIC_BASE_URL`/`AUTH_TOKEN`, Bedrock/Vertex switches, `NODE_OPTIONS` and warn at detection** · allow-list · leave as is.
- Pre-release of the minimum CLI (`2.1.319-beta`): **fails closed** · passes (FR-PRM-33 "first triple").
- FR-PRM-32 backend switch: **amend the spec to the code** · change the code.
- "Mask saved" status after a pick: **keep (live mask status)** · hide.
- FR-PRM-21 window singleton test needs Tauri's mock runtime (new dev feature, §3.5): **later** · now.
- Glossary candidates: quarantine (spool), Fetch again, unconfirmed submit.
- Confirm or change rulings R96–R108, especially R101 (app quit = close), R102 (lost, never Retry-to-resubmit) and R98 (undo leaves the New image draft alone).
- After a Dismiss of a job whose fetch failed, it leaves the tracker, so `fetch_failed` isn't visible afterwards: **fine** · keep a row.
- A References trash file whose move and rollback both failed stays in the trash folder with no item (logged only): **acceptable** · adopt such files at startup.
- Chat "busy in another project" is UI-only; a core `other_turn_running` field would also cover the first second: **later** · now.

## #61 change requests (2026-11-10)

Merged: Discard all (FR-RGN-46), panel drops (FR-PRJ-55, `project_base_from_file`), docked chat + New chat (FR-PRM-21/46/47), walk-61 fixes. Walk-61: PASS on fake backends; a real Explorer drag onto the panel is left to the owner.

Integrator calls to confirm at the next gate:
- Discard all: Undo tickets in memory only (a restart drops Undo; Storage → Restore still works, without stars); the notice is the shared trash notice; `invalid` candidates included; Undo restores the job's region/mask inputs.
- Panel drops: a dropped base keeps its file name in `working/` (`name (2).ext` on a clash); `BaseImage.job_id/candidate_id` optional (absent on disk for a drop); no extra unsaved-changes guard (same as a pick); a Working drop also starts a fresh chat (`dropped`).
- Chat: `retired_at` / `previous_thread_id` / `started_after` (schema 4.14, add-only); the automatic new chat waits while a turn runs; New chat ends the backend session; dock 320–720 px, max shrinks so the canvas keeps 480 px; `prm_window_open` and the second window's capability removed.
- Status bar now spans the whole window under every pane (was under the canvas only), so nothing hides at ≥ 1280 px.
- Open: at 1280 px with the left panel and the dock open the canvas is ~244 px (dock floor 320). **Leave it** · collapse the left panel · float the dock.
- Walk-61 L3 was a real money-path bug (spend-cap setup asked again on the 2nd submit of a draft): fixed.
