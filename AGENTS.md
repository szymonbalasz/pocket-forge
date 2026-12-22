# AGENTS.md

Read this first. It applies to every agent (orchestrator, spec, review, builder, test) and to human contributors.
`CLAUDE.md` only imports this file. Put new rules here.

Project: **Pocket Forge**. It is a desktop asset studio for preparing D&D sessions. It generates, refines, organises and reuses campaign art (battlemaps, tokens, item art).
Start with [docs/vision.md](docs/vision.md), [docs/feature-tiers.md](docs/feature-tiers.md) and [docs/process.md](docs/process.md).

---

## §1 How we talk

- We are two people discussing an idea. Keep replies short. If a reply needs more than about 15 lines, lead with the one decision that matters.
- Ask one or two questions at a time. When there are options, give 2–3, each with a one-line tradeoff, and **state your pick**.
- **Never present something undecided as decided.** Raise it as an open question.
- Batch decisions at gates. Don't drip-feed them.

## §2 How we write docs

- Each doc should be readable in five minutes. Use bullets over prose and tables where they help. Draw diagrams in Mermaid.
- Use only terms from [docs/glossary.md](docs/glossary.md). Don't invent synonyms. A new term starts as an open question.
- Use relative links.
- Make placeholders explicit: `> TODO (<phase>): …`.
- Number decisions in [docs/decisions-log.md](docs/decisions-log.md) and cite them by number (`#7`) instead of re-arguing them.

## §3 Hard rules

1. **This is a public repository.** Never commit anything personal or machine-specific:
   - absolute paths from anyone's machine (home folders, temp folders, OneDrive paths),
   - personal emails, usernames, machine names or campaign content that belongs to someone,
   - API keys, tokens, `.env` files or Scenario credentials.
   Use placeholders such as `<library-root>` or `<home>`. Personal working files belong outside the repo (for example in `%TEMP%/pocket-forge/`). `scripts/check-hygiene.sh` enforces part of this rule in CI.
2. **Accepted ADRs are law.** Change one only through a superseding ADR, and only the owner accepts ADRs.
3. **Scope is tier S** in [docs/feature-tiers.md](docs/feature-tiers.md). Anything else needs the owner's OK.
4. Agents propose and the owner decides. The orchestrator may settle trivial, local, technical questions itself. It logs each one as an *integrator ruling* and reports it at the next gate.
5. **Stop and ask** before starting a new phase, accepting or superseding an ADR, adding a new dependency, or doing anything destructive or outward-facing. If you're unsure, ask.
6. Never approve another agent's permission prompt on the owner's behalf.
7. Generation tests never spend real Scenario credits in CI. Use the fake provider and recorded fixtures.

## §4 Git, worktrees and agents

