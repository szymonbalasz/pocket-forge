# App walkthroughs

A **walk** is a script that uses the real debug app like a person: real mouse and keyboard input, the fake provider and the fake chat, an empty library. It checks what is on screen and what is on disk. `walk.yml` runs every walk on Windows for each push to `main` that changes code. A version can only be promoted if that run passed on its commit ([ADR 0007](../architecture/adr/0007-release-promotion.md)).

| Walk | Covers |
|---|---|
| [`core-loop`](../../scripts/walk/walks/core-loop.mjs) | [Vision](../vision.md) MVP steps 1–7: open, mask, generate, accept, save, reopen, export |
| [`prompt-chat`](../../scripts/walk/walks/prompt-chat.mjs) | Project context, edit log, brief and its proposals, History, a restart in the middle of a chat |
| [`home-and-settings`](../../scripts/walk/walks/home-and-settings.mjs) | Search on Home, Copy diagnostics, Open log folder |
| [`library-folder`](../../scripts/walk/walks/library-folder.mjs) | The library folder: choose it at first start, change it in Settings, change back |
| [`transparent-export`](../../scripts/walk/walks/transparent-export.mjs) | A generated token: export with its transparency, with an edit across its outline, as JPEG and without the transparency |
| [`presets`](../../scripts/walk/walks/presets.mjs) | [Token and item presets](../specs/token-item-presets.md) §13: a new token from a preset and a creature size, a preset of your own with a pack, items on a model with fewer choices, a deleted pack, a restart, a token from before presets |

## Run it

- **On a branch:** push a change under `scripts/walk/`. *Walk (branch)* runs by itself. On another branch, start it by hand before a change to the window merges: `gh workflow run walk-branch.yml --ref <branch>`.
- **On `main`:** every push that isn't docs-only, or by hand: `gh workflow run walk.yml`.
- **On a Windows machine**, from a normal (not elevated) terminal. It opens real windows, so leave the mouse alone:
  ```sh
  corepack pnpm --filter ./app tauri build --debug --no-bundle
  corepack pnpm walk              # every walk
  corepack pnpm walk core-loop    # one
  ```
- **Not on macOS:** its webview offers no CDP, the protocol that Playwright uses to attach.

## Read a result

- The run's summary has a table of steps with what each one checked. The first failure ends a walk; the steps after it are "not run".
- The artifact `walk-attempt-N` (14 days) has `result.json`, `summary.md` and a screenshot per step. A failed walk adds `page.html` and `stderr.txt` (the app's log).
- 🗂️ marks a step where the native file dialog's answer was replaced. Everything else in it is real.
- There are no retries. A walk that fails now and then is a bug in the walk or in the app: find out which.

## Add a walk

1. Add `scripts/walk/walks/<name>.mjs` with a `title` and `steps`, and one line to `WALKS` in [`run.mjs`](../../scripts/walk/run.mjs).
2. A step is `step('What the person does', async (w) => { … })`. It gets the app (`w.app`), page helpers (`w.ui`), checks (`w.check`) and `w.state` to keep values for later steps.
3. Act with Playwright's mouse, keyboard and locator actions only. Never `dispatchEvent`, `element.click()` or a handler called through `evaluate`: those have hidden a real bug before. Never OS-level input.
4. Check with `w.check.eq`, `ok` and `until` (which waits for a state). A step that checks nothing fails. Check the file as well as the screen.
5. The build is a normal one, with no test hooks. Take positions from the page (`ui.fit`, `ui.drawRegion`) and pixels from screenshots (`ui.settled`).
6. If a walk finds a bug in the app, report it. Don't bend the walk around it.

## Why the policy

WebView2 opens the CDP port only if it gets a browser argument. GitHub's Windows runner is elevated, and an elevated app ignores the environment variable for it. So on a runner, and only there, the harness writes a machine-wide WebView2 policy for `pocket-forge.exe` and removes it after each start. Elsewhere it uses the environment variable.

## What still needs a person

On macOS, before a promote:

- Keychain prompts: saving and reading the Scenario key.
- Starting the app from Finder.
- The updater: from the installed version to the new one.
- A real drag of a file from Finder onto Home and onto the canvas.
