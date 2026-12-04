---
feature: mcp-endpoint
prefix: MCP
owner: spec-mcp-endpoint
status: in-review   # unclaimed → claimed → draft → in-review → complete (owner only)
depends_on: [asset-project, region-edit, new-asset-generation, provider, reference-packs, prompt-helper, editor-canvas, export]
---

# MCP endpoint

## 1. Summary
The running app offers an **MCP endpoint**. An external **agent** (Claude Code in another repo) uses its **tools** to list projects, run New image and Region edit jobs, look at candidates, pick or accept one and export. The open window shows each step as it happens, and the owner can step in at any point (#36, #66). The app stays AI-free apart from #58: the agent runs outside the app, and every tool adapts existing core commands through `Core::dispatch` ([ADR 0002](../architecture/adr/0002-desktop-stack.md), AGENTS §9). Transport, discovery and auth follow the spike's [proposed ADR](../architecture/adr/proposed-mcp-transport.md) and [research](../research/mcp-transport.md). *Agent*, *MCP endpoint*, *tool*, *bridge* and *endpoint file* are proposed terms (OQ-MCP-24).

## 2. Scope
Tier **A** ([feature-tiers](../feature-tiers.md), row "MCP endpoint", #36), started ahead of the rest of tier A by #66. #66 is the owner's OK that AGENTS §3.3 asks for. The orchestrator updates the tiers row and the specs index (OQ-MCP-25).

## 3. Goals
- One-time setup. After that the agent finds the running app by itself.
- Whatever the agent starts (jobs, candidates, picks, accepts, exports) shows in the open window within 1 s, with no click.
- The owner stays in control: spend over the threshold is confirmed in the window, and the agent never changes settings, credentials or the owner's unsent draft.
- Thin: the endpoint holds no domain logic. Each new capability is a core command (§9).
- No real credits in CI (§3.7). Two worktrees' dev builds never cross.

## 4. Non-goals
- AI inside the app (#9 as amended by #58 is unchanged). The agent can't drive or read the prompt chat.
- Remote or multi-user access: the endpoint serves the local machine and the same user only.
- UI-only state (tab, view, zoom), apart from "show this project" (OQ-MCP-11).
- Credentials, provider settings, library roots, spend cap and threshold, deletes, conflict resolution, editing packs or helpers (Appendix A, "never").
- MCP resources, prompts and sampling. v1 offers tools only.
- The macOS transport (#2: Windows first, kept portable).

## 5. User stories
- In my VTT repo I ask Claude for "a 30×40 crypt battlemap in Forge, using the stone-floor pack". The Forge window shows a new Maps project, then a `new image` job running in the tracker. Four candidates arrive. Claude looks at them and picks one, and the canvas shows it.
- Claude repaints the altar. It draws a rectangle mask and submits a region edit. I watch the job, preview its candidates in the picker, and accept the second one myself before Claude does.
- One job costs more than my per-job threshold. The window asks "Agent job · est. 42 CU", and I decline.
- Claude exports the map at 70 px per square into `exports/`, then copies the file into the VTT's assets itself.

## 6. Functional requirements
**Connection** (OQ-MCP-01–05)

| ID | Requirement (testable) |
|---|---|
| FR-MCP-01 | The endpoint runs in the app process and serves MCP **tools** only. A tool call runs core commands through `Core::dispatch` on the window's own `Core` (`crates/pf-core/src/core.rs:126`). A tool is input mapping, then core commands in a fixed order, then output shaping. Any rule that decides an outcome lives in a core command (§9). |
| FR-MCP-02 | Off by default in every build (OQ-MCP-04). The Settings toggle **Agent connections** is stored in `settings.json` as `mcp.enabled`. Dev and test builds also switch it on with `PF_MCP=1` (walkthroughs). Release builds never read that variable. Switching off closes open connections and removes the endpoint file within 1 s. |
| FR-MCP-03 | While on, the app listens on `127.0.0.1` at a dynamic port (OQ-MCP-01) and writes the **endpoint file** `<data-dir>/mcp-endpoint.json` (temp → rename) with `port`, `token`, `pid` and `app_version`. It removes the file on exit and when the toggle goes off, but only while the file still names its own pid. A file whose port refuses the connect, or answers other than 200/202, means "not running" (no pid check). |
| FR-MCP-04 | Each connection presents the token first. A wrong or missing token closes the connection and nothing runs. The token is at least 128 bits from the OS random source, new at each app start, sent as `Authorization: Bearer`, never logged and never in a tool result (OQ-MCP-02). |
| FR-MCP-05 | The **bridge** is the app exe started as `pocket-forge --mcp-stdio` (OQ-MCP-01, 09). It resolves `<data-dir>` as the app does (`PF_DATA_DIR`, else the default) and re-reads the endpoint file at each tool call, so the app may start after Claude Code, and restart or crash under it. It answers `initialize`, `ping` and `tools/list` itself, from the tool table compiled into the same exe, so the tools are listed even while the app is down. A `tools/call` with no reachable app returns `app_not_running` ("Pocket Forge isn't running. Start it, turn on Agent connections and call again"). The bridge never launches the app (OQ-MCP-03). |
| FR-MCP-06 | A second app instance on the same data dir that finds a live endpoint file doesn't serve and never overwrites the file (the spike saw the last-started instance take the file and strand the first). Its Settings row says "Another Pocket Forge window serves agents". Instances with different data dirs never see each other's file (OQ-MCP-03, 05). |
| FR-MCP-07 | The listener binds `127.0.0.1` only. It refuses (403) any request that has an `Origin` header, or a `Host` other than `127.0.0.1:<port>` or `localhost:<port>`. It serves no SSE (GET → 405). |
| FR-MCP-08 | Settings shows the one-time setup command, built from the running app's own paths, with a Copy button (§7). |

**Tools** (OQ-MCP-06–08, 23, 27, 28)

| ID | Requirement (testable) |
|---|---|
| FR-MCP-10 | `tools/list` returns exactly the tools of [Appendix A](#appendix-a-tools), each with a description and an input schema. Commands marked "never" there can't be reached: no tool maps to them. pf-mcp classifies every `REGISTRY` command as exposed, never or not in v1; a test fails if a tool maps to a never command or if any command is in no list, so a new core command can't slip through unclassified. |
| FR-MCP-11 | Inputs are checked against the tool schema (→ `invalid_input` + field), then by the core command's own `Validate`. Every failure returns the core's `{code, message, field?, detail?}` as a tool error result (`isError`), never as a protocol error. |
| FR-MCP-12 | Every tool that reads or changes a project takes `project_id`. It acts only on the project open in the window. Any other id, or no open project, → `project_not_open`, with the open project's id and name (or none): pf-mcp reports the core's `no_project` and `unknown_id(field: project_id)` (`jobs.rs:37–44`) under that one code. The check runs inside the core command, under its own lock, so a project switch between check and write is impossible. Every core command a project tool calls takes `project_id`; the ones that lack it gain an optional one (§9 "Amended"). |
| FR-MCP-13 | Tools never write the shared draft: typed prompt, model, controls, seed, region, mask, references, helper ticks or `draft.generate`. They never change settings either. Each estimate and submit carries its full inputs (OQ-MCP-10). Exports pass `format_override`, so the project's export settings stay as they are (FR-EXP-30). |
| FR-MCP-14 | Results are compact JSON: ids, states, counts, sizes, costs, and absolute paths of library files. They carry no image bytes, except from `image_view` (FR-MCP-30). |
| FR-MCP-15 | Each tool call emits `mcp:activity{tool, ok, at}` and is logged with tool, outcome and duration. The token is never logged. |
| FR-MCP-16 | `job_wait{project_id, job_id, timeout_s ≤ 60}` returns when the job's state changes, or at the timeout. The result is the iteration row: state, progress, cost, and candidates with ids, sizes, paths and statuses. `export_run` waits the same way for `export:done`, `export:failed` or `export:canceled`, up to 120 s (OQ-MCP-23). |
| FR-MCP-17 | pf-mcp sets `origin: "agent"` in one place: the adapter that dispatches every core command adds it to each input that takes it. No tool builds it, and a test checks that each submit and pick a tool makes reaches the core with it. |
| FR-MCP-18 | No wait holds the core state lock. `rgn_confirm_request` and `project_show_request` record the request under the lock, release it and wait on a condvar; `job_wait` and `export_run` wait in pf-mcp on the event sink. A test runs `_answer` and an ordinary command while a request waits. |

**Window follows** (OQ-MCP-11–14, 19–22, 29, 31; audit in [Appendix B](#appendix-b-live-preview-audit))

| ID | Requirement (testable) |
|---|---|
| FR-MCP-20 | Whatever an agent changes shows in the open window within 1 s of the core commit, without a click: a new job in the iteration tracker, selected, with live state; its candidates in the picker; star and discard; an accept as a patch layer on the canvas plus a History row; **a pick as the new base image on the canvas**; files added to `references/` or `structure/`; a new project on Home; an export's progress and result. The *gap* rows of Appendix B are closed by OQ-MCP-19–22. The reload on a foreign `head_revision` never re-applies the draft: the panel keeps what the owner typed. |
| FR-MCP-21 | `project_show{path}` asks the window to open that project through its own close guards: pending draft and mask saves are flushed, and the unsaved and export questions are asked as today. It returns `opened` with the project summary, or `refused{reason}` (`owner_cancelled`, `unsaved`, `timeout` after 30 s). The core's `project_open` and `project_close` are never exposed (OQ-MCP-11). |
| FR-MCP-22 | Status bar segment `mcp-status-agent`: hidden while off; "Agents on" with no connection; "Agent connected" while one or more connections are open. Its tooltip shows the connection count and the last tool with its time (OQ-MCP-12). |
| FR-MCP-23 | A job submitted by a tool records `origin: "agent"` on the job record. Its tracker chip shows an `agent` badge (OQ-MCP-13). |
| FR-MCP-24 | **Stepping in:** an agent's jobs, candidates and revisions are ordinary records. The owner can cancel, preview, star, discard, accept, pick or Retry them by hand. Retry fills the panel from the agent's job (FR-RGN-21, R84). The agent sees the owner's changes on its next read. |
| FR-MCP-25 | **At the same moment:** the core runs one command at a time. A submit while any job of the project is active → `job_active` with that `job_id`. Accepting or picking a candidate the owner already handled → the core's own refusal. The owner's unsent draft is never touched (FR-MCP-13). An agent action opens no window dialog, except the spend confirm (FR-MCP-41) and `project_show`'s guard questions. The window shows one dialog at a time: an agent request that arrives while any dialog is open queues and shows when it closes, still inside its own timeout, which counts from the request. |
| FR-MCP-26 | Agent actions don't go on the window's undo stack. History lists their revisions, and the owner's restore undoes them (OQ-MCP-14). There is no restore tool in v1: a restore brings back the revision's draft (FR-PRJ-23), and the window re-applies it (`region-edit/store.ts:516–530`), which would overwrite the owner's unsent prompt. |
| FR-MCP-27 | **An owner's job still being compared:** an agent submit or pick is refused with `job_pending{job_id}` while the project has a `fetched` job the agent didn't submit, because a submit closes it (`jobs.rs:351–366`) and the owner's accept would then get `repick_unavailable`. **An agent pick over patch layers** is refused with `patches_present{count}` unless it passes `drop_patches: true`; the window then shows FR-GEN-28's notice with an Undo button that restores the parent revision (OQ-MCP-31). |

**Images and masks** (OQ-MCP-15, 16)

| ID | Requirement (testable) |
|---|---|
| FR-MCP-30 | `image_view{project_id, source, max_px = 1024}` (256–2048). `source` is one of `working` (the flattened working image), `candidate{job_id, candidate_id, blended?}`, `region{rect}` (a crop at source px, then downscaled) or `file{folder, name}`. The result is one image content (JPEG q85, long side ≤ `max_px`, alpha flattened over neutral mid-grey as #60 says) plus `{width, height, scale, path}` in source px. Core command `mcp_image_get` builds it with pf-imaging's decode, resize and encode (§9). A cloud-only file is never hydrated: `not_available_offline`. |
| FR-MCP-31 | A region edit's `mask` is either `{painted: true}` or `{shapes, invert?}`. `{painted: true}` uses the mask the owner painted (the draft's `mask_id`), or returns `mask_missing` if there is none. Shapes are `rect{x, y, w, h}`, `ellipse{cx, cy, rx, ry}` and `polygon{points}`, in image px. pf-imaging rasterises them over the inner rect (white = editable, hard edges, ADR 0001 canonical, tiny-skia #32), clipped to it, and RGN writes the mask PNG in the job's `requested` commit. So no mask is ever left unreferenced (FR-PRJ-19, R7). An empty mask → `mask_empty`. |

**Spend** (OQ-MCP-17, 18)

| ID | Requirement (testable) |
|---|---|
| FR-MCP-40 | Agent submits take the same estimate → cap → threshold path as the window (FR-RGN-13–16, FR-GEN-21). Tool inputs have no confirmations field. For a submit with `origin: "agent"`, the core accepts confirmations only from a window approval (OQ-MCP-17, OQ-MCP-20). |
| FR-MCP-41 | If the estimate needs `threshold`, `unknown_cost` or `set_cap`, the window shows RGN's confirm dialog titled **Agent job** (with GEN's "New image · W × H" line where it applies), and the taskbar button flashes. The tool waits up to 120 s. Approve → the job is submitted with exactly those needs for that estimate id. The approval is used once, only by a submit carrying that estimate id, and expires at the timeout or when the spend settings change. Decline → `confirm_declined`. No answer → `confirm_timeout`, and the dialog closes. `estimate_stale` asks again, as FR-RGN-13 does. For `set_cap`, the dialog collects the cap and the threshold first, as FR-RGN-16 does (OQ-MCP-18). |
| FR-MCP-42 | `over_spend_cap` goes back to the agent with spend, estimate and cap. Only the owner raises the cap. |
| FR-MCP-43 | The provider mode is the app's own (FR-PRV-02: fake in dev and test builds, Scenario in release). No tool changes it. `app_status` reports the mode, connectivity, session spend, cap and threshold. |

**Tooling**

| ID | Requirement (testable) |
|---|---|
| FR-MCP-50 | `corepack pnpm mcp:call <tool> [json]` makes one tool call through the bridge against this worktree's dev build (`PF_DATA_DIR` from `.env.local`) and prints the JSON result. Image content is written to `.pf-dev/mcp-out/<n>-<tool>.jpg`, and that path is printed. Exit codes: 0 ok, 1 tool error, 2 `app_not_running`. |

## 7. UI/UX notes
- **Settings → Agent connections:** toggle `mcp-settings-toggle`. Status line: Off · On, no agent · N connected · Another window serves agents · Couldn't start (reason). Setup command with Copy `mcp-settings-copy` (syntax checked against `claude mcp add --help`; the owner probe runs both lines, §13):
  - installed app: `claude mcp add forge --scope user -- "<install-dir>\pocket-forge.exe" --mcp-stdio`
  - dev worktree: `claude mcp add forge-dev --scope user -e PF_DATA_DIR=<worktree>\.pf-dev\data -- "<copy-of-the-exe>" --mcp-stdio`. Never the worktree's `target\debug` exe: a running bridge locks it and `cargo build` fails (os error 5).
- **Status bar:** `mcp-status-agent` (FR-MCP-22).
- **Agent confirm:** RGN's confirm dialog with the title "Agent job" and the line "Requested by an agent". Cancel is focused (as #64), so Enter and Escape decline. `rgn-confirm-agent`.
- **Tracker:** an `agent` badge on agent chips (`rgn-tracker-agent-badge`).
- **Export panel:** an agent run shows as a non-blocking line with progress, then "Agent export: `<file>`" (`exp-panel-agent-run`).
- **States:** off; on with no agent; connected; busy (commands wait for the core lock); provider offline (tools return `offline`); job running (a submit returns `job_active`); error (tool results only, never a window toast, apart from the confirm).

```mermaid
sequenceDiagram
  participant A as Agent (Claude Code, other repo)
  participant B as Bridge (pocket-forge --mcp-stdio)
  participant E as Endpoint (in the app)
  participant C as Core
  participant W as Window
  A->>B: tools/call generate_submit
  B->>B: read <data-dir>/mcp-endpoint.json
  B->>E: loopback HTTP, Bearer token
  E->>C: gen_job_estimate, gen_job_submit
  C-->>W: rgn:job-state (the tracker shows the job)
  C-->>E: job_id
  E-->>A: result (through the bridge)
```

## 8. Data and file effects
| What | Where | Written by | Recoverable |
|---|---|---|---|
| Endpoint file | `<data-dir>/mcp-endpoint.json` (per machine, never synced) | the app at start and on toggle; temp → rename | Rewritten at each start. A stale file reads as "not running" |
| `mcp.enabled` | `<data-dir>/settings.json` (FR-PRJ-39) | `mcp_settings_set` | Falls back to off if the settings are reset |
| Job `origin` | job record, `extra.origin` (schema §4.6, add-only) | `rgn_job_submit`, `gen_job_submit` | Written once with the record |
| Agent masks | `.pforge/masks/` PNG plus manifest `masks[]`, referenced by the job | the job's `requested` commit | Like any job mask |
| Call script output | `<worktree>/.pf-dev/mcp-out/` (gitignored) | `mcp:call` | Throwaway |

All other writes come from existing core commands, with their crash safety. The endpoint keeps nothing durable. A restart loses only open connections, and any pending confirm request counts as declined.

## 9. Commands and events
**New core commands** (registry append-only, AGENTS §9)

| Command | Owner | Input → result | Errors |
|---|---|---|---|
| `mcp_settings_get` / `mcp_settings_set` | MCP | `{}` / `{enabled}` → `{enabled, serving, connections, reason?, setup_command}` | settings errors |
| `mcp_image_get` | MCP | `{project_id, source, max_px}` → `{jpeg_b64, width, height, scale, path}` (FR-MCP-30) | `project_not_open`, `unknown_id`, `not_found`, `not_available_offline`, `corrupt`, `invalid_input(max_px)` |
| `project_show_request` / `project_show_answer` | PRJ (OQ-MCP-19) | `{path}` → `opened{summary}` or `refused{reason}`. Emits `project:show-requested{request_id, path}`; the window opens the project through its guards and answers `{request_id, outcome}`. Times out after 30 s; waits without the state lock (FR-MCP-18) | `not_found`, `timeout` |
| `rgn_confirm_request` / `rgn_confirm_answer` | RGN (OQ-MCP-20) | `{estimate_id, kind: rgn \| gen}` → `approved \| declined \| timeout` (≤ 120 s). The core takes needs, cost and summary from its own estimate cache, never from the caller. Emits `rgn:confirm-requested`, `rgn:confirm-closed{request_id, outcome}`. An approval is single-use by a submit with that estimate id, and expires at the timeout or when the spend settings change. Waits without the state lock (FR-MCP-18) | `unknown_id(estimate_id)`, `timeout` |

**Amended commands** (fields are added only)

| Command | Owner | Change |
|---|---|---|
| `rgn_job_estimate`, `rgn_job_submit` | RGN (OQ-MCP-20) | `draft.mask{shapes, invert}` as an alternative to `draft.mask_id` (exactly one of them); `origin` on submit. With `origin: "agent"`, caller confirmations are ignored and only a held approval counts. New errors: `mask_empty`, `invalid_input(draft.mask)` |
| `rgn_job_submit`, `gen_job_submit`, `gen_candidate_pick` | RGN, GEN (OQ-MCP-31) | with `origin: "agent"`: `job_pending{job_id}` while a fetched job the agent didn't submit is unresolved; `gen_candidate_pick` also gets `drop_patches` and `patches_present{count}` (FR-MCP-27) |
| `gen_job_submit` | GEN (OQ-MCP-22) | `origin`, with the same confirmation rule |
| `project_get`, `project_folder_list`, `project_folder_add` | PRJ (OQ-MCP-19) | optional `project_id`, checked under the command's lock (FR-MCP-12) |
| `rgn_iterations_list`, `rgn_job_cancel`, `rgn_candidate_star`, `rgn_candidate_discard`, `rgn_candidate_accept` | RGN (OQ-MCP-20) | optional `project_id`, checked the same way (`rgn_job_cancel` today also finds jobs of projects that aren't open, `jobs.rs:49–62`) |
| `gen_candidate_pick` | GEN (OQ-MCP-22) | optional `project_id` |
| `ref_resolve` | REF (OQ-MCP-19 lists it for the gate) | optional `project_id` |
| `export_plan`, `export_start`, `export_file` | EXP (OQ-MCP-21) | optional `project_id` |

**Events**
- New: `mcp:activity{tool, ok, at}`, `mcp:status{serving, connections}` (MCP); `project:show-requested`, `project:folder-changed{project_id, folder}`, `library:changed{section}` (PRJ); `rgn:confirm-requested`, `rgn:confirm-closed` (RGN).
- Amended: `project:committed{seq, head_revision}` (PRJ). The window reloads its snapshot when `head_revision` differs from the one it holds.
- The endpoint receives every core event through a second `EventSink` next to the window's (`app/src-tauri/src/lib.rs:17`), for `job_wait` and `export_run` (OQ-MCP-23).

**Tauri layer:** the listener starts in `setup` once `Core` is managed (`app/src-tauri/src/lib.rs:509–514`) and gets the same core. `--mcp-stdio` is a branch in `main.rs` that runs the bridge before Tauri starts. The invoke registry only gains the appended commands above.

## 10. Provider interaction
N/A: the endpoint never calls the provider. Jobs run through RGN's job runner and PRV unchanged. Spend and provider mode: FR-MCP-40–43.

## 11. Edge cases
| Case | Behaviour |
|---|---|
| App not running, or Agent connections off | `app_not_running` with the hint. The next call checks again (FR-MCP-05). |
| App quits mid-call | The call ends `app_not_running`. A submitted job resumes on the next open (FR-RGN-22). A pending confirm counts as declined. |
| Crash mid-save | The endpoint writes only its endpoint file (temp → rename). Commands keep their own crash safety. A crash between an agent submit's commit and the provider submit takes FR-RGN-22's `lost` path. |
| Sync conflict, file locked | The core returns `conflict` or `locked`. The agent can't resolve it (`project_resolve_conflict` is never exposed), and the window shows its conflict view as today. |
| Offline | Estimate and submit return `offline`. Reads keep working. |
| Provider error or timeout | `job_wait` reports `failed` or `lost` as RGN records them. Nothing is resubmitted. |
| Very large image | `image_view` downscales (§12). A `region` crop above 4096² source px → `invalid_input(rect)`. |
| Corrupt or unsupported input | Shapes are clipped to the inner rect; one with no area → `mask_empty`. A `file` that isn't an image → `corrupt`. |
| Undo across the boundary | FR-MCP-26. |
| Owner switches project while the agent waits | `job_wait` returns `project_not_open`. The job keeps running (FR-RGN-35). |
| Toggle switched off mid-call | The running command completes and its commit stands. The connection closes, and the call ends `app_not_running`. |
| Read-only project | The core's `read_only` refusal. |
| A connected bridge locks the exe | Dev MCP entries point at a copy of the exe (§7). Replacing an installed exe is not the app's job: the owner's out-of-repo install script renames the running exe before copying the new one (Windows allows that), and any future installer must do the same (OQ-MCP-25). |
| Debug exe started without Vite | Its window shows an error page but MCP works. Walkthroughs use `corepack pnpm dev`. |
| Another same-user process reads the endpoint file | Accepted. It has the same trust as the user's own shell (OQ-MCP-02). |

## 12. Performance budget
- Tool overhead (bridge + transport + dispatch, not counting the command itself): p95 < 20 ms in release. The spike got six replies within ~25 ms in a debug build. The first spawn after a rebuild took ~2.3 s (research).
- `image_view`: working image at 1024 px < 500 ms for 4200×5600, ≤ 3 s at 16k; a candidate < 300 ms. Payload ≤ 400 KB at 1024 px and ≤ 1.5 MB at 2048 px; the owner probe (§13) confirms Claude Code accepts that size.
- The window follows within 1 s of the commit (FR-MCP-20).
- Endpoint idle memory < 5 MiB. `image_view` peaks no higher than EXP's compose budget.

## 13. Test plan
- **Rust unit, pf-mcp** (`fr_mcp_NN_*`): the tool table equals Appendix A, no tool reaches a "never" command, and no `REGISTRY` command is unclassified (10); `origin` on every submit and pick (17); `_answer` runs while a request waits (18); for each tool, a committed example input deserialises into the core `Input` (11); token, stale endpoint file and data-dir choice (03–06); `Origin`/`Host` refusal if a TCP listener exists (07); error mapping (11).
- **Rust unit, pf-core:** shape rasteriser goldens for rect, ellipse, polygon, invert and clipping (31); `mcp_image_get` sizes and flattening (30); confirm request, answer and timeout, and caller confirmations ignored for `origin: "agent"` (40, 41); `project:committed.head_revision`, `project:folder-changed` and `library:changed`.
- **Integration** (pf-mcp with a real `Core`, `Context::deterministic`, the fake provider, `RecordedEvents`, and a fake window that answers confirm and show requests): the full New image loop (create an empty project, show, estimate, submit, wait, view, pick, export → a file in `exports/`); a region edit with a rect mask, then accept; threshold → approve, decline, timeout; `set_cap`; `over_spend_cap`; `job_active` while the "owner's" job runs; `job_pending` for an agent submit and pick while the owner's fetched job is unresolved, then the owner's accept still succeeds; `patches_present`, then `drop_patches` and the Undo restore; an approval not reused by a second submit and voided by a spend-settings change; read-only; `app_not_running` (bridge with no endpoint file); two instances on one data dir.
- **Vitest:** the project store reloads on a foreign `head_revision` without re-applying the draft; a second agent request queues behind an open dialog; the export store shows agent runs; the agent status segment; the confirm dialog on `rgn:confirm-requested`; a show request runs the close guards.
- **Thin e2e** (mocked commands): agent confirm approve and decline; a show request while a draft is unsaved.
- **Fixtures:** generated only (KQ-22): `fixtures/gen` maps, the fake provider's cases, and `fixtures/mcp/<tool>.json` example inputs. No personal art, no real credits (§3.7).
- **Call script:** FR-MCP-50, used by the walkthrough.
- **Owner probe before the gate** ([research](../research/mcp-transport.md#owner-probe-interactive-session-still-open)): an interactive session with the app closed, then started, without `/mcp`; the installed app on the default data dir (every spike run set `PF_DATA_DIR`); both §7 setup lines as written; and the largest MCP result Claude Code accepts (a ~1.5 MB image result, for FR-MCP-30 and OQ-MCP-15).
- **Walkthrough:** [Appendix C](#appendix-c-walkthrough).

## 14. Build split
| # | Slice | Shared files (AGENTS §9) | Depends on |
|---|---|---|---|
| 1 | **Seam** (sequenced): approved dependencies; `crates/pf-mcp/` (lib, no Tauri: MCP over JSON-RPC, tool-registry adapter over `Core::dispatch`, listener, endpoint file, token, event sink, bridge client); the `--mcp-stdio` branch in `main.rs`; `mcp_settings_*` and the Settings row; endpoint start in Tauri `setup`; read-only tools `app_status`, `projects_list`, `project_get`; `scripts/mcp-call.mjs` + `mcp:call`; the example-input round-trip harness | root `Cargo.toml`, `package.json`, `app/src-tauri/Cargo.toml` + `lib.rs`, `scripts/check-crate-deps.mjs` and the AGENTS §9 layout and direction line, `.github/workflows/*` (a pf-mcp job): orchestrator only. Command registry: append | owner picks OQ-MCP-01, 06–09, 26; spike |
| 2 | **All core amendments** (sequenced): `rgn_confirm_*` + the window dialog; `mcp_image_get`; `origin`, `job_pending`, `drop_patches`; every optional `project_id` (§9); `project:committed.head_revision`, `project:folder-changed`, `library:changed`; `project_show_*` core side; `mcp:activity` | command registry (append), manifest schema (add `extra.origin`) | 1 |
| 3 | Generate tools (pf-mcp's tool table is append-only, one module per slice, as in 4 and 6): models, capabilities, helpers, references, `generate_estimate` / `_submit`, `job_wait`, `job_cancel`, `image_view`, pick, star, discard | none | 2 |
| 4 | Region-edit tools: `region_fit`, `draft.mask` shapes (rasteriser in pf-imaging, tiny-skia #32), `region_edit_estimate` / `_submit`, accept | none (RGN draft field: add only) | 2 |
| 5 | Window follows (UI only): snapshot reload on a foreign head, `project:show-requested` handling through the guards, one-dialog queue, folder and library events, agent export runs, status segment, `agent` badge, pick Undo notice | UI feature registry (append) | 2 (in parallel with 3, 4, 6) |
| 6 | Library, project, reference and export tools (pf-mcp only): `project_show`, `project_create_empty`, `project_create_from_images`, folders, revisions list, packs, export plan, run and file | none | 2 |
| 7 | Walkthrough (test agent) | none | 3–6 |

With OQ-MCP-07 A, no schema derive is needed. If B is picked, it lands alone in slice 1, before 3–6, because it touches every `Input` type.

**Dependency candidates** (OQ-MCP-26; the owner approves, none is chosen; lock-file facts from the [research](../research/mcp-transport.md#dependency-candidates-for-the-real-build-named-only-none-added)):

| Candidate | For | Needed only if |
|---|---|---|
| `rmcp` (official MCP Rust SDK) | protocol types; stdio and HTTP transports (brings `schemars`, usually `axum`) | an SDK is preferred over hand-written JSON-RPC on approved `serde_json` (the tool subset is small: initialize, tools/list, tools/call, ping) |
| `schemars` | JSON Schema derived from `Input` types | OQ-MCP-07 B (already in the lock file transitively) |
| `hyper` + `hyper-util` (server features) or `tiny_http` | a real HTTP/1.1 server (the spike's ~120 hand-rolled lines lack chunked bodies, keep-alive and timeouts) | always for OQ-MCP-01 A (`hyper` is in the lock file via `reqwest`; `tiny_http` is new) |
| `getrandom` | the token from the OS random source | always (already in the lock file; a direct dependency still needs the OK) |
| tokio feature `net` | named pipe for the bridge-to-app leg | OQ-MCP-01 B (tokio is approved, #38; a new feature needed approval before, #60) |

## 15. Open questions
| ID | Question | Options (pick in **bold**) | Blocking? | Affects |
|---|---|---|---|---|
| OQ-MCP-01 | Transport, two hops: agent → bridge, bridge → app ([proposed ADR](../architecture/adr/proposed-mcp-transport.md)) | **A. Stdio bridge → loopback HTTP on a dynamic port** (measured end to end; tools listed and a clear error while the app is down; survives restarts; no secret in Claude's config) / B. Stdio bridge → named pipe: no port at all, but tokio `net` and a rewrite, not measured / C. The app serves HTTP directly (`--transport http`): no bridge, but a fixed port and a stable token in `~/.claude.json`, and 0 tools while the app is down | Yes, slice 1 (owner accepts the ADR) | 1, FR-MCP-03–08 |
| OQ-MCP-02 | Auth, and who can read the token | **A. A per-launch Bearer token in the endpoint file in the per-user data dir; same-user processes can read it, as they can read the library** / B. No token, loopback only: any local process connects / C. The token in the OS credential store: harder to read, but a store read on every bridge call | Yes, slice 1 | 1 |
| OQ-MCP-03 | App not running; two instances on one data dir (spike OQ-MCPT-03); auto-launch | **A. `app_not_running` with a hint; the second instance doesn't take the endpoint file, warns in Settings and serves no MCP; never auto-launch** / B. Last started wins (today's spike behaviour): the agent reaches the newest window, but closing it strands the first / C. The bridge launches the app: smoother, but an outward action the owner didn't take (§3.5) | No | 1 |
| OQ-MCP-04 | Which builds expose it, default | **A. Every build, off by default, Settings toggle; `PF_MCP=1` in dev/test builds** / B. On by default: no setup click, but an open door nobody asked for / C. Dev builds only: safest, but the owner's real use runs release | No | 1, FR-MCP-02 |
| OQ-MCP-05 | Per-worktree isolation | **A. Endpoint file under `PF_DATA_DIR`; the bridge picks the instance from its own `PF_DATA_DIR` (`-e` in `claude mcp add`); no fixed port, so Vite slots are untouched** / B. One port per slot (5200 + 10 × slot + 2): works with C of OQ-MCP-01, but one config line per worktree, and collisions with stray processes | No | 1 |
| OQ-MCP-06 | Tool set | **A. A curated list (Appendix A): agent-shaped names, no confirmation fields, exposure decided per tool** / B. The whole `REGISTRY` behind an allowlist: no hand mapping, but UI-shaped inputs (`confirmations`, `draft_or_generate_only`), and every new command is a security review | Yes, slice 1 | all |
| OQ-MCP-07 | Input schemas | **A. Hand-written JSON Schema per tool in pf-mcp (tool inputs are curated shapes, not the core `Input`s), plus a test that each committed example input maps onto the core `Input`** / B. Derived with `schemars` (in the lock file transitively; a direct dependency needs the OK): no drift, but it touches every `Input` type, and the custom deserialisers (`confirmations`, `draft_or_generate_only`) don't derive cleanly / C. Generated from the TS types at build time: one source for UI and tools, but a build step in two languages | Yes, slice 1 | 1, 3–6 |
| OQ-MCP-08 | Where the endpoint lives | **A. New lib crate `crates/pf-mcp` (no Tauri dependency): `app → pf-mcp → pf-core`; the bridge is a branch in the app's `main.rs`; AGENTS §9 and `check-crate-deps.mjs` change (orchestrator)** / B. A module in `app/src-tauri`: no new edge, but logic in the thin Tauri layer, and its tests need Tauri / C. A module in pf-core: protocol and transport inside the domain crate | Yes, slice 1 | 1 |
| OQ-MCP-09 | Bridge form | **A. The app exe with `--mcp-stdio`** (measured: a GUI-subsystem exe works as a stdio server): one artifact, the tool list can't drift, but a running bridge locks the exe (dev copies, rename on reinstall) / B. A small separate `pf-mcp` exe: locks less often, but a second artifact to build, sign and ship, not built in the spike | Yes, slice 1 | 1 |
| OQ-MCP-10 | Who owns the draft | **A. Tools never write the draft; each estimate/submit carries its inputs; the owner takes over an agent job with Retry (FR-RGN-21)**; the window doesn't show an agent job's prompt, model or controls in the panel until Retry / B. A plus a `panel_fill` tool that pushes prompt, model and controls into the visible panel through a `prm:insert`-like event, applied as a normal edit: the owner sees the agent's prompt, but it bends #58's "only the user's click" (names PRM) / C. Tools call `project_put_draft`: races the panel's debounced save, and the panel doesn't re-read it (Appendix B) | No | 3, 4, FR-MCP-13 |
| OQ-MCP-11 | Switching projects | **A. `project_show`: the window opens it through its own guards, and the tool waits for the outcome** / B. The core opens it and emits `project:opened`; the window follows: simpler, but UI-side pending saves (no `project_id` on `project_put_draft`, `commands.rs:909`) could land in the wrong project / C. No switching: the agent works only on the open project | No | 5, 6 |
| OQ-MCP-12 | Agent indicator | **A. A status bar segment with a tooltip (FR-MCP-22)** / B. None: less UI, but the owner can't tell an agent is connected / C. A segment plus an activity log panel: full trace, more UI | No | 5 |
| OQ-MCP-13 | Mark agent jobs | **A. `extra.origin: "agent"` on the job record + `agent` badge on the chip** / B. No mark: no schema change, but the owner can't tell whose job it is | No | 2, 5 |
| OQ-MCP-14 | Undo for agent actions | **A. Not on the window's undo stack; History restore undoes them** / B. Push undo entries from core events: Ctrl+Z undoes the agent too, but the owner's Ctrl+Z can then undo work they never saw | No | 5 |
| OQ-MCP-15 | How the agent sees images | **A. `image_view` returns a downscaled JPEG in the result (≤ 1024 px by default) plus the path** / B. Paths only; the agent opens files itself: no payload, but every read outside its repo asks for permission / C. Full-size inline: exact, but too big for an agent's context | No | 3, 4 |
| OQ-MCP-16 | How the agent gives a mask | **A. The painted mask or shapes (rect, ellipse, polygon), rasterised by the core inside the submit commit** / B. A plus a PNG path: free-form masks, but one more file-reading path to check / C. Raw bytes like `edt_mask_submit`: no new code, but that points the draft at the mask (R7) and the editor wouldn't show it | No | 4 |
| OQ-MCP-17 | Over the threshold or unknown cost | **A. The window shows the confirm dialog; the rule is in the core (approval held per estimate id; caller confirmations ignored for `origin: "agent"`)** / B. Refused; the agent asks the owner to change the threshold: no window prompt, but blocks every dear job / C. The agent confirms: never, since FR-RGN-15 would be self-approved | No | 2 |
| OQ-MCP-18 | No cap or threshold set yet | **A. The same window dialog collects both (FR-RGN-16)** / B. Refused with `set_cap`; the owner sets them in Settings: simpler, but one more trip | No | 2 |
| OQ-MCP-19 | PRJ amendments (names [asset-project](asset-project.md)) | **A. Accept:** `project:committed.head_revision` and a snapshot reload on a foreign head; `project:folder-changed`; `library:changed`; `project_show_request` / `_answer`; `extra.origin` in schema §4.6; optional `project_id` on `project_get`, `project_folder_list` / `_add` (and REF's `ref_resolve`); `mcp.enabled` in the settings file (FR-PRJ-39) / B. Keep PRJ as is: pick, folders, Home and switching stay invisible to the window | Yes, slice 2 | PRJ, REF, 2, 5 |
| OQ-MCP-20 | RGN amendments (names [region-edit](region-edit.md)) | **A. Accept:** `rgn_confirm_request` / `_answer` and the Agent job dialog; `draft.mask{shapes}`; `origin` and the confirmation rule; optional `project_id` on iterations, cancel and candidate commands; the `agent` badge / B. Keep RGN as is: no spend confirm for agents (B of OQ-MCP-17) and raw masks only | Yes, slices 2, 4 | RGN, 2, 4 |
| OQ-MCP-21 | EXP amendments (names [export](export.md)) | **A. The Export panel shows exports another caller started (progress, result line); optional `project_id` on `export_plan`, `export_start`, `export_file`** / B. Only a file appears in `exports/` | No | EXP, 5 |
| OQ-MCP-22 | GEN amendment (names [new-asset-generation](new-asset-generation.md)) | **A. `origin` on `gen_job_submit`, with the same rule; the dialog line "New image · W × H" for agent jobs** / B. GEN agent jobs aren't marked | No | GEN, 3 |
| OQ-MCP-23 | How `job_wait` and `export_run` wait | **A. The endpoint gets core events through a second sink next to the window's** / B. Poll `rgn_iterations_list`: no Tauri-layer change, but exports have no status command, so a new one is needed | No | 1, 3, 6 |
| OQ-MCP-24 | Glossary (names [glossary](../glossary.md); the proposed ADR uses the same terms) | **A. Add *Agent* (a program outside the app that drives it through the MCP endpoint), *MCP endpoint*, *Tool*, *Bridge*, *Endpoint file*** / B. *External agent* instead of *Agent*: avoids the dev "agents" of AGENTS.md, but longer everywhere | No | glossary |
| OQ-MCP-25 | Orchestrator files | **A. The orchestrator updates the feature-tiers row, the specs index, the AGENTS §9 layout, direction line, env vars (`PF_MCP`) and commands (`mcp:call`), and `check-crate-deps.mjs` at the gate; the out-of-repo install script learns to rename a running exe** / B. The seam builder proposes them in its branch | No | 1 |
| OQ-MCP-26 | Dependencies (§14 table) | **The owner's call (AGENTS §3.5); no agent pick.** SDK vs hand-written JSON-RPC: less protocol code vs one fewer dependency to track; ADR 0001 notes `rmcp` was 0.x with no stability promise | Yes, slice 1 | 1 |
| OQ-MCP-27 | Several connections at once | **A. Allowed; the core runs one command at a time; the segment shows the count** / B. One at a time (`endpoint_busy`): simpler, but a reconnecting Claude Code session may be locked out by its own stale connection | No | 1 |
| OQ-MCP-28 | Export destination | **A. `exports/` only; the agent copies the file with its own tools** / B. Any path (`dest`, like Save as): one step fewer, but the app then writes outside the library at an agent's request | No | 6 |
| OQ-MCP-29 | A new agent job grabs the window's selection (FR-RGN-40, `store.ts:621`) | **A. Keep: the newest job selects itself, which is the live preview** / B. Don't move the selection while the owner previews another iteration: calmer, but agent results go unnoticed | No | 5 |
| OQ-MCP-30 | Does a listener inside the app conflict with #3 ("no separately managed localhost server")? | **A. No conflict: it lives and dies with the app, and the user sets up or manages nothing; loopback-only, the token and the `Origin` refusal bound the surface** (the ADR's reading) / B. It conflicts: switch to a named pipe (OQ-MCP-01 B), which still listens but on no port, at the cost of a rewrite | Yes, slice 1 | #3, 1 |
| OQ-MCP-31 | Agent submit or pick vs the owner's work (names [region-edit](region-edit.md), [new-asset-generation](new-asset-generation.md)) | **A. With `origin: "agent"`: `job_pending` while a fetched job the agent didn't submit is unresolved; pick over patch layers needs `drop_patches: true` and the window offers Undo (FR-MCP-27)** / B. As today: the agent's submit closes the owner's fetched job (no accept after) and its pick drops patch layers with no undo entry in the window / C. Refuse every agent pick while patch layers exist: safest, but the agent can never replace a patched image | Yes, slice 2 | RGN, GEN, 2 |
| OQ-MCP-32 | Agent jobs below the threshold reach the provider with no owner click (#23; #58's click clause is about the prompt chat) | **A. #66 covers agent jobs: the estimate goes to the agent, and the cost shows on the job's chip and in session spend** / B. Every agent job asks in the window: full control, but the agent can't iterate while the owner is away / C. A separate, lower agent threshold in Settings: finer control, one more setting | No (owner question) | #23, #66 |
| OQ-MCP-33 | Tools beyond #66's list: `project_create_from_images`, `project_folder_add`, `export_file` | **A. Include: each copies in or writes into the library only (#16), and they make the VTT round trip work** / B. Leave them out of v1: tighter scope, but the agent can't bring a sketch or reference in from its repo | No (owner question) | 6 |

## Appendix A: tools
| Tool | Core commands | Notes |
|---|---|---|
| `app_status` | `app_info`, `provider_status`, `provider_balance`, `rgn_spend_get`, `project_get` | mode, connectivity, balance, spend, cap, threshold, open project |
| `projects_list{section}` | `library_list_projects` | name, path, kind, thumbnail path |
| `project_get{project_id}` | `project_get` | layers, head revision, size, active job, draft summary (read only) |
| `project_show{path}` | `project_show_request` | FR-MCP-21 |
| `project_create_empty{section, name?}` | `gen_project_suggest_name`, `gen_project_create` | "No image yet" project (FR-GEN-03) |
| `project_create_from_images{section, paths}` | `project_create` | copies in; originals untouched (#16); OQ-MCP-33 |
| `project_folder_list` / `_add{project_id, folder, paths?}` | `project_folder_list`, `project_folder_add` | `references` and `structure` only; copies in; `_add` per OQ-MCP-33 |
| `revisions_list{project_id}` | `project_list_revisions` | read only; no restore tool in v1 (FR-MCP-26) |
| `iterations_list{project_id}` | `rgn_iterations_list` | |
| `models_list{operation}` / `model_capabilities{model_id}` | `provider_list_models`, `provider_get_capabilities` | |
| `prompt_helpers_list{kind}` | `prm_helpers_list` | read only |
| `references_list{project_id, model_id, references?}` | `ref_list_packs`, `ref_resolve` | |
| `generate_estimate{project_id, draft}` | `gen_size_fit`, `gen_controls_evaluate`, `prm_compose_preview`, `gen_job_estimate` | estimate id, cost, needs, final prompt, size notices |
| `generate_submit{project_id, draft, estimate_id}` | `gen_job_submit` (+ `rgn_confirm_request`) | FR-MCP-40, 41 |
| `region_fit{project_id, inner, margin?}` | `rgn_region_fit` | |
| `region_edit_estimate{project_id, draft}` | `rgn_controls_evaluate`, `prm_compose_preview`, `rgn_job_estimate` | `draft.mask` per FR-MCP-31 |
| `region_edit_submit{project_id, draft, estimate_id}` | `rgn_job_submit` (+ `rgn_confirm_request`) | |
| `job_wait` / `job_cancel{project_id, job_id}` | iteration rows via events (OQ-MCP-23), `rgn_job_cancel` | FR-MCP-16 |
| `image_view{project_id, source, max_px?}` | `mcp_image_get` | FR-MCP-30 |
| `candidate_star` / `_discard{project_id, job_id, candidate_id}` | `rgn_candidate_star`, `rgn_candidate_discard` | |
| `candidate_accept{project_id, job_id, candidate_id, blend?}` | `rgn_candidate_accept` | region edit |
| `candidate_pick{project_id, job_id, candidate_id, drop_patches?}` | `gen_candidate_pick` | New image; FR-MCP-27 |
| `export_plan` / `export_run{project_id, settings}` | `export_plan`, `export_start` (`format_override`, no `dest`) | writes `exports/` (OQ-MCP-28) |
| `export_file{project_id, source, format}` | `export_file` (`dest: exports`) | OQ-MCP-33 |

**Never exposed**

| Commands | Why |
|---|---|
| `provider_credentials_*`, `provider_settings_set`, `provider_test_connection` | Credentials and provider settings stay with the owner; the secret never leaves the core (#14, ADR 0001) |
| `rgn_spend_set`, `rgn_blend_instruction_set`, `prm_helpers_save` / `_reset`, `export_set_settings`, `export_save_default`, `library_set_roots`, `mcp_settings_set` | Settings are the owner's (FR-MCP-13) |
| `project_open`, `project_close`, `project_put_draft`, `project_save_revision`, `project_restore_revision`, `edt_mask_submit` | Window-owned state (OQ-MCP-10, 11, 16); a restore re-applies its draft over the owner's (FR-MCP-26) |
| `rgn_confirm_answer`, `project_show_answer`, `mcp_settings_get` | The window's answers; an agent answering its own confirm would approve its own spend (FR-MCP-40) |
| `project_delete`, `project_rename`, `library_trash_*`, `project_trash_*`, `ref_pack_*` writes, `ref_trash_*`, `rgn_iteration_discard_all*`, `rgn_job_discard_rest`, `project_resolve_conflict` | Destructive or bulk; the owner does these (§3.5) |
| `prm_chat_*`, `prm_context_*` | The prompt chat is the app's own AI (#58); the agent stays outside it |
| `provider_fake_set_case`, `prm_chat_fake_set_case` | Test seams; walkthroughs use `PF_FAKE_CASE` |

**Not in v1:** every other `REGISTRY` command (shell, clipboard, window-only previews, retries and fetch-again, conflict and disk views, settings reads). pf-mcp keeps them as an explicit list, so FR-MCP-10's test catches any command in no list. Tools for them can be added later (append-only).

## Appendix B: live-preview audit
PRJ's store writes all go through `commit` (`crates/pf-core/src/project/store.rs`), which emits `project:committed` at its end (`crates/pf-core/src/project.rs:875`), and the Tauri layer forwards every core event to the window (`app/src-tauri/src/lib.rs:17–25`). Paths below are relative to `app/src/` unless they start with `crates/`.

| State an agent could change | The window follows… | Evidence | Gap → fix |
|---|---|---|---|
| Open project (open, close, switch) | its own invoke result only; `project_open` emits nothing the project store hears (only `prm:chat-context` for the chat panel) | `crates/pf-core/src/commands.rs:771–800`; `store/project.ts:151–190` | **Gap** → never expose; `project_show` (OQ-MCP-11, 19) |
| Snapshot (base image, read-only, warnings) | its own results; a commit updates the save state only | `store/project.ts:155–166`; `features/region-edit/store.ts:879` ("isn't refetched on commit") | **Gap** for a pick → reload on a foreign head (OQ-MCP-19) |
| Canvas patch layers | a core event: refetch on every commit | `features/editor/EditorCanvas.tsx:202–216` | — |
| Base image on canvas | the snapshot's `original_image_id` | `features/editor/EditorCanvas.tsx:127, 160–180`; `features/region-edit/store.ts:879–880` | **Gap** → the same reload |
| Region edit draft (prompt, model, controls, seed, helpers, refs) | its own state; re-applied after any new head with reason `restore` | `features/region-edit/store.ts:510–531` | By design (FR-MCP-13); hence no restore tool (FR-MCP-26) |
| Region and mask in the editor | loaded at open or region restore; a commit only retries the sync | `features/editor/useMaskTools.tsx:96, 135–160` | By design (FR-MCP-31) |
| New image draft | its own state; a commit reloads only the last result size | `features/new-asset-generation/store.ts:530–540` | By design |
| Jobs and status | a core event: `rgn:job-state` → tracker refresh; a new job selects itself | `features/region-edit/store.ts:1019–1036, 621`; `crates/pf-core/src/region_edit/runner.rs:290` | — (OQ-MCP-29) |
| Candidates | a core event: `rgn:candidate-ready` → snapshot refetch, picker sync | `features/region-edit/store.ts:1037, 510–535` | — |
| Star, discard, accept | a core event: commit → refresh project and iterations | `features/region-edit/store.ts:1048–1051` | — |
| Undo stack | its own results only | `features/region-edit/store.ts:864–865` | By design (OQ-MCP-14) |
| History, Results, Storage | a core event: `revision` bump on commit | `store/project.ts:146, 155–166`; `features/project/ProjectPanel.tsx:306–308` | — |
| Project folders | window focus, ⟳ or its own Add | `features/project/ProjectPanel.tsx:74`; `store/project.ts:464–466` | **Gap** → `project:folder-changed` (OQ-MCP-19) |
| Home grid | thumbnail events only | `features/library/store.ts:68` | **Gap** → `library:changed` (OQ-MCP-19) |
| Exports | its own run only; other callers' events are dropped | `features/export/store.ts:149–153, 207–224` | **Gap** → show agent runs (OQ-MCP-21) |
| Export settings | partly (canvas px per square) | `features/editor/EditorCanvas.tsx:260` | By design: agents use `format_override` |
| Reference packs | a core event | `features/references/store.ts:81–83` | — |
| Session spend | a core event: `rgn:spend` | `features/provider/store.ts:67`; `features/region-edit/store.ts:1043` | — |
| Helpers, blend instruction | a core event | `features/prompt-helper/store.ts:32`; `features/region-edit/store.ts:1053` | Not writable by tools |
| Region edit / New image tab | UI-only state | `shared/generateTabs.ts:39–74` | Not exposed; agent jobs show in the shared tracker (FR-RGN-40) |
| Spend confirm | the caller supplies confirmations | `crates/pf-core/src/region_edit/jobs.rs:66–82`; `crates/pf-core/src/region_edit/spend.rs:63–70` | **Gap** → window approval (OQ-MCP-17, 20) |

**Result:** jobs, candidates, star, discard, accept, History, packs and spend already follow core events. The open project, the base image after a pick, project folders, Home and exports don't. The draft, mask, region and undo stack are window-owned and stay that way by design.

## Appendix C: walkthrough
`corepack pnpm dev` (the UI needs Vite), fake provider, `PF_DATA_DIR=.pf-dev/data`, `PF_LIBRARY_DIR=.pf-dev/library`, `PF_SHELL_LOG=.pf-dev/shell.log`, `PF_MCP=1`. Calls go through `corepack pnpm mcp:call`, which runs the bridge from a copy of the exe. The test agent screenshots the window over CDP after each step and drives the window through real webview input only.

| # | Step | Expected |
|---|---|---|
| 1 | `mcp:call app_status` with the app closed; then launch | Exit 2 `app_not_running`; after launch: mode `fake`, no project; the `mcp-status-agent` tooltip names `app_status` as the last tool with its time |
| 2 | `project_create_empty {section: maps, name: Crypt}` | Home shows the Crypt card without a click |
| 3 | `project_show` Crypt | The window opens Crypt |
| 4 | `generate_estimate`, then `generate_submit` (threshold above the fake cost) | A `new image` chip with the `agent` badge, live progress, selected |
| 5 | `job_wait`, then `image_view` of candidate 2 | Candidates in the picker; a JPEG ≤ 1024 px in `.pf-dev/mcp-out/` |
| 6 | `candidate_pick` candidate 2 | The canvas shows the new base image; a History row |
| 7 | `region_fit`, then `region_edit_submit` with a rect mask | A region edit chip with the badge; the owner's painted mask and prompt are unchanged |
| 8 | The owner accepts candidate 1 in the window; then the agent tries `candidate_accept` candidate 3 | The patch is on the canvas; the agent gets the core's refusal |
| 9 | Set the threshold below the fake cost by hand; `generate_submit`; click Decline; repeat and Approve | The "Agent job" dialog; `confirm_declined`; then the job runs |
| 10 | The owner clicks Retry on the agent's chip | The panel fills from the agent's job |
| 11 | `export_run` at 70 px per square | Progress and the result line in the Export panel; the file in `exports/`; settings unchanged |
| 12 | Switch the toggle off; call `app_status` | Exit 2; the segment is hidden |
