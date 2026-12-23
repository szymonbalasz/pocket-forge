# Gate: improvement batch (#78)

> Status: **D1, D2 and D3 answered** 2026-12-23, all with the pick (#79). **Still open:** the [remaining picks and the rulings](#accept-the-remaining-picks-as-written) (say "accept the rest" or name the exceptions) and the [checks only the owner can do](#checks-only-the-owner-can-do).

## Decisions

### D1. Transparent project Export needs a change to ADR 0004 — ✅ A and A1
[ADR 0004](../architecture/adr/0004-large-image-strategy.md) says exports are RGB8, because battlemaps are opaque. So a token exported from its project gets a grey background, and only a single file keeps its transparency (FR-EXP-32).

- **A. Let a project export keep transparency (pick).** PNG and WebP keep it when the base image has it, and a checkbox turns it off. Maps don't change. Those exports need about a third more memory, and one more copy of the image when the base is a WebP or an interlaced PNG.
- B. Keep the ADR. Tokens keep their transparency only through Export as on a single file, which leaves out accepted edits and the target size.

**Built** on `build/alpha-export`, CI green, and tried in the real Windows app by a walkthrough: the exported token equals the generated one pixel for pixel, and an edit across its outline is cut there after a warning. Merged on 2026-12-23, with [ADR 0008](../architecture/adr/0008-export-transparency.md). Two pictures are in the working area (#69): `briefs/78-alpha-export-before-after.png`, and the warning in the app, `briefs/78-alpha-export-warning.png`.

**One more choice, only with A.** An edit that draws over the token's outline is cut off there, and the app says so.

- **A1. Say it before the export (pick).** The export plan reads the edits, and sometimes the base image, once each time the layers change.
- A2. Check only when the export starts. It needs no extra memory while you edit, but you hear of it too late to act.

### D2. Token and item presets — ✅ A
The spec is [token-item-presets](../specs/token-item-presets.md), with 15 questions and a pick for each (§15). A preset fills in the New image tab and the export settings in one step: helper ticks, shape, background, reference packs, format and px per square. Tokens also get a *creature size* of ½ to 4 squares, which sets the size of the exported file.

- **A. Accept the picks (pick).** These shape the build most:

| Question | Pick | Otherwise |
|---|---|---|
| 01 | Applying a preset copies its values. Editing the preset later changes no project | A live link, which would also change finished projects |
| 03 | A new token or item starts with a preset, chosen in the name dialog. This changes #60, where every helper starts unticked | "No preset" until you pick one |
| 04 | Creature size belongs to the project, so one preset serves every creature | It's part of the preset, so you need one preset per size |
| 02 | Your own presets stay on the machine where you made them, like your helpers | In the synced library, where your helpers aren't |
| 13–15 | Export, New image and Asset project get the small changes listed in §8 | Fewer changes, but the size is kept in two places and each new token takes one more step |

- B. Accept, except for the ones you name.

**It needs D1 = A.** Without transparent Export, a token at its creature size comes out over grey.

### D3. Which version your installed app offers — ✅ A
Every build is held until it is promoted ([ADR 0007](../architecture/adr/0007-release-promotion.md)). The app offers v0.1.568 today.

- **A. Promote v0.1.621 now (pick).** Done on 2026-12-23. It has everything merged so far: saves keep the latest prompt and mask, saved model settings survive a failed load, the New image fixes, a reopened project is centred, search on Home, the log file with Copy diagnostics, Mac wording. CI, the walkthroughs and a dry run of the promote check passed on it. Project files keep their format.
- B. Wait until transparent Export and the presets are in.

The walkthroughs run on Windows. On macOS nobody has tried the update itself, the Keychain prompt, a start from Finder or a real drag from Finder; they are in the list at the end. A version can be withdrawn: the app stops offering it, but an app that already updated keeps it.

## Accept the remaining picks as written
Open since 2026-11-10. I found no answer in the decisions log, the specs or the code.

| Question | Pick |
|---|---|
| The chat's child process gets the user's whole environment, `ANTHROPIC_BASE_URL`, auth tokens and Bedrock/Vertex switches included (FR-PRM-34) | Strip those and `NODE_OPTIONS`, and warn when they are found |
| A pre-release of the minimum Claude Code version (`2.1.319-beta`) | Refuse it |
| FR-PRM-32 (how the chat backend is chosen) and the code differ | Change the spec to match the code |
| The status bar says "Mask saved" after a pick | Keep it |
| A test for one chat window at a time needs Tauri's mock runtime, a new dev feature | Drop it: the chat has been a docked panel since #61 |
| Glossary: *quarantine* (spool), *Fetch again*, *unconfirmed submit*, *Promote* / *held* / *Withdraw*, *Log file*, *Diagnostics*, *outline* and *walk* (#78) | Add them |
| Search on Home (FR-PRJ-69): opening a project clears it, creating one clears it, and Ctrl+F does nothing while another text field has focus | Keep all three |
| A dismissed job whose fetch failed leaves the tracker, so its error can't be seen afterwards | Fine |
| A References trash file whose move and rollback both failed stays in the trash folder, only logged | Acceptable |
| "Chat busy in another project" is known only to the UI | Later |
| At 1280 px, with the left panel and the chat open, the canvas is about 244 px wide | Leave it |
| #61's integrator calls: Undo for Discard all is lost on a restart; a dropped base image keeps its file name; New chat ends the backend session | Keep them |
| File the `image-webp` 16384 px bug upstream (OQ-IMG-12) | Not now |

**Rulings to confirm:** R28–R45, R75–R112 and R119–R171 in [rulings.md](rulings.md). The ones you'd notice most: R101 (quitting closes the project first), R102 (a lost job is never resubmitted by Retry), R98 (undo leaves the New image draft alone), and from this batch:
- R164: a save or an accept pressed while the project closes or switches does nothing.
- R167: in New image, too, the confirm dialog closes when its estimate goes away, for example offline.
- R169: a fitted canvas stays fitted when the picker or a panel changes its size, until you zoom or pan.

**Added on my own pick:** fixes for bugs that the batch's checks and reviews turned up (BL-75, BL-76, BL-80, BL-83), shorter Windows CI jobs (BL-78) and a walkthrough for changing the library folder (BL-79). The CI task also changed one function in `pf-imaging`; the pixels are the same (R168). In the presets spec, the build split now lets the window part start next to the core (§14).

## Checks only the owner can do
- BL-63: the update flow in the installed app, including the Keychain prompt.
- BL-65: the prompt chat on macOS, started from Finder.
- BL-69: diagnostics, Mac wording and the search field in the installed app (#78).
- One real drag from Finder onto the left panel (#61).

## After your answers
The orchestrator logs them and applies the spec and glossary changes. The presets build started with D2; its state is on the [board](status.md).
