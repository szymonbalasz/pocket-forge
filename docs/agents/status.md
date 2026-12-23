# Status (scratch board, overwritten as things change)

What is running now. History is in git, decisions are in the [decisions log](../decisions-log.md), rulings are in [rulings.md](rulings.md), and questions for the owner are in the [open gate](gate-78.md). A fresh orchestrator session starts here.

## #78 improvement batch (2026-12-22)

At most 5 worker sessions at once. Workers are interactive Claude Code sessions in `hc` terminals. Briefs and reports are in the home-folder working area (#69), as `briefs/78-<slug>.md` and `briefs/78-<slug>-report.md`.

| Lane | Task | Branch | State |
|---|---|---|---|
| 1 now | BL-60: read the show deadline before the event | `fix/show-deadline` | merged |
| 1 now | BL-59 (a): the open sweep keeps fresh chat temp files | `fix/chat-temp-sweep` | merged (a and b, R154) |
| 1 now | macOS CI split, `pf-core` on Windows, dependency audit, lock bumps, hygiene in `check` | `fix/ci-balance` | merged |
| 1 now | Only `main` saves the CI caches | `fix/ci-cache` | merged (R162) |
| 1 now | Release hold and promote ([ADR 0007](../architecture/adr/0007-release-promotion.md)) | `build/release-hold` | merged; two dry runs behaved as specified |
| 2 spike | BL-61: can Playwright drive the real app over CDP on the Windows runner? | `spike/ci-cdp` | passed, 9 of 9 launches (R155); the branch is deleted, its findings are in the guide |
| 2 | The walkthrough harness and three walks: core loop, prompt chat, Home and Settings | `build/ci-walk` | merged (R166), after three green runs in a row |
| 2 | BL-51: a save writes the waiting draft and mask first | `fix/save-flush` | merged (R164) |
| 1 | Folder copies outside the state lock | `fix/copy-lock` | merged (R157) |
| 1 | Log file and Copy diagnostics | `build/diagnostics` | merged (R159) |
| 1 | Library search (measured: no index needed) | `build/library-search` | merged (R160) |
| 1 | Mac wording on macOS | `fix/mac-wording` | merged (R161) |
| 1 | One spend flow for Region edit and New image | `build/spend-flow` | merged (R165) |
| 1 | What the save fix, the shared spend flow and the review turned up: BL-75, BL-76, BL-80 | `fix/generate-followups` | merged (R167) |
| 2 | Shorter Windows CI jobs, yanked crates: BL-78, part of BL-77 | `fix/ci-windows` | merged (R168) |
| 2 | A walk for choosing and changing the library folder: BL-79 | `build/walk-library` | merged, after three green runs in a row |
| 3 | Transparent project Export ([ADR 0008](../architecture/adr/0008-export-transparency.md)) | `build/alpha-export` | merged (#79) |
| 2 | A reopened project shows its image whole and centred: BL-83, found by the walks | `fix/canvas-fit` | merged (R169) |
| 3 | Token and item presets: spec | `spec/token-item-presets` | accepted (#79), with its changes to the other specs |
| 4 | Presets 1: core commands, built-ins, two helpers (R171) | `build/presets-core` | merged (#79) |
| 4 | Presets 2: creature size in the export settings (R170) | `build/creature-size` | merged (#79) |
| 4 | Presets 3: the window | `build/presets-ui` | merged (#79) |
| 4 | Presets 4: two MCP tools and the presets walk, and BL-85 | `build/presets-mcp` | merged (#79), after three green runs in a row |
| 4 | A late preview never covers the canvas after Accept (BL-89) | `fix/late-preview` | merged (#79) |
| 4 | The Export button is in view after `Ctrl+E` (BL-88) | `fix/export-in-view` | merged (#79) |
| — | Docs cleanup, gate doc with the 2026-11-10 owner questions | `main` | orchestrator |

**Released:** v0.1.621 is what the installed app offers (promoted 2026-12-23, #79). Later versions are held. v0.1.656 (90bcb73) has transparent Export and presets, passed the promote dry run, and waits for the owner's yes.

**Nothing is being built.** Every #79 branch is merged and its worktree is gone. `fix/tile-event-race` (BL-93) belongs to another session of the owner and waits for their OK.
