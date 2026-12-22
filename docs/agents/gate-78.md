# Gate: improvement batch (#78)

> Status: **open** since 2026-12-22. D1 can be answered now. D2 waits for its spec. Answer the numbered decisions, then "accept the rest" or name the exceptions.

## Decisions

### D1. Transparent project Export needs a change to ADR 0004
[ADR 0004](../architecture/adr/0004-large-image-strategy.md) says exports are RGB8, because battlemaps are opaque. So a token exported from its project gets a grey background, and only a single file keeps its transparency (FR-EXP-32).

- **A. Let a project export keep transparency (pick).** PNG and WebP keep it when the base image has it. Maps don't change. Those exports need about a third more memory.
- B. Keep the ADR. Tokens keep their transparency only through Export as on a single file, which leaves out accepted edits and the target size.

### D2. Token and item presets
The spec isn't written yet. It comes after the shared spend flow is merged.

## Accept the remaining picks as written
Open since 2026-11-10. I found no answer in the decisions log, the specs or the code.

| Question | Pick |
|---|---|
| The chat's child process gets the user's whole environment, `ANTHROPIC_BASE_URL`, auth tokens and Bedrock/Vertex switches included (FR-PRM-34) | Strip those and `NODE_OPTIONS`, and warn when they are found |
| A pre-release of the minimum Claude Code version (`2.1.319-beta`) | Refuse it |
| FR-PRM-32 (how the chat backend is chosen) and the code differ | Change the spec to match the code |
| The status bar says "Mask saved" after a pick | Keep it |
| A test for one chat window at a time needs Tauri's mock runtime, a new dev feature | Drop it: the chat has been a docked panel since #61 |
| Glossary: *quarantine* (spool), *Fetch again*, *unconfirmed submit*, and *Promote* / *held* / *Withdraw* (#78) | Add them |
| A dismissed job whose fetch failed leaves the tracker, so its error can't be seen afterwards | Fine |
| A References trash file whose move and rollback both failed stays in the trash folder, only logged | Acceptable |
| "Chat busy in another project" is known only to the UI | Later |
| At 1280 px, with the left panel and the chat open, the canvas is about 244 px wide | Leave it |
| #61's integrator calls: Undo for Discard all is lost on a restart; a dropped base image keeps its file name; New chat ends the backend session | Keep them |
| File the `image-webp` 16384 px bug upstream (OQ-IMG-12) | Not now |

**Rulings to confirm:** R28–R45, R75–R112 and R119–R153 in [rulings.md](rulings.md). The ones you'd notice most: R101 (quitting closes the project first), R102 (a lost job is never resubmitted by Retry) and R98 (undo leaves the New image draft alone).

## Checks only the owner can do
- BL-63: the update flow in the installed app, including the Keychain prompt.
- BL-65: the prompt chat on macOS, started from Finder.
- One real drag from Finder onto the left panel (#61).

## After your answers
The orchestrator logs them, applies the spec and glossary changes, and starts the presets build.
