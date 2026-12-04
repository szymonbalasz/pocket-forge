# Research: MCP transport from an outside Claude Code session (#36, #66)

> Spike `spike/mcp-transport`, measured 2026-12-04 on Windows 11 with Claude Code 2.1.336 and a debug build, using the fake provider and `PF_DATA_DIR` / `PF_LIBRARY_DIR` inside the worktree. The throwaway code is the branch's first commit (`app/src-tauri/src/mcp.rs`, never merged). The test clients and MCP configs lived in `%TEMP%/pocket-forge/spike-mcp/`, outside the repo.
> Question: what is the cheapest connection that works from a Claude Code session whose cwd is **not** this repo to a running Pocket Forge, so an outside agent can call core commands in the live app?

## Recommendation

**B. A stdio bridge in the app exe, `pocket-forge --mcp-stdio`.** Claude Code spawns it. It finds the running app through a lock file `<data-dir>/mcp-endpoint.json` (port, token, pid), which it re-reads on every call, and forwards the call over loopback HTTP with the per-launch token. The proposal is in [proposed-mcp-transport.md](../architecture/adr/proposed-mcp-transport.md).

- It is the only option that behaves well when the app is down: the server still connects and its tools are listed, and each call returns *"Pocket Forge isn't running … Start it and call again."*
- It survives app restarts inside one Claude session, including a crash that leaves a stale lock file, a new port and a new token. No reconnect is needed.
- It needs no fixed port and no dev-slot arithmetic, and no secret goes into Claude Code's config. `PF_DATA_DIR` in the MCP entry chooses which app instance it talks to.

## What was built (throwaway)

- **The in-app listener (serves both options).** It is started in Tauri `setup` after `app.manage(core)` and binds `127.0.0.1:0` (or `PF_MCP_PORT`). It writes the lock file atomically (temp file + rename) and removes it on `RunEvent::Exit` only if the pid in it is still its own.
- **Hand-rolled HTTP/1.1 on `std::net`**, one thread per connection. It requires `Authorization: Bearer <token>`, refuses any request with an `Origin` header (403), returns 405 for GET/DELETE (no SSE), 202 for notifications, and otherwise plain `application/json`.
- **JSON-RPC.** It answers `initialize`, `ping`, `tools/list` and `tools/call`, and returns -32601 for unknown methods. `tools/call` goes through the existing `Core::dispatch(name, json)`. The spike's read-only allowlist is `app_info`, `library_get_config` and `library_list_projects`; anything else gets -32602. A failed core command is a tool result with `isError: true`.
- **The bridge** is a branch in `main.rs` that runs before Tauri starts. It answers `initialize`, `ping` and `tools/list` locally and forwards `tools/call` to the app. stdout carries only JSON-RPC lines; logs go to stderr.
- **No new dependencies**: std, `serde_json` and `tauri` only.

## Results

