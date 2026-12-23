# Architecture decision records

**Accepted ADRs are law.** Change one only through a superseding ADR, and only the owner accepts.
Agents draft `proposed-<slug>.md`. The orchestrator numbers an ADR (`NNNN-<slug>.md`) when it is accepted.

| # | Area | Status | Input |
|---|---|---|---|
| [0001](0001-provider-integration.md) | Provider integration: REST adapter in the Rust core | **accepted** | [research](../../research/scenario-api.md), KQ-04 |
| [0002](0002-desktop-stack.md) | Desktop stack: Tauri 2, Rust, React + TS + Vite, pnpm, Konva | **accepted** | KQ-30–32 |
| [0003](0003-canvas-library.md) | Canvas: Konva over a Rust-served tile pyramid | **accepted** | [research](../../research/canvas-library.md) |
| [0004](0004-large-image-strategy.md) | Large-image strategy: tiles, regions, patch blend, strip export, animated export | **accepted**, partly changed by 0008 | [research](../../research/rust-imaging.md) |
| [0005](0005-mcp-transport.md) | MCP transport: stdio bridge (the app exe) → loopback HTTP, endpoint file, per-launch token | **accepted** | [research](../../research/mcp-transport.md), #66, #67 |
| [0006](0006-app-updates.md) | App updates: tauri-plugin-updater + GitHub Releases from CI (macOS) | **accepted**, partly changed by 0007 | spike/updater, #70, #71 |
| [0007](0007-release-promotion.md) | Releases are held as pre-releases until promoted | **accepted** | #78 |
| [0008](0008-export-transparency.md) | Exports keep the base image's transparency | **accepted** | #78, #79 |
| — | Asset project format and library storage | planned (phase 1b spec) | #13, #16, #18, #19 |
| — | Secrets (provider credentials) | planned | KQ-05 (Credential Manager) |
| — | Test strategy and CI | planned (AGENTS §9) | KQ-24, KQ-33, KQ-34 |
