# Gate: MCP endpoint (#36, #66)

> **Closed 2026-12-04 (#67).** D1 = **A**, D2 = **A+**, the rest accepted as written (ADR 0005, `hyper` + `hyper-util` + `getrandom`, R113–R115). No `retune` tool in v1.
>
> Was: answer **D1** and **D2**, then say "accept the rest" or name the exceptions. Before slice 1 starts, run the [owner probe](#before-slice-1-owner-probe-about-5-minutes) (about 5 minutes, no Scenario credits, a few turns of your Claude plan).

## Summaries

| Item | Summary | Review verdict |
|---|---|---|
| [mcp-endpoint spec](../specs/mcp-endpoint.md) (MCP, 33 OQs) | An agent in another repo drives the running app through curated tools: projects, models and controls, New image and Region edit jobs (masks as the painted mask or shapes), candidate images, pick/accept, export. Every tool adapts a core command. The window follows each step through core events; `project_show` asks the window to switch projects through its own guards. The prompt you're typing is never written by the agent. | First pass: ready after fixes (2 data, 3 money, 1 locking). Re-review of the fixes: all 12 closed, ADR matches the spec; four small follow-ups, listed under "Re-review follow-ups" below and written in at consolidation. Every spot-checked code claim held. |
| [Transport spike](../research/mcp-transport.md) + [proposed ADR](../architecture/adr/0005-mcp-transport.md) | Both an in-app HTTP endpoint and a stdio bridge worked end to end from `claude -p` in a folder outside the repo. The bridge also lists its tools while the app is closed, answers "isn't running", and picks the app up when it starts later, with no reconnect. A GUI-subsystem exe works as a stdio server (measured). | ADR aligned with the spec (R114). The interactive-session check is left to your probe. |
| Live-preview audit (spec Appendix B) | **Already follow core events:** jobs, candidates, star, discard, accept, History, packs, spend. **Don't follow yet:** the open project, the base image after a pick, project folders, Home, exports. The draft, mask, region and undo stack stay the window's. Closing the gap is slice 2 (core) + slice 5 (UI). | Confirmed by the review |

## Decisions

**D1: How much may the agent spend without you?** (OQ-MCP-32, with OQ-MCP-17/18)

Today a submit carries its own "confirmed" flag, so an agent could approve its own spend. The spec closes that in every option: the core ignores an agent's confirmations.

| Option | Tradeoff |
|---|---|
| **A. Same rules as you: below your per-job threshold an agent job runs, and its cost shows on its chip and in session spend. Over the threshold, an unknown cost, or no cap set yet, the confirm dialog opens in your window.** | The agent can iterate while you watch. Your existing cap and threshold bound it. |
| B. Every agent job asks in the window | Full control, but the agent can't run a single job while you're away from the window |
| C. A separate, lower agent threshold in Settings | Finer control; one more setting to keep |

**D2: Can you see the agent's prompt before you take over?** (OQ-MCP-10)

Today the window shows a job's prompt nowhere outside the panel: chips and results show status, cost and images only. Each job records its final prompt, model and controls on disk.

| Option | Tradeoff |
|---|---|
| A. Tools never write your draft. To see or take over an agent's job, press Retry on it: that fills your panel with its inputs (FR-RGN-21) | No race with what you're typing, but until Retry you can't see what the agent asked for |
| **A+. As A, plus a read-only "Final prompt (as sent)", model and controls in the agent job's chip tooltip and result details** (my addition; small, in slice 5) | You see the agent's prompt live without it touching your panel. One more read-only view |
| B. A plus a `panel_fill` tool that pushes the agent's prompt, model and controls into the visible panel as a normal edit | The prompt sits in your panel live, but the agent can overwrite text you're typing, and it bends #58's "only the user's click puts a prompt in" |

## Accept the remaining picks as written

| ID | Pick |
|---|---|
| **ADR** | Accept [proposed-mcp-transport](../architecture/adr/0005-mcp-transport.md) as **ADR 0005**: stdio bridge → loopback HTTP on a dynamic port |
| OQ-MCP-01, 09 | Claude Code starts the app exe itself with `--mcp-stdio` as the bridge (one artifact; a dev entry points at a copy of the exe, because a running bridge locks it) |
| OQ-MCP-02 | A new Bearer token on each launch, in the endpoint file in the per-user data dir; requests with an `Origin` header are refused |
| OQ-MCP-03 | App closed → "Pocket Forge isn't running" with a hint. A second copy on the same data dir doesn't serve agents and says so in Settings. Never auto-launch |
| OQ-MCP-04 | Every build, **off by default**, toggle in Settings → Agent connections; `PF_MCP=1` turns it on in dev/test builds |
| OQ-MCP-05 | The bridge picks the instance from its `PF_DATA_DIR`; no fixed port, so dev slots are untouched |
| OQ-MCP-06, 07 | A curated tool list (spec Appendix A) with hand-written schemas and a test that each example input maps onto the core command. Credentials tools are never exposed; any unclassified command fails the build |
| OQ-MCP-08 | New lib crate `crates/pf-mcp` (no Tauri dependency): `app → pf-mcp → pf-core` |
| OQ-MCP-30 | The in-app listener doesn't conflict with #3: it starts and stops with the app, and you manage nothing |
| **OQ-MCP-26 dependencies** | My recommendation for your approval: **`hyper` (server features) + `hyper-util`** for the bridge-to-app HTTP leg (both already in the lock file via `reqwest`), and **`getrandom`** for the token (already in the lock file). **Not** `rmcp`: the tool protocol needed is four JSON-RPC methods on approved `serde_json`, and ADR 0001 notes rmcp is 0.x (it brings `schemars`, and usually `axum`). **Not** `schemars` (OQ-MCP-07 A), `tiny_http` (new) or tokio `net` (only for a named pipe) |
| OQ-MCP-11 | `project_show`: the window opens the project through its own save/close guards; the tool waits for the outcome |
| OQ-MCP-12, 13 | A status-bar segment "Agent connected" with a tooltip; agent jobs carry `origin: agent` and an `agent` badge on their chip |
| OQ-MCP-14 | Agent actions aren't on your Ctrl+Z stack; History restore undoes them. An agent pick over patch layers shows the usual notice with Undo |
| OQ-MCP-15 | `image_view` returns a downscaled JPEG (≤ 1024 px) plus the file path |
| OQ-MCP-16 | A region-edit mask is the mask you painted, or shapes (rectangle, ellipse, polygon) the core rasterises. No PNG path in v1 |
| OQ-MCP-31 | An agent submit or pick is refused while you have results of your own you haven't resolved; an agent pick over patch layers must say `drop_patches` |
| OQ-MCP-33 | Include `project_create_from_images`, `project_folder_add` (references/structure) and `export_file`: each only copies into the library or writes into `exports/` |
| OQ-MCP-19–22 | Accept the PRJ, RGN, EXP and GEN amendments listed there (events, optional `project_id`, `origin`, the confirm request, mask shapes, `mcp.enabled`) |
| OQ-MCP-24 | Glossary: add *Agent*, *MCP endpoint*, *Tool*, *Bridge*, *Endpoint file* |
| OQ-MCP-28 | Exports go to `exports/` only; the agent copies the file with its own tools |
| **Re-review follow-ups** (written in at step 0) | (1) An agent can cancel **only its own jobs** (`not_agent_job`), never your running job. (2) An agent's next submit still closes its own previous job even if you're looking at its results, so you can't accept from it afterwards (the results stay in `results/`); accepted as a known limit, tell the agent to wait if you want one. (3) The approval written by the cap/threshold setup dialog is recorded after that write, so it isn't voided by it. (4) `project_list_revisions` gains `project_id` like the others |
| Tool list vs your phase 2 proposal | No `retry` tool: the agent just submits again with new inputs, and Retry stays your button (D2). No `retune` tool in v1: re-tune stays in the window. Say if you want `retune` in slice 4 |
| All other OQ-MCP picks | As written |
| Integrator rulings | R113 (worktree location without herdr), R114 (the spec agent aligned the spike's ADR), R115 (probe scope) |

## Non-blocking defaults I'll keep unless you object

- Several agent connections at once are allowed; the core still runs one command at a time (OQ-MCP-27).
- A new agent job selects itself in the iteration tracker, which is the live preview (OQ-MCP-29).
- One window dialog at a time: an agent's confirm or show request waits behind yours, within its timeout.
- The agent may resolve its *own* fetched job by submitting again (spec agent's call, so it can iterate); only your unresolved results block it.
- No restore tool in v1: a restore brings back an old draft and would overwrite your typing.

## Items resolved by the integrator

- **R113:** without herdr, worktrees sit in the herdr worktrees folder, not `../pocket-forge-wt/`, because that folder is inside this session's allowed directories.
- **R114:** the spec agent aligned the spike's ADR (option letters, terms, off by default) with the spec.
- **R115:** the owner probe no longer covers the default data dir: the spike exe must not touch your real app data. That check moves to step 8 with the real build; the spec's §13 follows at consolidation.
- After the gate I update the feature-tiers row (cite #66), the specs index, AGENTS §9 (layout, direction line, `PF_MCP`, `mcp:call`) and `check-crate-deps.mjs` (OQ-MCP-25).
- The install script renames the old exe before copying (a connected bridge locks it). That's the out-of-repo script's job; it already does this.

## Before slice 1: owner probe (about 5 minutes)

The spike's exe was removed with its worktree, so on your go I rebuild the spike branch's dev exe into `%TEMP%\pocket-forge\probe-mcp\` (fake provider, its own data dir, never your library) and send you the lines.
1. From a folder outside this repo, start an interactive `claude` session with the app **closed**, ask for `app_info`, start the app, ask again without `/mcp`. Expected: the bridge answers the second time.
2. Ask for one large image result, to size `image_view`'s limit.

The installed app on its default data dir and the final `claude mcp add` line are checked in step 8 of the build plan, with the real build (the spike exe must not touch your real data dir).

## Build plan after your answers

| # | Slice | Who | Shared files | Depends on |
|---|---|---|---|---|
| 0 | **Consolidate:** apply your answers to the spec; amend PRJ, RGN, EXP, GEN and the manifest schema per OQ-MCP-19–22 (one docs agent, one branch); I add the glossary terms, number ADR 0005, update AGENTS §9, the tiers row and the specs index. You then set the spec to `complete` | docs agent + me | glossary, ADRs, AGENTS §9 (orchestrator) | your answers |
| 1 | **Seam:** approved deps, `crates/pf-mcp`, `--mcp-stdio`, endpoint file + token + loopback listener, Settings toggle, tool-registry adapter, read-only tools `app_status`, `projects_list`, `project_get`, `scripts/mcp-call.mjs` (`corepack pnpm mcp:call`) | 1 builder, alone | root `Cargo.toml`, `package.json`, `app/src-tauri` Cargo + `lib.rs`, crate-deps check, CI job (orchestrator-owned; I lock them for this branch) | 0 complete + the probe |
| 2 | **All core amendments:** confirm request/answer + window dialog, `mcp_image_get`, `origin`, `job_pending`, `drop_patches`, `project_id` on the listed commands, the new events, `project_show` core side | 1 builder, alone | command registry (append), manifest schema (`extra.origin`, add only) | 1 merged |
| 3 | Generate tools (models, capabilities, helpers, references, estimate, submit, wait, cancel, image view, pick, star, discard) | builder | none (one module in pf-mcp) | 2 merged |
| 4 | Region-edit tools (fit, mask shapes, estimate, submit, accept) | builder | none (RGN draft field: add only) | 2 merged |
| 5 | Window follows (UI only): reload on a foreign head, show requests, dialog queue, folder/library events, agent exports, status segment, badge, the agent job's prompt tooltip if D2 = A+ | builder | UI feature registry (append) | 2 merged |
| 6 | Library, project, reference and export tools | builder | none | 2 merged |
| 7 | Walkthrough on a dev build: a test agent calls tools with `mcp:call`, screenshots the window following | test agent | none | 3–6 merged |
| 8 | Your check: run the `claude mcp add` line from Settings, then a Claude Code session in your VTT repo generates on the fake provider and you watch it appear; once more against the installed app on its default data dir | you | — | 7 |

Slices 3–6 run in parallel (4 builders, inside the cap of 8). No schema derive (OQ-MCP-07 A), so nothing touches every command file.
