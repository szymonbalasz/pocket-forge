# Pocket Forge

A desktop asset studio for preparing D&D sessions. It generates, refines, organises and reuses campaign artwork (battlemaps, tokens, item art) through deliberate, controlled AI-assisted iteration.

**Status:** pre-1.0. The main loop works end to end: import an image or generate one, edit a masked region through Scenario, compare the results, accept one as a patch layer, and export a file for your VTT. There are also reference packs, prompt helpers, an opt-in prompt chat, and an MCP endpoint that lets an outside agent use the running app.

## Develop

Needs Node 24 or later with corepack (Node 25+ no longer ships it: `npm install -g corepack`), Rust (`rust-toolchain.toml` pins it; rustup installs it), and WebView2 on Windows or the Xcode Command Line Tools on macOS (`xcode-select --install`).

```sh
corepack pnpm install
corepack pnpm env:init      # claims a dev port and a .pf-dev/ data + library folder for this worktree
corepack pnpm dev           # Vite + the Tauri window, on the fake provider
corepack pnpm check         # targeted checks for what you changed (--all for everything)
corepack pnpm e2e           # Playwright on the UI with a mocked core
corepack pnpm tauri:smoke   # build the app and check the window loads
corepack pnpm fixtures      # generate fixture images into fixtures/generated/
```

Build conventions: [AGENTS.md §9](AGENTS.md#9-build-conventions).

- Vision: [docs/vision.md](docs/vision.md)
- How the project is built: [docs/process.md](docs/process.md)
- Contributor and agent rules: [AGENTS.md](AGENTS.md)

Platforms: published builds are for macOS on Apple silicon, with updates from inside the app. CI also builds and tests Windows, which has no published build yet.

Licence: [MIT](LICENSE).
