# ADR (proposed): MCP transport, discovery and auth

> Status: **proposed** 2026-12-04. Input: #3, #36, #66, [ADR 0002](0002-desktop-stack.md), the [MCP transport research](../../research/mcp-transport.md). The owner decides.

## Context

- #66: an agent in a Claude Code session in **another repo** drives the running app through MCP. The endpoint only adapts existing core commands (ADR 0002); `Core::dispatch(name, json)` already exists for this.
- The app may be closed when the session starts, may be restarted during it, and dev worktrees run their own instances (`PF_DATA_DIR`, dev slots).
- #3: no separately managed localhost server for normal use.

## Options

| Option | How | For | Against |
|---|---|---|---|
| A. Loopback HTTP, direct | The app serves MCP Streamable HTTP on `127.0.0.1`; Claude Code connects with `--transport http` | No extra process; the least code | Needs a fixed port per data dir (dev slots, collisions) and a stable token in `~/.claude.json`. App down at session start → server *failed*, no tools (a later retry was seen in `-p` sessions; interactive is unknown) |
| **B. Stdio bridge in the app exe + loopback HTTP behind it** | Claude Code spawns `pocket-forge --mcp-stdio`; the bridge reads `<data-dir>/mcp-endpoint.json` on every call and forwards it to the app | Always connects; a clear "isn't running" error; survives restarts and crashes; dynamic port; `PF_DATA_DIR` picks the instance; the token never leaves the data dir | One more process per session. A running bridge locks the exe (rebuilds, reinstalls) |
| C. Separate bridge binary | Like B, but a small `pf-mcp` exe next to the app | Its exe changes rarely, so it locks less | A second artifact to build and ship; its tool list can drift from the app's |

The research measured A and B end to end with `claude -p` (the bridge also on the app built as a GUI-subsystem exe, as in release). C was not built. Interactive sessions and the default data dir are still owner probes.

## Decision (proposed)

**Option B.**

- **Transport.** stdio between Claude Code and the bridge. Loopback HTTP between the bridge and the app, bound to `127.0.0.1` only, on a dynamic port.
- **Discovery.** The app writes `<data-dir>/mcp-endpoint.json` (port, token, pid, version) atomically at start and removes it at exit if it still owns it. The bridge resolves `<data-dir>` exactly as the app does (`PF_DATA_DIR`, else the default) and re-reads the file on every call.
- **Auth.** A 128-bit token per app launch from the OS RNG, required as `Authorization: Bearer`. Requests with an `Origin` header are refused (browser pages, DNS rebinding).
- **When the app is down,** the bridge still completes `initialize` and `tools/list`, and every `tools/call` returns `isError: true` with "Pocket Forge isn't running".
- **One-time setup (owner):** `claude mcp add forge --scope user -- "<install-dir>\pocket-forge.exe" --mcp-stdio`.

## #3 reading (proposed, for the owner to confirm)

- **No conflict.** The listener lives inside the app process, starts and stops with it, and needs no setup, port choice or management. The user never runs a server, and normal use doesn't need it. #3 excluded a separate server the user has to manage, which this isn't.
- It is still a new local attack surface. Loopback-only binding, the token and the `Origin` refusal keep it to processes of the same user that can read `<data-dir>`. They could read the library anyway.

## Consequences

- **Every command the endpoint exposes needs an input schema.** The registry has none today. This is an open question for the MCP spec; the candidate is `schemars`.
- **Dev:** the MCP entry for a worktree points at a copy of the exe (or an installed build) with `-e PF_DATA_DIR=<worktree>\.pf-dev\data`, never at `target\debug`. Otherwise a connected session blocks rebuilds.
- **Install and update:** replacing the exe must rename the old one first, because a running bridge holds it open.
- **Two instances on one data dir** break discovery: the last one owns the lock, and when it closes the first becomes unreachable. The spec must pick a rule, for example one instance per data dir.
- **Debug and walk builds:** a debug exe started without Vite shows an error page but serves MCP. Walks that need the UI still use `corepack pnpm dev`.
- **Not added by the spike:** dependencies (candidates in the research). Each needs the owner's OK (AGENTS §3.5).

## Open questions

| # | Question | Pick | Tradeoff |
|---|---|---|---|
| OQ-MCPT-01 | Is the listener on by default in release builds? | **A Settings switch, off by default; always on in dev builds** | One click before first use vs a listening socket in every install (#8: others may install) |
| OQ-MCPT-02 | Which exposure is in scope: the whole registry, or an allowlist? | **An explicit allowlist in the MCP spec** (no credential commands, no `*_fake_*`) | More upkeep vs no accidental exposure of `provider_credentials_*` or deletes |
| OQ-MCPT-03 | Same data dir, two instances | **The second instance doesn't take the lock; it warns and serves no MCP** | Simple vs the agent can't reach the second window |
| OQ-MCPT-04 | Bridge-to-app leg: loopback TCP or named pipe? | **Loopback TCP** (measured) | Works today with std vs a named pipe needs no port, but needs the `tokio` `net` feature and a rewrite |
| OQ-MCPT-05 | Glossary: *MCP endpoint*, *stdio bridge*, *endpoint lock file* | **Add all three** | Three new terms vs prose that drifts |
| OQ-MCPT-06 | Interactive-session behaviour (owner probe in the research) | **Run the probe before the gate** | Five minutes vs an assumption about `/mcp` reconnect |