- **One task = one worktree = one agent = one branch.** Run at most 8 agents at once (about 6 builders plus up to 2 test agents, #50).
- Branch names: `spec/<feature>`, `build/<feature>`, `fix/<slug>`, `spike/<topic>`, `docs/<slug>`.
- **With herdr-core** (`HC_TERMINAL_ID` is set; read `hc --skill` first): create the worktree with `git worktree add .claude/worktrees/<slug> -b <branch> main` (git-excluded, inside the folder the owner already trusts, R150). Start the worker with
  `hc run --bg --name <slug> --cwd <worktree> claude "<task>" --permission-mode auto`.
  Start one worker first and read its screen before starting the rest.
- **Without herdr-core:** use plain `git worktree add ../pocket-forge-wt/<branch> -b <branch> main` (or a normal branch checkout). Follow the rest of this file as usual.
- The orchestrator stays on `main` at the repo root and doesn't do feature work.
- Briefs and long reports are files outside the repo, sent by path. Reports are ≤ 20 lines.
- Prefer fresh agents. End an agent when its task merges, then remove its worktree.

## §5 CI and merging

- **CI runs everything.** Locally, run only targeted checks (the tests touched by your diff, plus the one e2e test you're working on). Run heavy suites in CI only.
- Spread suites evenly across parallel GitHub Actions jobs and shards. When one job runs longer than about twice the median, rebalance.
- **Push the branch. CI runs on every branch push.** Watch it in the background (`gh run watch <run-id> --exit-status --interval 60`, or `gh run list --branch <b>`). Never sleep or poll in the foreground.
- **Merge locally, and only when the branch's CI is green.** The orchestrator runs `git merge --no-ff <branch>` on `main`, pushes, and tells active builders to merge `main` into their branch (never rebase a pushed branch, R151). PRs are optional, for example for outside contributors. No branch protection; use common sense (#28).
- **A red `main` gets fixed first**, before any new work.
- A test that passes only on retry is reported as **flaky** and gets a backlog row.

## §6 Spec work

- Specs are written just in time: phase N+1 is specced while phase N builds.
- Each spec agent writes ONE spec from [docs/specs/_template.md](docs/specs/_template.md) and edits only that spec.
- Front matter is the claim board: `status: unclaimed → claimed → draft → in-review → complete`. **Only the owner sets `complete`.**
- Number requirements `FR-<PREFIX>-NN`, and make each one testable.
- Open questions go in the spec's table, each with a **bold pick** and a one-line tradeoff. Never invent a decision.
- If you need something from another spec, record it as an open question that names that spec. Cross-cutting topics go to `docs/architecture/adr/proposed-<slug>.md`.

## §7 Review work

- Reviewers are read-only. They check specs or code against §8, the accepted ADRs, the glossary, tier S and the related specs.
- They report contradictions, scope creep, untestable FRs and cross-spec conflicts. Reports are ≤ 20 lines, most important first.

## §8 "Spec complete" checklist

- [ ] Every section is filled, or marked N/A with a reason. No TODOs remain.
- [ ] FRs are numbered and testable.
- [ ] The data and file effects are complete: what is written where, and what is recoverable.
- [ ] Every command/event is described, with failure behaviour.
- [ ] Crash mid-save, provider failure, offline and sync-conflict behaviour are stated.
- [ ] The test plan names fixtures (public-safe, no personal art) and an app walkthrough.
- [ ] No blocking open questions remain.
- [ ] It is consistent with the ADRs and the glossary, and readable in five minutes.

## §9 Build conventions

> Status: **approved** at the phase 1b gate (#40). It builds on [ADR 0002](docs/architecture/adr/0002-desktop-stack.md). The skeleton builder creates everything listed here.

**Layout and boundaries**

```
crates/pf-core/      domain: library, asset project, manifest, revisions, jobs; core commands. No Tauri dependency.
crates/pf-imaging/   image ops (ADR 0004): decode, tile pyramid, region extract, blend, flatten, encode.
crates/pf-provider/  adapter trait (ADR 0001), Scenario implementation, fake provider.
crates/pf-chat/      prompt chat backend adapter (#58): Claude Code headless child process, fake backend. No Tauri dependency.
crates/pf-mcp/       MCP endpoint (#66, ADR 0005): tool registry over core commands, loopback listener, endpoint file, bridge. No Tauri dependency.
app/src-tauri/       thin Tauri layer: command registration, URI scheme, window. No domain logic.
app/src/             React UI. features/<feature>/ per spec; api/ is the only place that calls Tauri; shell/ holds the window layout and the feature registry.
fixtures/            generators + small committed fixtures; provider recordings in fixtures/provider/<model>/<case>.json.
scripts/             dev and CI scripts: check, env:init, dev, tauri:smoke, hygiene, crate direction. walk/ holds the app walkthroughs.
```

- Dependencies point one way: `app → pf-mcp → pf-core → pf-imaging, pf-provider, pf-chat` (the app also uses `pf-core` directly). The UI never imports another feature's internals. CI enforces this (`scripts/check-crate-deps.mjs` over `cargo metadata` for the crates, an ESLint boundaries rule for the UI).
- **Every capability is a core command** in `pf-core`. Inputs are validated at the command boundary. The Tauri layer and the MCP endpoint (`pf-mcp`, #36) only adapt commands.
- **Injected seams:** IDs, clock, randomness and the provider come from a context object. Tests and fixtures use seeded or fake implementations.

**Per-worktree isolation**

- `PF_DATA_DIR` (app data and caches) and `PF_LIBRARY_DIR` (library folder) override the defaults. Dev and test runs always set them to a folder inside the worktree (`.pf-dev/`, which is gitignored).
- Vite dev port = `5200 + 10 × slot`. `corepack pnpm env:init` claims a free slot and writes `.env.local`, and fails fast if the port is taken.
- Never run against the real library or real credentials in tests. Dev and test builds default to the **fake provider**; release builds use Scenario (OQ-PRV-20). A real call in a non-release build needs the explicit manual mode.
- Walkthroughs set **both** `PF_DATA_DIR` and `PF_LIBRARY_DIR`. Test builds also honour `PF_FAULT` (fault injection, e.g. crash after the temp write), `PF_FAKE_NOW` (clock override) and `PF_SHELL_LOG` (Open in Explorer writes its arguments to this file instead of launching Explorer, #63; walkthroughs must set it). `PF_MCP=1` turns the MCP endpoint on in dev and test builds (ADR 0005). These are never compiled into release builds.

**Commands**

| Command | Does |
|---|---|
| `corepack pnpm check` | hygiene (new files too) + typecheck + lint + Vitest + `cargo clippy` + targeted `cargo test` for changed crates |
| `cargo test -p <crate>` | Rust tests for one crate |
| `corepack pnpm test` | Vitest (UI units) |
| `corepack pnpm e2e <spec>` | Playwright on the UI with mocked core commands (KQ-33) |
| `corepack pnpm tauri:smoke` | Builds the app and runs the smoke tests (CI on `windows-latest`) |
| `corepack pnpm walk [name]` | Scripted app walkthroughs on the real debug build, on Windows only. CI runs them for every code push to `main` ([guide](docs/guides/walkthrough.md)) |
| `corepack pnpm mcp:call <tool> '<json>'` | One MCP tool call against the running dev build (walkthroughs; lands with the MCP seam slice) |

**Tests and fixtures**

- Name tests after requirements: `#[test] fn fr_prj_03_reopen_is_pixel_identical()`, `test("FR-EDT-05 …")`.
- Interactive elements get `data-testid="<prefix>-<area>-<element>"` (prefix lower case, e.g. `edt-toolbar-brush`). Repeated records add `data-record-id`.
- Fixture images are **generated** by committed scripts (KQ-22). Commit only small ones (< 1 MB).
- Golden images compare decoded pixels (OQ-IMG-07).

**Shared files** (builders only *add lines* to append-only registries; anything else goes through the orchestrator)

| File | Rule |
|---|---|
| Root `Cargo.toml`, `package.json`, `pnpm-workspace.yaml`, `rust-toolchain.toml`, `tauri.conf.json` | orchestrator only |
| Command registry (`app/src-tauri/src/commands.rs`), UI route/feature registry | append-only |
| Manifest schema (`pf-core`) | add fields only. Never rename or drop a field once real projects exist; add a new one and migrate on load. |
| `.github/workflows/*`, `docs/glossary.md`, `docs/decisions-log.md`, ADRs | orchestrator only |

**Done for a build task:** every FR in scope has a named test; `check` is green locally; the branch CI is green; the walkthrough has passed (a script in `scripts/walk/` that CI runs, or a test agent where a script can't do it); fixtures are added; one commit per slice.
