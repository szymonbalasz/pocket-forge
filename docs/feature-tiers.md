# Feature tiers

> Status: **owner-ranked** (#29). Only the *Owner* column counts. Change a tier only with the owner's OK.

| Tier | Meaning |
|---|---|
| **S** | MVP: a **full implementation** of the vertical slice (the first milestone loop), not a cut-down prototype (#37) |
| **A** | soon after the MVP |
| **B** | only if nearly free |
| **C** | eventually |
| **D** | unlikely |
| **F** | never |

| Feature | Proposed | Owner |
|---|---|---|
| Open an existing image as an asset project | S | S |
| Zoom, pan, view at intended display size | S | S |
| Paint and adjust masks (brush, erase, feather) | S | S |
| Localised edit of a masked region via Scenario | S | S |
| Region extraction with context for large images (section-based editing) | S | S |
| Candidate comparison (before/after, pick) | S | S |
| Accept a candidate as a positioned patch layer | S | S |
| Save and reopen the asset project (layers, masks, prompts, settings, revisions) | S | S |
| Undo within a session | S | S |
| Flattened export at full resolution | S | S |
| Visible job status and cost; user-controlled retry | S | S |
| Image layers: move, scale, rotate, opacity, visibility | A | A |
| Cropping | A | A |
| Sections for Maps, Tokens, Items; project-as-folder layout; home grid with project thumbnails; iteration tracker (#44, #45) | — | **S** |
| Library: previews, search | A | A (search now, #78) |
| Parts: reusable cut-outs placed on other projects (#45) | — | A |
| Art recipes (style text, references, constraints, output, settings) | A | A |
| Reference packs + project references attached to requests; roles where the model exposes them (#51) | A | **S** |
| Prompt preview and editing of the final submitted prompt | S? | S |
| Model capability discovery (controls reflect the model) | A | **S** (#37) |
| Structural sketch: import or draw | A | A |
| Basic brushes, sketches and shapes | A | A |
| Tags and collections | A | A |
| Token workflow and presets | A | A (next, #78) |
| Item art workflow and presets | A | A (next, #78) |
| Text-to-image generation of a new asset | A | **next phase** (#52, #59) |
| Prompt helpers (presets) and prompt chat (Claude Code headless) | — | **next phase** (#58) |
| Joining / overlapping map sections (map extension) | B | B |
| Comments / notes pinned to image locations | B | B |
| Links to campaign subjects (locations, NPCs, items) | B | B |
| Export at a chosen px per square, plain image files (#26) | S | S |
| Transparent project Export: PNG and WebP keep a token's transparency (#78) | — | A (now) |
| Animated tokens, exported as animated WebP (#25, #27) | A | A (after token and item presets, #78) |
| Animated map elements, whole maps, item art (#27) | A | A (after tokens) |
| Animated GIF export (#25) | B | B |
| Motion source: provider video model and/or in-app looping layers | ? (KQ-39) | open (KQ-39) |
| Grid metadata and overlay | B | B |
| MCP endpoint in the running app so an external agent can iterate on prompts, model choice and settings (#36) | A | A (started now, #66) |
| In-app updates: Settings shows the version, checks once per launch and installs a newer promoted version with one click (#70, ADR 0006, ADR 0007) | — | **A** (now, #73) |
| Log file and "Copy diagnostics" (#78) | — | A (now) |
| macOS build | C | C |
| Cards | C | C |
| Other generation providers | C | C |
| Custom-model training on approved art | C | C |
| Built-in VTT / multiplayer | F | F |
