# Pocket Forge

A desktop asset studio for preparing D&D sessions. It generates, refines, organises and reuses campaign artwork (battlemaps, tokens, item art) through deliberate, controlled AI-assisted iteration.

**Status:** pre-alpha. The skeleton runs: import an image, open it as an asset project, pan and zoom, save and reopen.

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

Planned platforms: Windows first, then macOS. Development already works on both, and CI builds and tests both.

Licence: [MIT](LICENSE).
