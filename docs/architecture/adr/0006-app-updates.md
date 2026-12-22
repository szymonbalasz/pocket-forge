# ADR 0006: App updates and the release channel

> Status: **accepted** 2026-12-15 (#71). *Channel* and *Pre-release labelling* are changed by [ADR 0007](0007-release-promotion.md) (#78). The owner's picks are in #70. Input: [ADR 0002](0002-desktop-stack.md), [ADR 0005](0005-mcp-transport.md) and the `spike/updater` spike (branch not merged; its evidence is kept outside the repo).

## Context

- The owner runs a release build from `/Applications` on an Apple Silicon Mac. It gets refreshed only when the orchestrator runs an out-of-repo install script, so the installed app falls behind `main`.
- The owner wants a button in the app instead. A background poller on the Mac was rejected because it adds mental overhead.
- The app is ad-hoc signed and has no Apple Developer ID. The repo is public.

## Options

| Option | For | Against |
|---|---|---|
| **A. `tauri-plugin-updater` + GitHub Releases built by CI** | Official Tauri plugin. Updates are signature-checked (minisign). Nothing is built on the owner's Mac. | New dependency. The releases are public. |
| B. A button that runs a local build script | No CI or release work | Puts one machine's build setup inside the product, and every update is a 4-minute local build. |

## Decision

**Option A.**

- **Channel.** A `release-mac` job in `ci.yml` runs on every push to `main` once all test jobs are green. It publishes a GitHub Release holding `.app.tar.gz`, `.sig` and `latest.json`. It skips when an equal or higher version is already released. The app reads `releases/latest/download/latest.json`.
- **Version.** CI injects `0.1.<run number>`, and nothing is committed. `app_info` reports the injected version and the commit (`PF_BUILD_VERSION`, `PF_BUILD_COMMIT`). Local builds keep `0.1.0`.
- **Signing.** Update archives are signed with a Tauri updater key. The private key and its password are repo secrets that the owner sets. The public key goes in `tauri.conf.json`. The app bundle stays ad-hoc signed.
- **Where it lives.** The updater is a Tauri plugin, and `pf-core` has no Tauri dependency (§9). So the feature uses app-level commands in the Tauri layer (`app_update_check`, `app_update_install`, next to `app_exit`), called only through `api/`. MCP does not expose them.
- **Install.** The UI runs the app's close guards first. Then install calls `request_restart()`, which stops MCP and removes the endpoint file. `restart()` would skip both.
- **Scope.** Release builds on macOS only. Dev and test builds and Windows never check for updates. Windows releases are deferred.
- **Licence.** The MIT `LICENSE` at the repo root (since ADR 0001) covers the releases.

## Consequences

- **Every green `main` becomes a release** to everyone who installed the app.
- **Keychain prompt per update (accepted, #70).** Without a Team ID, a Keychain item is bound to the build that wrote it, so after each update macOS asks once before the app reads the Scenario key. The spike tried a stable self-signed certificate and an any-app ACL, and neither avoids the prompt. An Apple Developer ID ($99/yr) removes the prompt and also allows notarization. That is a separate decision, deferred.
- **First install.** A browser download of an ad-hoc-signed app is quarantined and blocked by Gatekeeper ("Open Anyway" in Privacy & Security). The out-of-repo install script stays as the owner's one-time bootstrap. Updates themselves carry no quarantine flag.
- **Pre-release labelling.** GitHub's `releases/latest` URL skips releases marked *pre-release*. So releases are published as normal releases, and the 0.x version plus the release notes mark them as personal pre-1.0 builds.
- **MCP bridge.** A running bridge (`… --mcp-stdio`) keeps working while the bundle is replaced, and picks up the new binary when it restarts.
- **CI cost.** About 6–9 min of macOS runner time per green `main` (about 15 cold). Free on a public repo.
