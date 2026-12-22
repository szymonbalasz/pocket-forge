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
| 2 spike | BL-61: can Playwright drive the real app over CDP on the Windows runner? | `spike/ci-cdp` | passed, 9 of 9 launches (R155); the branch goes when the harness merges |
| 2 | The walkthrough harness and its first two walks | `build/ci-walk` | both walks pass except where they hit BL-51, whose fix is merged now; three green runs, then it merges. A third walk (search on Home, diagnostics) is being written |
| 2 | BL-51: a save writes the waiting draft and mask first | `fix/save-flush` | merged (R164) |
| 1 | Folder copies outside the state lock | `fix/copy-lock` | merged (R157) |
| 1 | Log file and Copy diagnostics | `build/diagnostics` | merged (R159) |
| 1 | Library search (measured: no index needed) | `build/library-search` | merged (R160) |
| 1 | Mac wording on macOS | `fix/mac-wording` | merged (R161) |
| 1 | One spend flow for Region edit and New image | `build/spend-flow` | merged (R165) |
| 1 | What the save fix and the shared spend flow turned up: BL-75, BL-76 | `fix/generate-followups` | building; nothing else in those stores meanwhile |
| 3 gate | Transparent project Export (needs an ADR 0004 change) | `build/alpha-export` | built, CI green; the merge waits for the owner (D1) |
| 3 gate | Token and item presets: spec | `spec/token-item-presets` | merged, in review; the build waits for the owner (D2) |
| — | Docs cleanup, gate doc with the 2026-11-10 owner questions | `main` | orchestrator |

**Reserved FR numbers:** FR-EXP-36–39 transparent Export (on its branch). The batch's other numbers are in their specs.
