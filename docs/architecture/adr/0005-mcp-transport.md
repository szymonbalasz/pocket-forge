# ADR 0005: MCP transport, discovery and auth

> Status: **accepted** 2026-12-04 (#67): the bold picks as written; dependencies `hyper`, `hyper-util`, `getrandom`. Input: #3, #36, #66, [ADR 0002](0002-desktop-stack.md), the [MCP transport research](../../research/mcp-transport.md), the [MCP endpoint spec](../../specs/mcp-endpoint.md). Option letters and terms match the spec (OQ-MCP-01, 09, 24): *MCP endpoint*, *bridge*, *endpoint file*.

## Context

- #66: an agent in a Claude Code session in **another repo** drives the running app through MCP. The endpoint only adapts existing core commands (ADR 0002); `Core::dispatch(name, json)` already exists for this.
- The app may be closed when the session starts, may be restarted during it, and dev worktrees run their own instances (`PF_DATA_DIR`, dev slots).
- #3: no separately managed localhost server for normal use.

## Options

| Option (spec OQ-MCP-01) | How | For | Against |
|---|---|---|---|
| **A. Stdio bridge → loopback HTTP** | Claude Code spawns the bridge; the bridge reads `<data-dir>/mcp-endpoint.json` on every call and forwards it to the app over `127.0.0.1` on a dynamic port | Always connects; a clear "isn't running" error; survives restarts and crashes; dynamic port; `PF_DATA_DIR` picks the instance; the token never leaves the data dir | One more process per session |
| B. Stdio bridge → named pipe | As A, but the bridge-to-app leg is a current-user pipe | No port at all | tokio `net` feature and a rewrite; not measured |
| C. Loopback HTTP, direct | The app serves MCP Streamable HTTP; Claude Code connects with `--transport http` | No extra process; the least code | Needs a fixed port per data dir (dev slots, collisions) and a stable token in `~/.claude.json`. App down at session start → server *failed*, no tools (a later retry was seen in `-p` sessions; interactive is unknown) |

**Bridge form** (spec OQ-MCP-09): **A. the app exe with `--mcp-stdio`** (measured, also as a GUI-subsystem exe as in release; a running bridge locks the exe) / B. a separate small exe (locks less; a second artifact; its tool list can drift; not built).

The research measured A (with the app exe as the bridge) and C end to end with `claude -p`. B and the separate exe were not built. Interactive sessions and the default data dir are owner probes (spec §13).

## Decision (proposed)

**Option A, with the app exe as the bridge.**

- **Transport.** stdio between Claude Code and the bridge (`pocket-forge --mcp-stdio`). Loopback HTTP between the bridge and the app, bound to `127.0.0.1` only, on a dynamic port.
- **Discovery.** The app writes the endpoint file `<data-dir>/mcp-endpoint.json` (port, token, pid, version) atomically at start and removes it at exit if it still owns it. The bridge resolves `<data-dir>` exactly as the app does (`PF_DATA_DIR`, else the default) and re-reads the file on every call.
- **Auth.** A per-launch token of at least 128 bits from the OS RNG, required as `Authorization: Bearer`. Requests with an `Origin` header are refused (browser pages, DNS rebinding); the spec also checks `Host`.
- **When the app is down,** the bridge still completes `initialize` and `tools/list`, and every `tools/call` returns `isError: true` with "Pocket Forge isn't running".
- **On/off:** a Settings switch, off by default in every build; dev and test builds also switch it on with `PF_MCP=1` (spec FR-MCP-02, OQ-MCP-04).
- **One-time setup (owner):** `claude mcp add forge --scope user -- "<install-dir>\pocket-forge.exe" --mcp-stdio`.

## #3 reading (proposed, for the owner to confirm: spec OQ-MCP-30)

- **No conflict.** The listener lives inside the app process, starts and stops with it, and needs no setup, port choice or management. The user never runs a server, and normal use doesn't need it. #3 excluded a separate server the user has to manage, which this isn't.
- It is still a new local attack surface. Loopback-only binding, the token and the `Origin` refusal keep it to processes of the same user that can read `<data-dir>`. They could read the library anyway.

## Consequences

- **Input schemas:** the registry has none today. The spec picks hand-written schemas per tool (OQ-MCP-07 A); `schemars` stays a candidate only.
- **Dev:** the MCP entry for a worktree points at a copy of the exe (or an installed build) with `-e PF_DATA_DIR=<worktree>\.pf-dev\data`, never at `target\debug`. Otherwise a connected session blocks rebuilds.
- **Install and update:** replacing the exe must rename the old one first, because a running bridge holds it open. That is the install script's job, not the app's (spec §11).
- **Two instances on one data dir:** the second doesn't take the endpoint file and serves no MCP (spec FR-MCP-06, OQ-MCP-03).
- **Debug and walk builds:** a debug exe started without Vite shows an error page but serves MCP. Walks that need the UI use `corepack pnpm dev`.
- **Dependencies:** none added by the spike. Candidates are in the research and the spec (OQ-MCP-26); each needs the owner's OK (AGENTS §3.5).

## Open questions

Moved into the spec: on by default (OQ-MCP-04), allowlist (OQ-MCP-06), two instances (OQ-MCP-03), TCP vs pipe (OQ-MCP-01), glossary (OQ-MCP-24), interactive probe (spec §13).