| Check | A: loopback HTTP (direct) | B: stdio bridge |
|---|---|---|
| Raw JSON-RPC client: `initialize`, `tools/list`, `app_info`, `library_get_config` | ✅ (401 without token, 403 with `Origin`, 405 on GET) | ✅ (all six replies within ~25 ms of the bridge's first answer, debug build) |
| `claude -p` from a cwd in `%TEMP%`, `--strict-mcp-config` | ✅ `connected`, 3 tools, `app_info` answered by the live core | ✅ same |
| The same under `corepack pnpm dev` (Vite + `tauri dev`, UI loaded) | ✅ | ✅ |
| **App down at session start** | Server `failed` (ECONNREFUSED), **0 tools**; the model only sees "failed to connect" | Server `connected`, 3 tools; each call returns the clear "isn't running" error |
| **App started later, same session** (`-p`, stream-json, multi-turn) | Worked on the next turn, but **only with a fixed port and a fixed token** (`PF_MCP_PORT`, `PF_MCP_TOKEN`); a fresh launch otherwise changes both | ✅ next call answered; no reconnect needed |
| **App killed (`taskkill /F`), stale lock file left** | The call fails with ECONNREFUSED | The call returns "isn't running" (connect refused → treated as down) |
| **Killed, then started again** (new port and token) | ✅ only with a fixed port and token | ✅ one bridge process across both app runs |
| Clean close | The lock file is removed | The lock file is removed |
| **Two instances, different data dirs** | Need two fixed ports | ✅ each MCP entry's `PF_DATA_DIR` reaches its own instance |
| **Two instances, same data dir** | Not measured. With a fixed port and *different* data dirs, the second instance failed to bind (warning only, no MCP); whether the first kept serving wasn't checked | The last one started owns the lock. Closing it removes the lock, and **the first, still running, becomes unreachable** |
| **Dev slots** | Port must be derived per slot (e.g. base + slot) and kept free | Not affected: the port is dynamic and found through the data dir |

Notes on the table:

- **Multi-turn retry (`-p`, stream-json).** The init event came again every turn. A server that had *failed* was retried on the next turn and connected. A server that was *connected* when the app died was not re-probed: it still showed `connected`, and the call failed with ECONNREFUSED.
- **Interactive sessions: unknown.** The docs don't say whether a failed HTTP server is retried later in the session; the owner probe below decides.
- **Liveness.** No pid check is needed. A refused connect, or an HTTP answer other than 200/202 (a reused port behind a different app gets 401), means "not running". A pid check would need `unsafe` or `windows-sys` in the app crate.

## Windows findings

- **A GUI-subsystem exe works as a stdio server.** A 10-line `rustc` probe with `#![windows_subsystem = "windows"]`, spawned with pipes from bash and from Node, echoed stdin to stdout and wrote stderr. Then the app itself was rebuilt with the attribute unconditional (as in release) and the raw client ran `--mcp-stdio` against it: all six replies came back correctly. So the app exe can be the bridge; stdio needs no separate binary. No console window is expected for a GUI-subsystem exe (not checked by eye). The first spawn after that rebuild took ~2.3 s to answer, probably a first-run scan; later spawns answered in milliseconds.
- **Not measured:** a real release build (optimised, `frontendDist`) as the bridge, and the default data dir. Every run set `PF_DATA_DIR`, but the picked `claude mcp add` line relies on the default (`%LOCALAPPDATA%\pocket-forge`).
- **A connected bridge locks the exe.** While a bridge process from `target/debug/pocket-forge.exe` was running, `cargo build` failed with *failed to remove file … Access is denied (os error 5)*. Two consequences:
  - In dev, a live Claude session blocks `tauri dev` rebuilds if the MCP entry points at the worktree's debug exe. Point it at a copy of the exe, or at an installed build, instead.
  - A reinstall over an exe that a bridge is running from fails the same way. The installer or reinstall step must rename the old exe first (Windows allows renaming a running exe), or the user must end the Claude sessions.
- **A debug exe started without Vite shows "localhost refused to connect"** in its window: it loads `devUrl`. The core and the MCP listener work normally. That matters for the walkthrough plan: walks need `corepack pnpm dev`, or a build with `frontendDist`.
- **Background shells.** An app started from the agent's background Bash exited cleanly a few seconds later (cause not found). Started with `Start-Process`, or as a detached Node child, it stayed up.
- **`--strict-mcp-config` still loaded a plugin's MCP server** next to `forge`. Harmless, but it isn't a fully clean room.

## The `claude mcp add` line per option (not run)

- **B, installed app (pick):** `claude mcp add forge --scope user -- "<install-dir>\pocket-forge.exe" --mcp-stdio`
- **B, a dev worktree:** `claude mcp add forge-dev --scope user -e PF_DATA_DIR=<worktree>\.pf-dev\data -- "<copy-of-the-exe>" --mcp-stdio` (not the worktree's `target\debug` exe; see the exe lock above).
- **A:** `claude mcp add --transport http forge --scope user http://127.0.0.1:<fixed-port>/mcp --header "Authorization: Bearer <stable-token>"`. This needs a fixed port per data dir and a token stored in `~/.claude.json`. Claude Code's documented `headersHelper` could read a per-launch token from the lock file instead, but the URL's port still has to be fixed (not measured).
- `--scope user` works from any repo; `--scope local`, run in the VTT repo, limits it to that repo.

## Owner probe (interactive session, still open)

From a folder outside this repo, with the app **closed**:

```sh
claude --mcp-config <file> --strict-mcp-config --allowedTools "mcp__forge__*"
```

- Ask for `app_info`, start the app, then ask again without `/mcp`. Do this once with the B config and once with an A config (fixed port and token).
- Expected: B answers the second ask (its server never fails). For A it is unknown: the docs don't cover a later retry of a server that failed at start.
- Also check the picked line without `PF_DATA_DIR`: an installed app on the default data dir.

## Dependency candidates for the real build (named only, none added)

| Candidate | Why | Note |
|---|---|---|
| `rmcp` (official Rust MCP SDK) | Protocol types, stdio and Streamable HTTP server, `tools/list` plumbing | New; brings `schemars` and usually `axum` for HTTP |
| `schemars` | Input schemas for `tools/list`, derived from each command's `Input` type (the registry has none today) | Already in `Cargo.lock` (transitively) |
| `hyper` + `hyper-util` (server features) or `tiny_http` | A real HTTP/1.1 server instead of the hand-rolled one | `hyper` is already in the lock file via `reqwest`; `tiny_http` is new but sync and small |
| `getrandom` | The per-launch token from the OS RNG (the spike hashed std `RandomState` keys) | Already in `Cargo.lock` |
| `tokio` `net` feature | A named pipe for the bridge-to-app leg instead of loopback TCP (no port at all) | `tokio` is approved (#38); this is only a feature flag |

The hand-rolled HTTP is ~120 lines and was enough for this spike. A real build should not keep it: chunked bodies, keep-alive and timeouts are all missing.
