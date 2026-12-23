# Roadmap

> Status: **current.** Updated at each gate.

```mermaid
graph LR
  K[0 Kickoff] --> SP[1a Spikes] --> C[1b Specs] --> S[2 Skeleton] --> M1[3 Milestone loop]
  M1 --> G[4 New images, prompt help] --> M[5 MCP endpoint] --> U[App updates, project-aware chat]
  U --> B[Improvement batch #78]
  B --> T[Token and item presets] --> AN[Animated tokens] --> R[Rest of tier A]
```

| Phase | Content | State |
|---|---|---|
| 0 Kickoff | [Kickoff questions](kickoff-questions.md), tiers, vision | ✅ done |
| 1a Spikes | Scenario API, video, canvas and imaging spikes → ADRs 0001–0004 | ✅ done |
| 1b Conventions + foundation specs | AGENTS §9. Specs: asset-project, editor-canvas, region-edit, provider, export | ✅ done (#40) |
| 2 Skeleton | Workspace, Tauri and UI shell, core commands, fake provider, CI | ✅ done |
| 3 Milestone loop | The MVP scenario in [vision.md](vision.md), plus reference packs (#51) | ✅ merged, walkthroughs passed. The owner has used it for real edits since 2026-11-09 (#57). No formal acceptance run is recorded |
| 4 New images and prompt help | New-asset generation, prompt helpers and prompt chat (#58–#60) | ✅ done |
| 5 MCP endpoint | An outside agent can use the running app (#66–#69) | ✅ done |
| App updates | Published macOS builds, updated from inside the app (#70–#73) | ✅ done |
| Project-aware prompt chat | Overview image, edit log, project brief, chat history (#77) | ✅ merged; an owner check is open (BL-67) |
| **Improvement batch** | Walkthroughs in CI, held releases, transparent Export, library search, log file, fixes (#78) | ✅ merged; the rest of its [gate](agents/gate-78.md) is with the owner |
| **Token and item presets** | [Spec](specs/token-item-presets.md) accepted (#79) | ⏳ now, see the [board](agents/status.md) |
| Next | Animated tokens (#27) | |
| Later in tier A | Art recipes, layer move/scale/rotate, cropping, parts, tags, drawing tools ([tiers](feature-tiers.md)) | |

## Spec dependencies (phase 1b)

```mermaid
graph LR
  PRJ[asset-project] --> EDT[editor-canvas]
  PRJ --> RGN[region-edit]
  PRV[provider] --> RGN
  EDT --> RGN
  PRJ --> EXP[export]
```
