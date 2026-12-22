# Status (scratch board, overwritten as things change)

What is running now. History is in git, decisions are in the [decisions log](../decisions-log.md), rulings are in [rulings.md](rulings.md), and questions for the owner are in the [open gate](gate-78.md). A fresh orchestrator session starts here.

## #78 improvement batch (2026-12-22)

At most 5 worker sessions at once. Workers are interactive Claude Code sessions in `hc` terminals. Briefs and reports are in the home-folder working area (#69), as `briefs/78-<slug>.md` and `briefs/78-<slug>-report.md`.

| Lane | Task | Branch | State |
|---|---|---|---|
| 1 now | BL-60: read the show deadline before the event | `fix/show-deadline` | merged |
| 1 now | BL-59 (a): the open sweep keeps fresh chat temp files | `fix/chat-temp-sweep` | (a) done; adding (b), the thumbnail job in a renamed project (R154) |
| 1 now | macOS CI split, `pf-core` on Windows, dependency audit, lock bumps, hygiene in `check` | `fix/ci-balance` | reviewed; waits for the BL-59 fix on `main` |
| 1 now | Release hold and promote ([ADR 0007](../architecture/adr/0007-release-promotion.md)) | `build/release-hold` | merged; one dry run of a promotion is owed |
| 2 spike | BL-61: can Playwright drive the real app over CDP on the Windows runner? | `spike/ci-cdp` | works through the HKLM policy (R155); repeat runs |
| 2 | The walkthrough harness and its first two walks | `build/ci-walk` | next |
| 1 | Folder copies outside the state lock | `fix/copy-lock` | building |
| 1 | Log file and Copy diagnostics | `build/diagnostics` | waits for a slot |
| 1 | Library search (index only if a measurement says so) | `build/library-search` | waits for a slot |
| 1 | Mac wording on macOS | `fix/mac-wording` | waits for a slot |
| 1 | One spend flow for Region edit and New image | `build/spend-flow` | last of lane 1, nothing else in those stores meanwhile |
| 3 gate | Transparent project Export (needs an ADR 0004 change) | `build/alpha-export` | build on the branch; the merge waits for the owner |
| 3 gate | Token and item presets: spec | `spec/token-item-presets` | after the spend flow; the build waits for the owner |
| — | Docs cleanup, gate doc with the 2026-11-10 owner questions | `main` | orchestrator |

**Reserved FR numbers:** FR-UPD-23–26 release hold · FR-UPD-27–32 log file and diagnostics · FR-EXP-36–39 transparent Export · FR-PRJ-67–70 library search · FR-PRJ-71–72 folder copies.
