---
feature: mcp-endpoint
prefix: MCP
owner: spec-mcp-endpoint
status: complete   # unclaimed → claimed → draft → in-review → complete (owner only)
depends_on: [asset-project, region-edit, new-asset-generation, provider, reference-packs, prompt-helper, editor-canvas, export]
---

# MCP endpoint

## 1. Summary
The running app offers an **MCP endpoint**. An external **agent** (Claude Code in another repo) uses its **tools** to list projects, run New image and Region edit jobs, look at candidates, pick or accept one and export. The open window shows each step as it happens, and the owner can step in at any point (#36, #66). The app stays AI-free apart from #58: the agent runs outside the app, and every tool adapts existing core commands through `Core::dispatch` ([ADR 0002](../architecture/adr/0002-desktop-stack.md), AGENTS §9). Transport, discovery and auth follow [ADR 0005](../architecture/adr/0005-mcp-transport.md) (accepted, #67) and the [research](../research/mcp-transport.md). *Agent*, *MCP endpoint*, *tool*, *bridge* and *endpoint file* are [glossary](../glossary.md) terms. The gate answers are applied (#67, D1 = A, D2 = A+); the PRJ, RGN, EXP, GEN, REF and schema amendments are written in those docs (FR-PRJ-60–65, FR-RGN-47–54, FR-EXP-34–35, FR-GEN-37–39, FR-REF-30, schema §4.6 and §5).

## 2. Scope
Tier **A** ([feature-tiers](../feature-tiers.md), row "MCP endpoint", #36), started ahead of the rest of tier A by #66. #66 is the owner's OK that AGENTS §3.3 asks for. The tiers row and the specs index were updated at the gate (OQ-MCP-25, #67).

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
| FR-MCP-07 | The listener binds `127.0.0.1` only. It refuses (403) any request that has an `Origin` header, or a `Host` other than `127.0.0.1:<port>` or `localhost:<port>`. It serves no SSE (GET → 405). Before it refuses a request, here or for FR-MCP-04, it reads and drops the rest of the body, up to 16 MiB and 2 s, so the client gets the answer and not a connection reset. |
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
| FR-MCP-17 | pf-mcp sets `origin: "agent"` in one place: the adapter that dispatches every core command adds it to each input that takes it. No tool builds it, and a test checks that each submit, pick and cancel a tool makes reaches the core with it. |
| FR-MCP-18 | No wait holds the core state lock. `rgn_confirm_request` and `project_show_request` record the request under the lock, release it and wait on a condvar; `job_wait` and `export_run` wait in pf-mcp on the event sink. A test runs `_answer` and an ordinary command while a request waits. |

**Window follows** (OQ-MCP-11–14, 19–22, 29, 31; audit in [Appendix B](#appendix-b-live-preview-audit))

| ID | Requirement (testable) |
|---|---|
| FR-MCP-20 | Whatever an agent changes shows in the open window within 1 s of the core commit, without a click: a new job in the iteration tracker, selected, with live state; its candidates in the picker; star and discard; an accept as a patch layer on the canvas plus a History row; **a pick as the new base image on the canvas**; files added to `references/` or `structure/`; a new project on Home; an export's progress and result. The *gap* rows of Appendix B are closed by OQ-MCP-19–22 (FR-PRJ-60–62, FR-EXP-34). The reload on a foreign `head_revision` never re-applies the draft, whatever the revision's reason: the panel keeps what the owner typed (FR-PRJ-60). |
| FR-MCP-21 | `project_show{path}` asks the window to open that project through its own close guards: pending draft and mask saves are flushed, and the unsaved and export questions are asked as today. It returns `opened` with the project summary, or `refused{reason}` (`owner_cancelled`, `unsaved`, `timeout` after 30 s). The core's `project_open` and `project_close` are never exposed (OQ-MCP-11). |
| FR-MCP-22 | Status bar segment `mcp-status-agent`: hidden while off; "Agents on" with no connection; "Agent connected" while one or more connections are open. Its tooltip shows the connection count and the last tool with its time (OQ-MCP-12). |
| FR-MCP-23 | A job submitted by a tool records `origin: "agent"` on the job record. Its tracker chip shows an `agent` badge (OQ-MCP-13). |
| FR-MCP-24 | **Stepping in:** an agent's jobs, candidates and revisions are ordinary records. The owner can cancel, preview, star, discard, accept, pick or Retry them by hand. Retry fills the panel from the agent's job (FR-RGN-21, R84). The agent sees the owner's changes on its next read. |
| FR-MCP-25 | **At the same moment:** the core runs one command at a time. A submit while any job of the project is active → `job_active` with that `job_id`. Accepting or picking a candidate the owner already handled → the core's own refusal. The owner's unsent draft is never touched (FR-MCP-13). An agent action opens no window dialog, except the spend confirm (FR-MCP-41) and `project_show`'s guard questions. The window shows one dialog at a time: an agent request that arrives while any dialog is open queues and shows when it closes, still inside its own timeout, which counts from the request. |
| FR-MCP-26 | Agent actions don't go on the window's undo stack. History lists their revisions, and the owner's restore undoes them (OQ-MCP-14). There is no restore tool in v1: a restore brings back the revision's draft (FR-PRJ-23), and the window re-applies it (`applyRestoredDraft` in `region-edit/store.ts`), which would overwrite the owner's unsent prompt. |
| FR-MCP-27 | **An owner's job still being compared:** an agent submit or pick is refused with `job_pending{job_id}` while the project has a `fetched` job the agent didn't submit, because a submit closes it (`jobs.rs:351–366`) and the owner's accept would then get `repick_unavailable`. **An agent pick over patch layers** is refused with `patches_present{count}` unless it passes `drop_patches: true`; the window then shows FR-GEN-28's notice with an Undo button that restores the parent revision (OQ-MCP-31). **Known limit (#67):** the agent's own `fetched` job doesn't block it, so its next submit closes that job even while the owner is comparing its candidates; the owner can't accept from it afterwards, and the results stay in `results/` (FR-RGN-28). An owner who wants one tells the agent to wait. |
| FR-MCP-28 | **Cancel:** `job_cancel` cancels only jobs with `origin: "agent"`. Any other job → `not_agent_job{job_id}`, and the job runs on (#67). The owner cancels any job by hand (FR-MCP-24). |
| FR-MCP-29 | **The agent's request, read-only (D2 = A+, #67):** an agent job's chip tooltip in the iteration tracker and its iteration in PRJ's Results list show "Final prompt (as sent)", the model and the sent controls, read-only (`rgn-tracker-agent-prompt`, `prj-results-agent-prompt`). Nothing of it is written to the panel or the draft (FR-MCP-13); Retry takes it over (FR-RGN-21, FR-MCP-24). Owner jobs show no such block (FR-RGN-53, FR-PRJ-65). |

**Images and masks** (OQ-MCP-15, 16)

| ID | Requirement (testable) |
|---|---|
| FR-MCP-30 | `image_view{project_id, source, max_px = 1024}` (256–2048). `source` is a flat `{kind, …}` (R128): `{kind: "working"}` (the flattened working image), `{kind: "candidate", job_id, candidate_id, blended?}`, `{kind: "region", rect}` (a crop at source px, then downscaled) or `{kind: "file", folder, name}`. The result is one image content (JPEG q85, long side ≤ `max_px`, alpha flattened over neutral mid-grey as #60 says) plus `{width, height, scale, path}` in source px. Core command `mcp_image_get` builds it with pf-imaging's decode, resize and encode (§9). A cloud-only file is never hydrated: `not_available_offline`. Claude Code accepts 2048 but shows images above about 1932 px downscaled, with its own coordinate factor on top of `scale` (R133). |
| FR-MCP-31 | A region edit's `mask` is either `{painted: true}` or `{shapes, invert?}`. `{painted: true}` uses the mask the owner painted (the draft's `mask_id`), or returns `mask_missing` if there is none (a pf-mcp error, not a core one, R124). Shapes are `rect{x, y, w, h}`, `ellipse{cx, cy, rx, ry}` and `polygon{points}`, in image px. pf-imaging rasterises them over the inner rect (white = editable, hard edges, ADR 0001 canonical, tiny-skia #32), clipped to it, and RGN writes the mask PNG in the job's `requested` commit. So no mask is ever left unreferenced (FR-PRJ-19, R7). An empty mask → `mask_empty`. |

**Spend** (OQ-MCP-17, 18)

| ID | Requirement (testable) |
|---|---|
| FR-MCP-40 | **Same rules as the owner (D1 = A, #67):** agent submits take the same estimate → cap → threshold path as the window (FR-RGN-13–16, FR-GEN-21). A job that needs no confirmation under FR-RGN-15 and FR-RGN-16 runs without a dialog, and its cost shows on its chip and in session spend (FR-RGN-14, 18). Tool inputs have no confirmations field. For a submit with `origin: "agent"`, the core ignores the caller's confirmations and accepts only a window approval (OQ-MCP-17, OQ-MCP-20, FR-RGN-47). |
| FR-MCP-41 | If the estimate needs `threshold`, `unknown_cost` or `set_cap`, the window shows RGN's confirm dialog titled **Agent job** (with GEN's "New image · W × H" line where it applies), and the taskbar button flashes. The tool waits up to 120 s. Approve → the job is submitted with exactly those needs for that estimate id. The approval is used once, only by a submit carrying that estimate id, and expires at the timeout or when the spend settings change. Decline → `confirm_declined`. No answer → `confirm_timeout`, and the dialog closes. `estimate_stale` asks again, as FR-RGN-13 does. For `set_cap`, the dialog collects the cap and the threshold first, as FR-RGN-16 does (OQ-MCP-18); the approval is recorded after that spend-settings write, so the change it makes doesn't void it (#67, FR-RGN-48). |
| FR-MCP-42 | `over_spend_cap` goes back to the agent with spend, estimate and cap. Only the owner raises the cap. |
| FR-MCP-43 | The provider mode is the app's own (FR-PRV-02: fake in dev and test builds, Scenario in release). No tool changes it. `app_status` reports the mode, connectivity, session spend, cap and threshold. |

**Tooling**

| ID | Requirement (testable) |
|---|---|
| FR-MCP-50 | `corepack pnpm mcp:call <tool> [json]` makes one tool call through the bridge against this worktree's dev build (`PF_DATA_DIR` from `.env.local`) and prints the JSON result. Image content is written to `.pf-dev/mcp-out/<n>-<tool>.jpg`, and that path is printed. Exit codes: 0 ok, 1 tool error, 2 `app_not_running`. |

## 7. UI/UX notes
- **Settings → Agent connections:** toggle `mcp-settings-toggle`. Status line: Off · On, no agent · N connected · Another window serves agents · Couldn't start (reason). Setup command with Copy `mcp-settings-copy` (syntax checked against `claude mcp add --help`; the owner's final check runs both lines with the real build, Appendix C step 13):
  - installed app: `claude mcp add forge --scope user -- "<install-dir>\pocket-forge.exe" --mcp-stdio`
  - dev worktree: `claude mcp add forge-dev --scope user -e PF_DATA_DIR=<worktree>\.pf-dev\data -- "<worktree>\.pf-dev\mcp-bridge\pocket-forge.exe" --mcp-stdio`, the bridge copy the dev build makes when its endpoint starts (R136). Never the worktree's `target\debug` exe: a running bridge locks it and `cargo build` fails (os error 5).
- **Status bar:** `mcp-status-agent` (FR-MCP-22).
- **Agent confirm:** RGN's confirm dialog with the title "Agent job" and the line "Requested by an agent". Cancel is focused (as #64), so Enter and Escape decline. `rgn-confirm-agent`.
- **Tracker:** an `agent` badge on agent chips (`rgn-tracker-agent-badge`); the chip tooltip adds the read-only request (`rgn-tracker-agent-prompt`, FR-MCP-29). PRJ's Results list shows the same block on an opened agent iteration (`prj-results-agent-prompt`). An agent pick over patch layers shows FR-GEN-28's notice with Undo (`gen-pick-undo`, FR-GEN-38).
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
| `mcp.enabled` | `<data-dir>/settings.json`, section `mcp` (FR-PRJ-64, schema §5) | `mcp_settings_set` | Falls back to off if the settings are reset |
| Job `origin` | job record, `extra.origin` in the core, a top-level `origin` in `job.json` (schema §4.6, add-only) | `rgn_job_submit`, `gen_job_submit` | Written once with the record |
| Agent masks | `.pforge/masks/` PNG plus manifest `masks[]`, referenced by the job | the job's `requested` commit | Like any job mask |
| Call script output | `<worktree>/.pf-dev/mcp-out/` (gitignored) | `mcp:call` | Throwaway |

All other writes come from existing core commands, with their crash safety. The endpoint keeps nothing durable. A restart loses only open connections, and any pending confirm request counts as declined.

## 9. Commands and events
**New core commands** (registry append-only, AGENTS §9)

| Command | Owner | Input → result | Errors |
|---|---|---|---|
| `mcp_settings_get` / `mcp_settings_set` | MCP | `{}` / `{enabled}` → `{enabled, serving, connections, reason?, setup_command}` | settings errors |
| `mcp_image_get` | MCP | `{project_id, source, max_px}` → `{jpeg_b64, width, height, scale, path}` (FR-MCP-30) | `project_not_open` (the only code for a project that isn't open, FR-MCP-12), `unknown_id(job_id \| candidate_id)`, `not_found`, `not_available_offline`, `corrupt`, `invalid_input(max_px)` |
| `project_show_request` / `project_show_answer` | PRJ (OQ-MCP-19, FR-PRJ-62) | `{path}` → `opened{summary}` or `refused{reason}`. Emits `project:show-requested{request_id, path}`; the window opens the project through its guards and answers `{request_id, outcome}`. Times out after 30 s; waits without the state lock (FR-MCP-18) | `not_found`, `timeout` |
| `rgn_confirm_request` / `rgn_confirm_answer` | RGN (OQ-MCP-20, FR-RGN-48) | `{estimate_id, kind: rgn \| gen}` → `approved \| declined \| timeout` (≤ 120 s). The core takes needs, cost and summary from its own estimate cache, never from the caller. Emits `rgn:confirm-requested`, `rgn:confirm-closed{request_id, outcome}`. An approval is single-use by a submit with that estimate id, and expires at the timeout or when the spend settings change; a `set_cap` approval is recorded after the dialog's own spend write. Waits without the state lock (FR-MCP-18) | `unknown_id(estimate_id)`, `timeout` |

**Amended commands** (fields are added only)

| Command | Owner | Change |
|---|---|---|
| `rgn_job_estimate`, `rgn_job_submit` | RGN (OQ-MCP-20, FR-RGN-47, 51) | `draft.mask{shapes, invert}` as an alternative to `draft.mask_id` (exactly one of them); `origin` on submit. With `origin: "agent"`, caller confirmations are ignored and only a held approval counts. Output of `rgn_job_estimate` gains `final_prompt`, as sent (R127). New errors: `mask_empty`, `invalid_input(draft.mask)` |
| `rgn_job_submit`, `gen_job_submit`, `gen_candidate_pick` | RGN, GEN (OQ-MCP-31, FR-RGN-50, FR-GEN-37, 38) | with `origin: "agent"`: `job_pending{job_id}` while a fetched job the agent didn't submit is unresolved; `gen_candidate_pick` also gets `origin`, `drop_patches` and `patches_present{count}` (FR-MCP-27) |
| `rgn_job_cancel` | RGN (#67, FR-RGN-50) | `origin`; with `origin: "agent"`, a job without `origin: "agent"` → `not_agent_job{job_id}` (FR-MCP-28) |
| `gen_job_submit` | GEN (OQ-MCP-22, FR-GEN-37) | `origin`, with the same confirmation rule |
| `project_get`, `project_folder_list`, `project_folder_add`, `project_list_revisions` | PRJ (OQ-MCP-19, FR-PRJ-63) | optional `project_id`, checked under the command's lock (FR-MCP-12); `project_folder_add` then copies without the lock, only into that project's folder (FR-PRJ-71) |
| `rgn_iterations_list`, `rgn_job_cancel`, `rgn_candidate_star`, `rgn_candidate_discard`, `rgn_candidate_accept` | RGN (OQ-MCP-20, FR-RGN-54) | optional `project_id`, checked the same way (`rgn_job_cancel` today also finds jobs of projects that aren't open, `jobs.rs:49–62`) |
| `rgn_iterations_list` | RGN (FR-RGN-52, 53) | rows gain `origin`, and `request{final_prompt, model_id, controls}` on agent jobs (null otherwise) for FR-MCP-29 |
| `gen_candidate_pick` | GEN (OQ-MCP-22, FR-GEN-38) | optional `project_id` |
| `ref_resolve` | REF (OQ-MCP-19, FR-REF-30) | optional `project_id` |
| `export_plan`, `export_start`, `export_file` | EXP (OQ-MCP-21, FR-EXP-35) | optional `project_id` |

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
| The owner compares an agent's fetched job; the agent submits again | Known limit (#67): the submit closes the agent's job, the owner's accept then gets `repick_unavailable`, and the candidates stay in `results/` (FR-MCP-27). |
| The agent tries to cancel the owner's job | `not_agent_job`; the job runs on (FR-MCP-28). |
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
- **Rust unit, pf-mcp** (`fr_mcp_NN_*`): the tool table equals Appendix A, no tool reaches a "never" command, and no `REGISTRY` command is unclassified (10); `origin` on every submit, pick and cancel (17); `_answer` runs while a request waits (18); for each tool, a committed example input deserialises into the core `Input` (11); token, stale endpoint file and data-dir choice (03–06); `Origin`/`Host` refusal if a TCP listener exists (07); error mapping (11).
- **Rust unit, pf-core:** shape rasteriser goldens for rect, ellipse, polygon, invert and clipping (31); `mcp_image_get` sizes and flattening (30); confirm request, answer and timeout, and caller confirmations ignored for `origin: "agent"` (40, 41); `project:committed.head_revision`, `project:folder-changed` and `library:changed`.
- **Integration** (pf-mcp with a real `Core`, `Context::deterministic`, the fake provider, `RecordedEvents`, and a fake window that answers confirm and show requests): the full New image loop (create an empty project, show, estimate, submit, wait, view, pick, export → a file in `exports/`); a region edit with a rect mask, then accept; threshold → approve, decline, timeout; `set_cap`; `over_spend_cap`; `job_active` while the "owner's" job runs; `job_pending` for an agent submit and pick while the owner's fetched job is unresolved, then the owner's accept still succeeds; `patches_present`, then `drop_patches` and the Undo restore; an approval not reused by a second submit and voided by a spend-settings change, but kept after the `set_cap` dialog's own write (41); `job_cancel` on the "owner's" job → `not_agent_job`, the job still running, and on the agent's own job → `canceled` (28); the agent's second submit closes its own fetched job (the FR-MCP-27 known limit, asserted as is); an agent job row carries `origin` and `request` (29); read-only; `app_not_running` (bridge with no endpoint file); two instances on one data dir.
- **Vitest:** the project store reloads on a foreign `head_revision` without re-applying the draft; a second agent request queues behind an open dialog; the export store shows agent runs; the agent status segment; the confirm dialog on `rgn:confirm-requested`; a show request runs the close guards; `FR-MCP-29`: an agent chip's tooltip (`rgn-tracker-agent-prompt`) and its Results iteration (`prj-results-agent-prompt`) show the final prompt, model and controls read-only, an owner chip shows none, the panel's draft is unchanged, and Retry then fills the panel from the job.
- **Thin e2e** (mocked commands): agent confirm approve and decline; a show request while a draft is unsaved.
- **Fixtures:** generated only (KQ-22): `fixtures/gen` maps, the fake provider's cases, and `fixtures/mcp/<tool>.json` example inputs. No personal art, no real credits (§3.7).
- **Call script:** FR-MCP-50, used by the walkthrough.
- **Owner probe before slice 1** ([research](../research/mcp-transport.md#owner-probe-interactive-session-still-open)), on the spike's dev exe with its own data dir, never the owner's (R115): an interactive session with the app closed, then started, without `/mcp`; and the largest MCP result Claude Code accepts (a ~1.5 MB image result, for FR-MCP-30 and OQ-MCP-15). Nothing else: the installed app on its default data dir (every spike run set `PF_DATA_DIR`) and both §7 setup lines are the owner's final check with the real build (Appendix C step 13).
- **Walkthrough:** [Appendix C](#appendix-c-walkthrough).

## 14. Build split
| # | Slice | Shared files (AGENTS §9) | Depends on |
|---|---|---|---|
| 0 | **Consolidate** (done): the gate answers in this spec; the PRJ, RGN, EXP, GEN, REF and schema amendments (#67) | none (docs) | the gate |
| 1 | **Seam** (sequenced): the approved dependencies `hyper` (server features), `hyper-util` and `getrandom` (#67); `crates/pf-mcp/` (lib, no Tauri: MCP over JSON-RPC, tool-registry adapter over `Core::dispatch`, listener, endpoint file, token, event sink, bridge client); the `--mcp-stdio` branch in `main.rs`; `mcp_settings_*` and the Settings row; endpoint start in Tauri `setup`; read-only tools `app_status`, `projects_list`, `project_get`; `scripts/mcp-call.mjs` + `mcp:call`; the example-input round-trip harness | root `Cargo.toml`, `package.json`, `app/src-tauri/Cargo.toml` + `lib.rs`, `scripts/check-crate-deps.mjs` and the AGENTS §9 layout and direction line, `.github/workflows/*` (a pf-mcp job): orchestrator only. Command registry: append | 0 complete (owner); the owner probe |
| 2 | **All core amendments** (sequenced): `rgn_confirm_*` + the window dialog; `mcp_image_get`; `origin` on submit, pick and cancel, `job_pending`, `not_agent_job`, `drop_patches`; every optional `project_id` (§9); iteration rows' `origin` and `request`; `project:committed.head_revision`, `project:folder-changed`, `library:changed`; `project_show_*` core side; `mcp:activity` | command registry (append), manifest schema (add `origin`) | 1 |
| 3 | Generate tools (pf-mcp's tool table is append-only, one module per slice, as in 4 and 6): models, capabilities, helpers, references, `generate_estimate` / `_submit`, `job_wait`, `job_cancel`, `image_view`, pick, star, discard | none | 2 |
| 4 | Region-edit tools: `region_fit`, `draft.mask` shapes (rasteriser in pf-imaging, tiny-skia #32), `region_edit_estimate` / `_submit`, accept | none (RGN draft field: add only) | 2 |
| 5 | Window follows (UI only): snapshot reload on a foreign head, `project:show-requested` handling through the guards, one-dialog queue, folder and library events, agent export runs, status segment, `agent` badge, the agent job's read-only request (FR-MCP-29), pick Undo notice | UI feature registry (append) | 2 (in parallel with 3, 4, 6) |
| 6 | Library, project, reference and export tools (pf-mcp only): `project_show`, `project_create_empty`, `project_create_from_images`, folders, revisions list, packs, export plan, run and file | none | 2 |
| 7 | Walkthrough (test agent) | none | 3–6 |
| 8 | Owner's final check with the real build (Appendix C step 13) | none | 7 |

With OQ-MCP-07 A, no schema derive is needed.

**Dependencies** (OQ-MCP-26, approved by #67; lock-file facts in the [research](../research/mcp-transport.md#dependency-candidates-for-the-real-build-named-only-none-added)): `hyper` (server features) and `hyper-util` for the bridge-to-app HTTP/1.1 leg (the spike's ~120 hand-rolled lines lack chunked bodies, keep-alive and timeouts; `hyper` is already in the lock file via `reqwest`), and `getrandom` for the token (already in the lock file). The MCP protocol subset (initialize, tools/list, tools/call, ping) is hand-written JSON-RPC on approved `serde_json`. Not used: `rmcp` (0.x, ADR 0001; brings `schemars` and usually `axum`), `schemars` (OQ-MCP-07 A), `tiny_http`, tokio `net`.

## 15. Open questions
None open. Every question was resolved at the gate (#67): the bold pick as written unless the row says otherwise.

| ID | Question | Resolution (#67) | Affects |
|---|---|---|---|
| OQ-MCP-01 | Transport, two hops: agent → bridge, bridge → app ([ADR 0005](../architecture/adr/0005-mcp-transport.md)) | ✅ **A. Stdio bridge → loopback HTTP on a dynamic port** (ADR 0005 accepted). Not a named pipe (B) or direct HTTP (C) | 1, FR-MCP-03–08 |
| OQ-MCP-02 | Auth, and who can read the token | ✅ **A. A per-launch Bearer token in the endpoint file in the per-user data dir**; same-user processes can read it, as they can read the library | 1 |
| OQ-MCP-03 | App not running; two instances on one data dir; auto-launch | ✅ **A. `app_not_running` with a hint; the second instance doesn't take the endpoint file, warns in Settings and serves no MCP; never auto-launch** | 1 |
| OQ-MCP-04 | Which builds expose it, default | ✅ **A. Every build, off by default, Settings toggle; `PF_MCP=1` in dev/test builds** | 1, FR-MCP-02 |
| OQ-MCP-05 | Per-worktree isolation | ✅ **A. Endpoint file under `PF_DATA_DIR`; the bridge picks the instance from its own `PF_DATA_DIR`; no fixed port**, so Vite slots are untouched | 1 |
| OQ-MCP-06 | Tool set | ✅ **A. A curated list (Appendix A)**: agent-shaped names, no confirmation fields, exposure decided per tool | all |
| OQ-MCP-07 | Input schemas | ✅ **A. Hand-written JSON Schema per tool in pf-mcp, plus a test that each committed example input maps onto the core `Input`**. No `schemars` | 1, 3–6 |
| OQ-MCP-08 | Where the endpoint lives | ✅ **A. New lib crate `crates/pf-mcp` (no Tauri dependency): `app → pf-mcp → pf-core`**; the bridge is a branch in the app's `main.rs`; AGENTS §9 and `check-crate-deps.mjs` updated by the orchestrator | 1 |
| OQ-MCP-09 | Bridge form | ✅ **A. The app exe with `--mcp-stdio`**: one artifact; a running bridge locks the exe (dev copies, rename on reinstall) | 1 |
| OQ-MCP-10 | Who owns the draft | ✅ **A+ (D2)**: tools never write the draft; each estimate/submit carries its inputs; an agent job's final prompt (as sent), model and controls show read-only in its chip tooltip and Results iteration (FR-MCP-29); Retry takes it over (FR-RGN-21). No `panel_fill` tool (B), no `project_put_draft` (C) | 3, 4, 5, FR-MCP-13, 29 |
| OQ-MCP-11 | Switching projects | ✅ **A. `project_show`: the window opens it through its own guards, and the tool waits for the outcome** (FR-PRJ-62) | 5, 6 |
| OQ-MCP-12 | Agent indicator | ✅ **A. A status bar segment with a tooltip (FR-MCP-22)** | 5 |
| OQ-MCP-13 | Mark agent jobs | ✅ **A. `extra.origin: "agent"` on the job record (schema §4.6 `origin`) + `agent` badge on the chip** | 2, 5 |
| OQ-MCP-14 | Undo for agent actions | ✅ **A. Not on the window's undo stack; History restore undoes them** | 5 |
| OQ-MCP-15 | How the agent sees images | ✅ **A. `image_view` returns a downscaled JPEG (≤ 1024 px by default) plus the path**; the owner probe sizes the limit | 3, 4 |
| OQ-MCP-16 | How the agent gives a mask | ✅ **A. The painted mask or shapes (rect, ellipse, polygon), rasterised by the core inside the submit commit**. No PNG path in v1 | 4 |
| OQ-MCP-17 | Over the threshold or unknown cost | ✅ **A (D1 = A)**: the window shows the confirm dialog; the rule is in the core (approval held per estimate id; caller confirmations ignored for `origin: "agent"`) | 2 |
| OQ-MCP-18 | No cap or threshold set yet | ✅ **A (D1 = A)**: the same window dialog collects both (FR-RGN-16); its approval is recorded after that write (FR-MCP-41) | 2 |
| OQ-MCP-19 | PRJ amendments (names [asset-project](asset-project.md)) | ✅ **A. Accepted**, written as FR-PRJ-60–65: `project:committed.head_revision` and a snapshot reload on a foreign head that never re-applies the draft; `project:folder-changed`; `library:changed`; `project_show_request` / `_answer`; optional `project_id` on `project_get`, `project_folder_list` / `_add`, `project_list_revisions`; REF's `ref_resolve` (FR-REF-30); `mcp.enabled` in the settings file; `origin` in schema §4.6 | PRJ, REF, 2, 5 |
| OQ-MCP-20 | RGN amendments (names [region-edit](region-edit.md)) | ✅ **A. Accepted**, written as FR-RGN-47–54: `rgn_confirm_request` / `_answer` and the Agent job dialog; `draft.mask{shapes}`; `origin` and the confirmation rule; `job_pending` / `not_agent_job`; optional `project_id` on iterations, cancel and candidate commands; the `agent` badge and the read-only request | RGN, 2, 4 |
| OQ-MCP-21 | EXP amendments (names [export](export.md)) | ✅ **A. Accepted**, written as FR-EXP-34–35: the Export panel shows exports the window didn't start; optional `project_id` on `export_plan`, `export_start`, `export_file` | EXP, 5 |
| OQ-MCP-22 | GEN amendment (names [new-asset-generation](new-asset-generation.md)) | ✅ **A. Accepted**, written as FR-GEN-37–39: `origin` on `gen_job_submit` and `gen_candidate_pick` with the same rule; `drop_patches` and the pick Undo notice; the dialog line "New image · W × H" for agent jobs | GEN, 3 |
| OQ-MCP-23 | How `job_wait` and `export_run` wait | ✅ **A. The endpoint gets core events through a second sink next to the window's** | 1, 3, 6 |
| OQ-MCP-24 | Glossary | ✅ **A. *Agent*, *MCP endpoint*, *Tool*, *Bridge*, *Endpoint file*** added by the orchestrator | glossary |
| OQ-MCP-25 | Orchestrator files | ✅ **A. The orchestrator updated** the feature-tiers row, the specs index, AGENTS §9 (layout, direction line, `PF_MCP`, `mcp:call`) and `check-crate-deps.mjs`; the out-of-repo install script renames a running exe | 1 |
| OQ-MCP-26 | Dependencies | ✅ **`hyper` (server features), `hyper-util`, `getrandom` approved**; hand-written JSON-RPC; not `rmcp`, `schemars`, `tiny_http` or tokio `net` (§14) | 1 |
| OQ-MCP-27 | Several connections at once | ✅ **A. Allowed; the core runs one command at a time; the segment shows the count** | 1 |
| OQ-MCP-28 | Export destination | ✅ **A. `exports/` only; the agent copies the file with its own tools** | 6 |
| OQ-MCP-29 | A new agent job grabs the window's selection (FR-RGN-40) | ✅ **A. Keep: the newest job selects itself, which is the live preview** | 5 |
| OQ-MCP-30 | Does a listener inside the app conflict with #3? | ✅ **A. No conflict**: it lives and dies with the app, and the user sets up or manages nothing; loopback-only, the token and the `Origin` refusal bound the surface | #3, 1 |
| OQ-MCP-31 | Agent submit or pick vs the owner's work (names [region-edit](region-edit.md), [new-asset-generation](new-asset-generation.md)) | ✅ **A**, plus the re-review follow-ups: `job_pending` while a fetched job the agent didn't submit is unresolved; a pick over patch layers needs `drop_patches: true` and the window offers Undo; an agent cancels only its own jobs (`not_agent_job`, FR-MCP-28); its next submit closing its own fetched job is a known limit (FR-MCP-27) | RGN, GEN, 2 |
| OQ-MCP-32 | Agent jobs below the threshold reach the provider with no owner click (#23; #58's click clause is about the prompt chat) | ✅ **A (D1 = A)**: #66 covers agent jobs; same spend rules as the owner's; the estimate goes to the agent, and the cost shows on the job's chip and in session spend (FR-MCP-40) | #23, #66 |
| OQ-MCP-33 | Tools beyond #66's list: `project_create_from_images`, `project_folder_add`, `export_file` | ✅ **A. Include**: each copies in or writes into the library only (#16) | 6 |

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
| `presets_list{kind}` | `pre_list` | that kind's presets, and the owner's last choice for it; read only (FR-PRE-25, #79) |
| `preset_resolve{project_id, preset_id, model_id}` | `pre_resolve` | the preset's values for that model, for the agent's own inputs; writes nothing (FR-PRE-25, #79) |
| `references_list{project_id, model_id, references?}` | `ref_list_packs`, `ref_resolve` | |
| `generate_estimate{project_id, draft}` | `project_get`, `gen_size_fit`, `gen_controls_evaluate`, `gen_job_estimate` (its output carries `final_prompt`, R127, R128) | estimate id, cost, needs, final prompt, size notices |
| `generate_submit{project_id, draft, estimate_id}` | `gen_job_submit` (+ `rgn_confirm_request`) | FR-MCP-40, 41 |
| `region_fit{project_id, inner, margin?}` | `rgn_region_fit` | |
| `region_edit_estimate{project_id, draft}` | `project_get`, `rgn_job_estimate` (its output carries `final_prompt`, R127), `rgn_controls_evaluate` | `draft.mask` per FR-MCP-31 |
| `region_edit_submit{project_id, draft, estimate_id}` | `project_get` (painted mask, project check before any dialog), `rgn_job_submit` (+ `rgn_confirm_request`, before the submit: #69) | |
| `job_wait` / `job_cancel{project_id, job_id}` | iteration rows via events (OQ-MCP-23), `rgn_job_cancel` | FR-MCP-16; cancel: the agent's own jobs only (FR-MCP-28) |
| `image_view{project_id, source, max_px?}` | `mcp_image_get` | FR-MCP-30 |
| `candidate_star` / `_discard{project_id, job_id, candidate_id}` | `rgn_candidate_star`, `rgn_candidate_discard` | |
| `candidate_accept{project_id, job_id, candidate_id, blend?}` | `rgn_candidate_accept` | region edit |
| `candidate_pick{project_id, job_id, candidate_id, drop_patches?}` | `gen_candidate_pick` | New image; FR-MCP-27 |
| `export_plan` / `export_run{project_id, settings}` | `export_plan`, `export_start` (`format_override`, no `dest`) | writes `exports/` (OQ-MCP-28). `settings` takes an optional `keep_alpha` and, on Tokens, `creature_size` (FR-EXP-06, R170); the plan returns `transparent` (FR-EXP-37, 39) |
| `export_file{project_id, source, format}` | `export_file` (`dest: exports`) | OQ-MCP-33 |

**Never exposed**

| Commands | Why |
|---|---|
| `provider_credentials_*`, `provider_settings_set`, `provider_test_connection` | Credentials and provider settings stay with the owner; the secret never leaves the core (#14, ADR 0001) |
| `rgn_spend_set`, `rgn_blend_instruction_set`, `prm_helpers_save` / `_reset`, `pre_save`, `pre_delete`, `pre_set_last`, `export_set_settings`, `export_save_default`, `library_set_roots`, `mcp_settings_set` | Settings are the owner's (FR-MCP-13) |
| `project_open`, `project_close`, `project_put_draft`, `project_save_revision`, `project_restore_revision`, `edt_mask_submit` | Window-owned state (OQ-MCP-10, 11, 16); a restore re-applies its draft over the owner's (FR-MCP-26) |
| `rgn_confirm_answer`, `project_show_answer`, `mcp_settings_get` | The window's answers; an agent answering its own confirm would approve its own spend (FR-MCP-40) |
| `project_delete`, `project_rename`, `library_trash_*`, `project_trash_*`, `ref_pack_*` writes, `ref_trash_*`, `rgn_iteration_discard_all*`, `rgn_job_discard_rest`, `project_resolve_conflict` | Destructive or bulk; the owner does these (§3.5) |
| `prm_chat_*`, `prm_context_*` | The prompt chat is the app's own AI (#58); the agent stays outside it |
| `provider_fake_set_case`, `prm_chat_fake_set_case` | Test seams; walkthroughs use `PF_FAKE_CASE` |

**Not in v1:** every other `REGISTRY` command (shell, clipboard, window-only previews, retries and fetch-again, conflict and disk views, settings reads). No `retry` or `retune` tool (#67): the agent submits again with new inputs, and Retry and re-tune stay the owner's buttons in the window. pf-mcp keeps these commands as an explicit list, so FR-MCP-10's test catches any command in no list. Tools for them can be added later (append-only).

## Appendix B: live-preview audit
PRJ's store writes all go through `commit` (`crates/pf-core/src/project/store.rs`), which emits `project:committed` at its end (`crates/pf-core/src/project.rs:875`), and the Tauri layer forwards every core event to the window (`app/src-tauri/src/lib.rs:17–25`). Paths below are relative to `app/src/` unless they start with `crates/`. The audit is from 2026-12-04; its line numbers have moved since.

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
| 8 | The owner accepts candidate 1 in the window; then the agent tries `candidate_accept` candidate 3. | The patch is on the canvas; the agent gets the core's refusal |
| 9 | Lower the threshold below the fake cost as setup (`rgn_spend_set`: the window has no threshold control after the first setup, FR-RGN-16; R135); `generate_submit`; click Decline; repeat and Approve | The "Agent job" dialog; `confirm_declined`; then the job runs |
| 10 | Hover the agent's chip; open its iteration in Results; then click Retry on the chip | The tooltip and the Results block show the final prompt, model and controls read-only, and the panel is unchanged; after Retry the panel fills from the agent's job |
| 11 | `export_run` at 70 px per square | Progress and the result line in the Export panel; the file in `exports/`; settings unchanged |
| 12 | Switch the toggle off; call `app_status` | Exit 2; the segment is hidden |
| 13 | **Owner's final check** (the owner, real build, R115): run the `claude mcp add` line from Settings, then a Claude Code session in another repo generates on the fake provider (dev build) while the owner watches; once more against the installed app on its default data dir | Both §7 lines work as written; the generation shows in the window without a click; the installed app answers on its default data dir |
