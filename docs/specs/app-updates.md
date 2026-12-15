---
feature: app-updates
prefix: UPD
owner: spec-app-updates
status: draft   # unclaimed → claimed → draft → in-review → complete (owner only)
depends_on: [asset-project, provider, mcp-endpoint, prompt-helper]
---

# App updates

## 1. Summary
The installed app updates itself from a Settings row: **Check for updates**, then **Install & restart**. CI publishes a public GitHub Release on every green `main`. The app reads `latest.json`, downloads the signed archive, runs the close guards, replaces its bundle and relaunches. The design is settled: [ADR 0006](../architecture/adr/0006-app-updates.md) (accepted, #71) and #70. This spec only makes it testable. Release builds on macOS only.

## 2. Scope
Not in [feature-tiers](../feature-tiers.md) yet. #70 is the owner's OK that AGENTS §3.3 asks for (tiers row: OQ-UPD-12).

## 3. Goals
- The owner's app stays current without the out-of-repo reinstall script. The script is kept only for the first install (ADR 0006).
- Updates are minisign-checked, and nothing is built on the owner's Mac.
- Updates never lose work: the close guards run before the install.
- No test reaches GitHub, and no test touches the owner's app or Keychain items (§3.7, §9).

## 4. Non-goals
- Windows updates (deferred, ADR 0006), and any update in dev or test builds.
- Background polling, auto-install, release channels, rollback to an older version, delta updates.
- Notarization or an Apple Developer ID (deferred, #70).
- MCP tools for updates (ADR 0006).

## 5. User stories
- As a DM, I open Settings, see "Update available 0.1.41 → 0.1.47", click **Install & restart**, and am back in the app a few seconds later on 0.1.47.
- As a DM with unsaved changes, I'm asked first, and a Cancel means nothing is installed.

## 6. Functional requirements
| ID | Requirement (testable) |
|---|---|
| FR-UPD-01 | **`app_info`** gains `commit` (string or null; fields are added only). `version` is the compile-time `PF_BUILD_VERSION` (`option_env!`), else `CARGO_PKG_VERSION`. `commit` is the first 7 characters of the compile-time `PF_BUILD_COMMIT`, else null. Neither is read at run time. |
| FR-UPD-02 | **Gate.** One compile-time constant in `pf-core`, true only for a release build (`not(debug_assertions)`) on macOS, decides whether updates are on. `app_info` reports it as `updates` (OQ-UPD-03). When it is false, the Tauri layer doesn't register the updater plugin, and both update commands refuse `disabled` without any network call. |
| FR-UPD-03 | **Settings row.** A Settings section **App** (`upd-row`) shows "Version 0.1.N (abc1234)" (`upd-row-version`). With no commit it shows "Version 0.1.0 (local build)" (OQ-UPD-04). When updates are off, that is all it shows. |
| FR-UPD-04 | **Check.** **Check for updates** (`upd-row-check`) calls `app_update_check`. It reads the configured endpoint once and returns `up_to_date{current}` or `available{current, version, notes}`. Newer means a semver greater than `package_info().version`. A check while one is running gets that check's result. The row shows "Checking…", then "Up to date", or "Update available 0.1.N → 0.1.M" with **Install & restart** (`upd-row-install`). |
| FR-UPD-05 | **Launch check** (OQ-UPD-01). One silent check runs 10 s after the window is ready. It never installs and never opens a dialog. If an update is found, the status-bar segment `upd-status-available` ("Update available") appears, and clicking it opens Settings. A failed launch check shows only in the row. |
| FR-UPD-06 | **Errors.** Each failure shows in the row (`upd-row-error`) with **Retry**, and changes nothing on disk.<br>- `offline`: no connection, or no answer within 15 s.<br>- `no_release`: the endpoint answered with an error status (no release yet, or GitHub refused, e.g. a rate limit; the plugin can't tell these apart, OQ-UPD-05), or there is no `darwin-aarch64` entry.<br>- `bad_release`: `latest.json` doesn't parse.<br>- `bad_signature`: the archive fails the minisign check, which also covers a corrupt or truncated download.<br>- `install_failed{message}`.<br>Errors from the launch check are kept quiet (FR-UPD-05). |
| FR-UPD-07 | **Download** (OQ-UPD-02). **Install & restart** first downloads the archive while the app stays usable. The row shows "Downloading 0.1.M… 45 %", driven by `app:update-progress{downloaded, total?}`. The archive is checked against the `pubkey` in `tauri.conf.json`. A failure is `bad_signature` and the bytes are dropped. Verified bytes are held in memory for the session, so a later Install skips the download. |
| FR-UPD-08 | **Guards.** After a verified download, the UI runs the close guards that a quit runs (R101, FR-PRJ-21): pending draft and mask saves are flushed, "Close anyway?" is asked on `unsaved`, and the export question is asked. The run ends in `app_update_install`, not `app_exit`, reusing the guards the way FR-PRJ-62 does. If a guard is refused, cancelled or dismissed, nothing is installed and the project stays open. A running chat turn stops as on a quit ("Stopped.", R103). A running job follows OQ-UPD-06. |
| FR-UPD-09 | **`app_update_install`** (Tauri layer, off the main thread) refuses `disabled`, and `not_ready` when there are no verified bytes. Otherwise it installs the bundle in place. Only after the install succeeds does it run the teardown that `app_exit` runs (the chat; the project close in FR-UPD-08 has already stopped any turn) and call `request_restart()`, never `restart()`. `RunEvent::Exit` then stops MCP and removes the endpoint file (FR-MCP-03). The relaunch keeps the process environment (spike: `PF_DATA_DIR` survived). |
| FR-UPD-10 | **Install failure.** The install returns `install_failed{message}`, and the previous app is in place, either untouched or restored. If the plugin reports `PreviousAppNotRestored`, the message names the folder that holds the old app. The app stays open on Home, because the guards closed and saved the project. The row shows the error with Retry. |
| FR-UPD-11 | **Boundaries.** The commands are app-level Tauri commands next to `app_exit` (ADR 0006). The UI calls them only through `api/` (`appUpdateCheck`, `appUpdateInstall`). The capabilities file gains `allow-app-update-check` and `allow-app-update-install`, but not `updater:default`. MCP exposes neither command. |
| FR-UPD-12 | **Config.** `tauri.conf.json` holds only the public `pubkey` and the endpoint `https://github.com/<owner>/<repo>/releases/latest/download/latest.json`. `createUpdaterArtifacts`, the version, the signing identity and `dangerousInsecureTransportProtocol` are never committed; they go in `--config` overlays only. Local builds need no key. |
| FR-UPD-13 | **Release job.** `release-mac` in `ci.yml` publishes only on a push to `main`, after every test job is green (`needs:`). It runs on `macos-latest` (arm64), in concurrency group `release-mac` with no cancel-in-progress. Branches and PRs never publish (a branch dry run publishes nothing, OQ-UPD-08). A push with no code change doesn't release (`changes.outputs.code`, OQ-UPD-07, which needs an ADR 0006 amendment). |
| FR-UPD-14 | **Version.** The job computes `0.1.<run number>` once, taking major.minor from `tauri.conf.json`. That one value is the bundle version (`--config`) and `PF_BUILD_VERSION`. `PF_BUILD_COMMIT` = the commit SHA. Nothing is committed. Local builds stay `0.1.0`. |
| FR-UPD-15 | **Skip if not newer.** The job publishes only when its version is strictly greater than the latest release tag (`v0.0.0` when there are none). Otherwise it ends green, logs "skipping", and builds nothing. |
| FR-UPD-16 | **Sealed archive.** The job extracts `.app.tar.gz` and runs `codesign --verify --deep --strict` on the `.app` before it publishes. A failure turns the job red and publishes nothing. |
| FR-UPD-17 | **Publish.** `gh release create v<version>` is marked latest and is not a pre-release. Its title is "Pocket Forge <version>", and its notes are "`<short sha> <subject>`" plus "Personal pre-1.0 build." Its assets are `Pocket-Forge_<version>_aarch64.app.tar.gz`, its `.sig` and `latest.json`. `latest.json` = `{version, notes, pub_date (RFC 3339 UTC), platforms: {"darwin-aarch64": {signature: <.sig text>, url: <the tagged asset URL>}}}`. |
| FR-UPD-18 | **Secrets.** `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` come only from repo secrets (#71). They appear only in the build step's env and are never echoed. |
| FR-UPD-19 | **No GitHub in tests.** Rust tests drive the commands through an injected updater seam (a trait with a fake; real plugin underneath in the app). UI e2e mocks `app_info`, `app_update_check`, `app_update_install` and `app:update-progress` in `app/e2e/mock-core.ts` (KQ-33). No private key, real or test, is committed; only the release `pubkey` is (FR-UPD-12). |

## 7. UI/UX notes
- Row states: off (version only) · idle (Check) · checking · up to date (Check again) · available (Install & restart) · downloading (%, buttons disabled) · installing ("Restarting…") · error (message + Retry).
- While a job runs (OQ-UPD-06 A), the Install button shows the hint "A running job resumes after the restart."
- The status-bar segment is low priority and drops first. It is never a toast or dialog.
- Offline: the `offline` error. Provider unavailable: not relevant, because updates never call Scenario.

## 8. Data and file effects
- Nothing is written to the library, projects or `settings.json`. The launch check keeps nothing.
- Verified bytes live in memory only. The install swaps the `.app` bundle at its own path. On APFS this is one atomic `renamex_np` swap, so the path always holds the old or the new app. Leftover `tauri_current_app*` and `tauri_updated_app*` folders in the temp dir are harmless.
- MCP's endpoint file is removed on exit, and the new process writes it again (FR-MCP-03).
- Keychain: the item is untouched. After the update, macOS asks once before the new build reads it (#70, accepted).

## 9. Commands and events
| Command | In → out | Errors |
|---|---|---|
| `app_info` (pf-core) | — → adds `commit`, `updates` | — |
| `app_update_check` (Tauri) | — → `up_to_date{current}` \| `available{current, version, notes}` | `disabled`, `offline`, `no_release`, `bad_release` |
| `app_update_download` (Tauri, OQ-UPD-02) | — → `ready{version}` | `disabled`, `not_available` (no check found one), `offline`, `bad_signature` |
| `app_update_install` (Tauri) | — → does not return (restart) | `disabled`, `not_ready`, `install_failed{message}` |

- Event: `app:update-progress{downloaded, total?}`, at most every 100 ms.
- `app_update_download` is a third command, beyond ADR 0006's two names, because download and install are separated (OQ-UPD-02). It needs an ADR amendment. With B it merges into check.

## 10. Provider interaction
N/A. Updates never call Scenario. The only provider effect is the Keychain prompt after an update (§11).

## 11. Edge cases
| Case | Behaviour |
|---|---|
| Crash or kill mid-install | On APFS the swap is atomic, so the next launch runs the old or the new app. On a non-APFS volume the plugin uses two renames with a restore on error. A kill between the renames can leave no app at the path, and the old one sits in the temp dir; recovery is the bootstrap script. Projects are already closed and saved. |
| Killed after the install, before the relaunch | The new app is in place and runs at the next manual launch. |
| Corrupt or truncated download | `bad_signature`; nothing is installed. |
| `/Applications` not writable | The plugin asks for an admin password (macOS dialog). Cancel → `install_failed`. |
| Keychain prompt after the update (#70) | Allow → the key is read as before. Deny → the read fails, and `KeyringStore::load` maps any error other than "no entry" to `StoreUnavailable`. `provider_status` reports `store_unavailable`, Settings shows "The credential store is unavailable.", the provider counts as not configured, and generating asks for a key. The stored key is untouched. **Unverified:** the spike never saw a Deny; the owner check (§13) confirms this and whether a later read asks again. |
| MCP bridge running | It keeps working and reconnects to the new app (ADR 0006). In-flight calls end `app_not_running` (MCP §11). |
| Offline / GitHub down / rate limit | `offline` or `no_release` (FR-UPD-06). |
| A cloud sync conflict or a locked file | N/A: only the app bundle is written, not the library. |

## 12. Performance budget
- The check answers or fails within 15 s.
- Install to relaunch takes < 5 s on Apple Silicon (spike: install 105 ms).
- The progress event fires at most every 100 ms.
- CI: the `release-mac` job takes about 6–9 min warm and has a 30 min timeout (ADR 0006).

## 13. Test plan
- **Rust (fake updater seam):** each FR-UPD-06 code maps to its row state; `disabled` makes zero calls; a second check shares the first; `not_ready`; install calls the chat teardown and `request_restart` only after a successful install, and a failed install leaves both untouched; `app_info` with and without the build env (01).
- **Vitest:** the row state machine; guard refusal → no install call; verified bytes are reused after a refusal; the launch check is silent on error.
- **Thin e2e (Playwright, mocked, KQ-33):** check → available → Install → progress → guards (`unsaved` → Cancel → no `app_update_install`; Close anyway → install called); each error with Retry; updates off → version only.
- **CI job:** the version, skip and `latest.json` logic lives in a script with unit tests (OQ-UPD-08). The orchestrator watches the first real publish.
- **Walkthrough** (test agent, macOS; method in OQ-UPD-10, Keychain isolation in OQ-UPD-09):
  1. Build 0.1.1 and 0.1.2 with a walk overlay: its own identifier (`dev.pocketforge.updwalk`) and name, a throwaway updater key generated outside the repo, an endpoint at `http://127.0.0.1:<port>/latest.json`, and `dangerousInsecureTransportProtocol` in the overlay only.
  2. Install 0.1.1 under `<worktree>/.pf-dev/upd-walk/`, never `/Applications`. Set `PF_DATA_DIR` and `PF_LIBRARY_DIR` under `.pf-dev/`, `PF_PROVIDER=fake`, and `mcp.enabled` in the walk data dir.
  3. No server → `offline`. Serve a 404 → `no_release`. Serve a tampered `.sig` → `bad_signature`, and the app is unchanged.
  4. Serve 0.1.2 → install → relaunch. Check that `CFBundleShortVersionString` is 0.1.2, `codesign --verify --deep --strict` passes, there is no quarantine xattr, the endpoint file is gone and then rewritten by a new pid, and the env is kept.
  5. Check again → `up_to_date`.
  6. Clean up the walk app, its data, WebKit and Caches residue for the walk identifier, and the server.
- **Owner check (manual, once, on the first real update):** note which Keychain dialog appears (Allow, or the login password), and whether Deny asks again later.

## 14. Build split
1. **Orchestrator:** the `tauri-plugin-updater` dependency in the root `Cargo.toml` (#70), `plugins.updater` in `tauri.conf.json`, and the `release-mac` job in `ci.yml`, with its script and tests (FR-UPD-12–18).
2. **Builder, core and Tauri:** the `AppInfo` fields and the gate constant (01, 02); the updater seam, the commands and progress event, the capabilities, and `api/` (04, 06, 07, 09–11, 19). Append-only: `commands.rs`, `acl.rs`, `capabilities/default.json`.
3. **Builder, UI:** `features/app-update/` (the settings section, the status segment, the guard run that ends in install) and the e2e (03, 05, 08). A shared guard run with `shell/appClose.ts` goes through `shell/`, not another feature.
4. **Test agent:** the walkthrough once 1–3 are merged. It needs no real release. The owner check follows the first real release.

## 15. Open questions
| ID | Question | Options (pick in **bold**) | Blocking? | Affects |
|---|---|---|---|---|
| OQ-UPD-01 | Check automatically at launch? | **A. One silent check per launch, shown in the row and a status segment**: the owner needn't remember, at the cost of one GitHub request per launch / B. Button only: no network unless asked, but the app falls behind again | yes | 05 |
| OQ-UPD-02 | When is the archive downloaded? | **A. On Install, before the guards (app usable meanwhile)**: no unused downloads, needs a third command / B. In the background after a check finds one (spike): Install is instant, but every launch check downloads it again. A adds a third command beyond ADR 0006's two names, so it needs an ADR amendment | yes | 07, §9, ADR 0006 |
| OQ-UPD-03 | How does the UI know updates are off? | **A. `app_info.updates` (an added field, one constant)**: synchronous / B. Call `app_update_check` and get `disabled`: no new field, but an extra round trip | no | 02 |
| OQ-UPD-04 | Label with no commit | **A. "0.1.0 (local build)"**: says why there's no hash / B. "0.1.0" only | no | 03 |
| OQ-UPD-05 | "No release yet" vs "rate limited" | **A. One message: "No update found on GitHub right now. Try again later."**: the plugin reports both as `ReleaseNotFound` / B. A separate pre-request to read the status: more code, another request | no | 06 |
| OQ-UPD-06 | A job is running when Install is pressed | **A. Same as a quit: the job stops and resumes after the restart (FR-RGN-35, 22), with a hint**: no new guard / B. Refuse until jobs finish: safer-feeling, but adds a guard that a quit doesn't have | yes | 08 |
| OQ-UPD-07 | Docs-only push to `main` | **A. No release (the draft's `changes.outputs.code`)**: no empty releases, and skip-if-not-newer ships the code later / B. Release every green push, as ADR 0006 words it. A differs from the ADR's wording, so it needs an ADR amendment | yes (ADR) | 13, ADR 0006 |
| OQ-UPD-08 | Testing the release job without publishing | **A. Logic in `scripts/release-mac.mjs` with Vitest tests; build and seal run as a dry run on a branch only when the job or script changes**: catches most of it / B. Watch the first publish on `main` only | no | 13–17 |
| OQ-UPD-09 | Walk build vs the owner's Keychain item: `provider_status` reads `pocket-forge/scenario` even with the fake provider | **A. A compile-time `PF_KEYRING_SERVICE` override (`option_env!`), set only by the walk build; the release job fails if it's set** (touches PRV FR-PRV-06) / B. Run the walk under another macOS user: heavy | yes (walk) | §13, provider |
| OQ-UPD-10 | Who presses Install on macOS (BL-61: no CDP, no OS input) | **A. A compile-time walk hook (Cargo feature `upd-walk`, off in CI) that runs check → download → install through the same functions and logs states; UI and guards are proven in Playwright** / B. The owner clicks a short manual walk / C. Wait for BL-61 | yes (walk) | §13 |
| OQ-UPD-11 | New glossary terms | **A. Add *Update* (a newer app version installed from Settings) and *Release* (a CI-published, signed build on GitHub)** / B. Use plain words, no terms | no | glossary |
| OQ-UPD-12 | Tiers row | **A. Add "In-app updates (macOS)" as tier S, post-MVP (#70)** / B. Leave it unlisted | no | feature-tiers |
