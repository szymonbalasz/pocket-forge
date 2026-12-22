---
feature: app-updates
prefix: UPD
owner: spec-app-updates
status: complete   # unclaimed → claimed → draft → in-review → complete (owner only)
depends_on: [asset-project, region-edit, new-asset-generation, provider, mcp-endpoint, prompt-helper]
---

# App updates

## 1. Summary
The installed app updates itself from a Settings row: **Check for updates**, then **Install & restart**. CI publishes a public GitHub Release on every green `main` and holds it. The app offers a version only after it is promoted by hand. Install runs the close guards, then downloads the signed archive, checks it, replaces the app bundle and relaunches. The design is settled by [ADR 0006](../architecture/adr/0006-app-updates.md) (accepted, #71), [ADR 0007](../architecture/adr/0007-release-promotion.md) (accepted, #78), #70 and the owner gate (#72). This spec makes it testable. Updates run only in release builds on macOS.

The same Settings section, **App**, also holds the diagnostics (#78): the app keeps a log file in every build, and two buttons copy the diagnostics or open the log folder (FR-UPD-27–32).

## 2. Scope
The feature is a new owner row in tier **A**, post-MVP (#70, #72), in [feature-tiers](../feature-tiers.md). The orchestrator adds that row.

## 3. Goals
- The owner's app follows the promoted versions without the out-of-repo reinstall script. The script remains only for the first install (ADR 0006).
- Updates are minisign-checked, with the version bound into the signature. Nothing is built on the owner's Mac.
- The app offers only versions that were promoted. A promotion needs a passed app walkthrough, or a written reason (ADR 0007).
- Updates never lose work. The close guards run before anything is downloaded, and Install waits while a job is mid-submit.
- No test reaches GitHub. No test touches the owner's app or Keychain items (§3.7, §9).
- A fault seen once can be explained afterwards from the log, also when the app was started from Finder. The log never holds a key, a token, a prompt, chat text or file contents.

## 4. Non-goals
- Windows updates (deferred, ADR 0006), and any update in dev or test builds.
- Background polling, auto-install, a channel setting in the app, delta updates.
- Rollback to an older version. Withdrawing a version stops offering it; apps that already installed it keep it (FR-UPD-25).
- Automatic promotion.
- Notarization or an Apple Developer ID (deferred, #70).
- MCP tools for updates (ADR 0006) or for the log (FR-UPD-32).
- Sending diagnostics anywhere. The owner copies the text and pastes it.
- An on-screen page for a crashed UI. FR-UPD-29 only logs the error.

## 5. User stories
- As a DM, I see "Update available" in the status bar. I open Settings and click **Install & restart**. A few seconds later I'm back on Home, running the new version.
- As a DM with unsaved changes, I'm asked first. If I cancel, nothing is downloaded or installed.
- As a DM who saw a fault, I open Settings, click **Copy diagnostics** and paste the text into a bug report.

## 6. Functional requirements
| ID | Requirement (testable) |
|---|---|
| FR-UPD-01 | **`app_info`** gains `commit` (string or null; fields are only added).<br>- `version` is the compile-time `PF_BUILD_VERSION` (`option_env!`), else `CARGO_PKG_VERSION`.<br>- `commit` is the first 7 characters of the compile-time `PF_BUILD_COMMIT`, else null.<br>Neither value is read at run time. |
| FR-UPD-02 | **Gate.** One compile-time constant in `pf-core` decides whether updates are on. It is true only for a release build (`not(debug_assertions)`) on macOS that was compiled with an update endpoint (`PF_UPDATE_ENDPOINT`, FR-UPD-13). A local release build has none, so it shows "0.1.0 (local build)" with updates off (#73). `app_info` reports it as `updates` (OQ-UPD-03). When it is false:<br>- the Tauri layer doesn't register the updater plugin;<br>- `app_update_check` and `app_update_install` refuse with `disabled` and make no network call. |
| FR-UPD-03 | **Settings row.** A Settings section **App** (`upd-row`) shows "Version 0.1.N (abc1234)" (`upd-row-version`). With no commit it shows "Version 0.1.0 (local build)" (OQ-UPD-04). When updates are off, the row shows only the version. |
| FR-UPD-04 | **Check.** **Check for updates** (`upd-row-check`) calls `app_update_check`.<br>- The command reads the configured endpoint once, with a 15 s timeout.<br>- It returns `up_to_date{current}` or `available{current, version, notes}`. "Newer" means a semver greater than `package_info().version`.<br>- A check while another check runs gets that check's result.<br>- The command keeps the found update for `app_update_install`.<br>The row shows "Checking…", then either "Up to date" or "Update available 0.1.N → 0.1.M" with **Install & restart** (`upd-row-install`). |
| FR-UPD-05 | **Launch check** (OQ-UPD-01 = A, #72). One silent check runs 10 s after the window is ready. It never downloads, never installs and never opens a dialog.<br>- If it finds an update, the status-bar segment `upd-status-available` ("Update available") appears. Clicking the segment opens Settings.<br>- If the launch check fails, the failure shows only in the row. |
| FR-UPD-06 | **Errors.** Each error shows in the row (`upd-row-error`) with **Retry**, and leaves the installed app unchanged.<br>- `offline`: a transport error, a timeout, or a download cut short.<br>- `no_release`: the endpoint answered with an error status, or there is no `darwin-aarch64` entry. An error status covers both "no release yet" and "GitHub refused", e.g. a rate limit. The plugin reports both as `ReleaseNotFound`, so there is one message: "No update found on GitHub right now. Try again later." (OQ-UPD-05).<br>- `bad_release`: `latest.json` isn't JSON (the plugin's reqwest decode error) or doesn't match the manifest shape.<br>- `bad_signature`: the minisign check failed, or the signed version is missing or doesn't match (`MissingSignedVersion`, `SignedVersionMismatch`). This also covers corrupted bytes.<br>- `not_available`: Install was pressed with no update found in this session.<br>- `install_failed{message}`. |
| FR-UPD-07 | **Install & restart** (OQ-UPD-02 = B, #72). The UI first runs the close guards (FR-UPD-08). Only after they pass does it call `app_update_install`, which then:<br>1. downloads the archive with a 5 min timeout, separate from the check timeout, emitting `app:update-progress{downloaded, total?}`;<br>2. verifies the archive against the `pubkey`;<br>3. installs the bundle in place;<br>4. calls `request_restart()`.<br>The download is never cached, and there are exactly two commands (ADR 0006). While the command runs, a modal "Updating to 0.1.M… 45 %" (`upd-progress`) covers the window. It has no Cancel: quitting the app abandons the download (FR-UPD-09). |
| FR-UPD-08 | **Guards.** `shell/appClose.ts` is refactored to take its final action as a parameter: `app_exit` for a quit, `app_update_install` for an update. Both share one guard run.<br>- The guards are the same as a quit's (R101, FR-PRJ-21): pending draft and mask saves are flushed, "Close anyway?" is asked on `unsaved`, and the export question is asked.<br>- A refused, cancelled or dismissed guard means nothing is downloaded or installed, and the project stays open.<br>- A running chat turn stops ("Stopped.", R103).<br>- A running job pauses as on a quit and resumes when its project is next opened (FR-RGN-35, FR-RGN-22; the relaunch lands on Home). |
| FR-UPD-09 | **Concurrent requests** (OQ-UPD-06 = A, corrected, #72).<br>- **A job in `requested` (mid-submit).** While any job in any project is in `requested`, **Install & restart** is disabled. Its tooltip reads "Wait until the job is submitted." The row learns this from a selector in `shared/`, which RGN and GEN feed; it imports no other feature's internals.<br>- **A window X or Cmd+Q during the guard run.** It joins that run and ends in `app_exit`; the update is dropped and no second question is asked.<br>- **The same during the download.** The download is abandoned and the app exits (no project is open).<br>- **From the bundle swap onwards.** `app_update_install` marks the quit as exiting (`QUIT.exiting()`), so a close request neither runs the guards nor exits a second time, and the restart goes ahead.<br>- **An MCP `project_show_request` after the guards have passed.** It is answered `refused{reason: owner_cancelled}`. Other MCP calls run as usual until the restart ends them with `app_not_running` (MCP §11). |
| FR-UPD-10 | **`app_update_install`** (Tauri layer, off the main thread).<br>- It refuses `disabled` and `not_available`.<br>- On a download or verify error, it returns `offline`, `bad_signature` or `install_failed`. The installed app is unchanged and the app stays open on Home, because the guards closed and saved the project.<br>- After a successful install, it runs the teardown that `app_exit` runs (the chat) and calls `request_restart()`, never `restart()`. `RunEvent::Exit` then stops MCP and removes the endpoint file (FR-MCP-03).<br>- The relaunch keeps the process environment (spike: `PF_DATA_DIR` survived). |
| FR-UPD-11 | **Install failure.** `install_failed{message}` leaves the previous app in place, either untouched or restored. If the plugin reports `PreviousAppNotRestored`, the message names the folder that holds the old app. The row shows the error with Retry. |
| FR-UPD-12 | **Boundaries.** The commands are app-level Tauri commands next to `app_exit` (ADR 0006). The UI calls them only through `api/` (`appUpdateCheck`, `appUpdateInstall`). The capabilities file gains `allow-app-update-check` and `allow-app-update-install`, but not `updater:default`. MCP exposes neither command. |
| FR-UPD-13 | **Config.** `tauri.conf.json` holds:<br>- the public `pubkey`;<br>- `requireSignedVersion: true`, so the signed version must equal the version in `latest.json` (plugin 2.14.1).<br>The endpoint `https://github.com/<owner>/<repo>/releases/latest/download/latest.json` is **not** committed: CI passes it as the compile-time `PF_UPDATE_ENDPOINT` from `github.repository`, so the public repo names no account (#73).<br>`createUpdaterArtifacts`, the version, the signing identity and `dangerousInsecureTransportProtocol` go in `--config` overlays only, never in the committed file. Local builds need no key. |
| FR-UPD-14 | **Release job.** `release-mac` in `ci.yml` publishes a held version, never a promoted one (ADR 0007). It publishes only on a push to `main`, and only once every test job is green (`needs:`). It runs on `macos-latest` (arm64), in the concurrency group `release-mac` with no cancel-in-progress. Branches and PRs never publish; a branch dry run publishes nothing (OQ-UPD-08). |
| FR-UPD-15 | **Docs-only push** (integrator ruling at #72). A push with no code change skips the test jobs (`needs.changes.outputs.code`), so `release-mac`, which `needs:` them, is skipped and publishes nothing. FR-UPD-17 ships that code later with the next code push. |
| FR-UPD-16 | **Version.** The job computes `0.1.<run number>` once, taking major.minor from `tauri.conf.json`. That one value is the bundle version (`--config`) and `PF_BUILD_VERSION`. `PF_BUILD_COMMIT` is the commit SHA. Nothing is committed. Local builds stay at `0.1.0`. |
| FR-UPD-17 | **Skip if not newer.** The job publishes only when its version is strictly greater than the highest published version, held or promoted (`v0.0.0` when there is none). Drafts and tags that aren't versions don't count. Otherwise it ends green, logs "skipping" and builds nothing. If the release list can't be read, the job turns red. |
| FR-UPD-18 | **Checks before publishing.** The job turns red and publishes nothing unless all of these hold:<br>- `codesign --verify --deep --strict` passes on the `.app` extracted from `.app.tar.gz`;<br>- the `.sig` trusted comment carries the version (needed by FR-UPD-13);<br>- the built binary doesn't contain the `upd-walk` marker string (FR-UPD-22). |
| FR-UPD-19 | **Publish.** The release is tagged `v<version>`, titled "Pocket Forge <version>", and is a GitHub **pre-release**: the version is held. The job never marks a release latest. Its notes are "`<short sha> <subject>`" plus "Personal pre-1.0 build."<br>- Assets: `Pocket-Forge_<version>_aarch64.app.tar.gz`, its `.sig`, and `latest.json`.<br>- `latest.json` = `{version, notes, pub_date (RFC 3339 UTC), platforms: {"darwin-aarch64": {signature: <.sig text>, url: <the tagged asset URL>}}}`.<br>**Partial-publish recovery:** the job creates the release as a draft pre-release, uploads all three assets, checks that all three are listed, and only then publishes it, still as a pre-release. Drafts and pre-releases are never "latest", so the app never sees a half-made or a held version. Before creating, the job deletes any leftover draft with its own tag, so a rerun of the same run succeeds. |
| FR-UPD-20 | **Secrets.** `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` come only from repo secrets (#71). They are set only in the build step's env and are never echoed. |
| FR-UPD-21 | **No GitHub in tests.** Rust tests drive the commands through an injected updater seam: a trait with a fake, and the real plugin underneath in the app. The UI e2e mocks `app_info`, `app_update_check`, `app_update_install` and `app:update-progress` in `app/e2e/mock-core.ts` (KQ-33). No private key, real or test, is committed; only the release `pubkey` is (FR-UPD-13). |
| FR-UPD-22 | **Walk feature** (OQ-UPD-10). The Cargo feature `upd-walk` on `app/src-tauri` is off by default and never enabled in CI. It does three things:<br>- swaps the credential store for an in-memory store, so the owner's Keychain item is never read;<br>- runs check → install at startup through the same command functions, and logs each state to `<data-dir>/upd-walk.log`;<br>- embeds a marker string that FR-UPD-18 checks for.<br>PRV is unchanged. |
| FR-UPD-23 | **Promote** (ADR 0007). `promote-release.yml` is started by hand only, with the inputs `action` (`promote` or `withdraw`), `version`, `override_reason` (optional) and `dry_run` (off by default). `promote` refuses unless all of these hold:<br>- the release exists and is held (published, and a pre-release);<br>- it has the three assets of FR-UPD-19;<br>- the commit its tag points to is on `main`;<br>- its version is greater than the current latest release's;<br>- the walkthrough passed (FR-UPD-24).<br>Then one edit clears the pre-release flag and marks the release latest. |
| FR-UPD-24 | **Walkthrough check.** It passes when the workflow file `walk.yml` has a successful run on the release's commit. No such workflow, no run, or only failed or unfinished runs mean it doesn't pass, and the refusal says which. A GitHub error other than "not found" stops the workflow.<br>A non-blank `override_reason` overrides this check and no other. The reason goes into the job summary. |
| FR-UPD-25 | **Withdraw** (ADR 0007). `withdraw` accepts only the version that is latest now. It refuses when there is no lower promoted version. It first turns the release back into a pre-release, then marks the highest lower promoted version latest. The app walkthrough isn't checked. A withdrawn version is held again, so it can be promoted again; a fix ships as a higher version. |
| FR-UPD-26 | **Safety of the workflow.**<br>- A refusal turns the run red, changes nothing, and lists every failed check on the run page and in the job summary.<br>- `dry_run` runs every check, says what would change, and changes nothing.<br>- A run that isn't a dry run refuses on any branch but `main`.<br>- Inputs reach the shell only through `env`. `version` must be `x.y.z` (a leading `v` is allowed) before anything uses it.<br>- The token can write releases and read workflow runs, nothing else.<br>- Runs queue one at a time and are never cancelled.<br>- After a change, the workflow checks that GitHub's latest release is the expected one, and turns red if it isn't. |
| FR-UPD-27 | **Log file.** Every build writes its log to `<data-dir>/logs/pocket-forge.log`, next to stderr.<br>- A line that would take the file past 2 MB starts a new file. The old one becomes `pocket-forge.1.log`, up to `pocket-forge.4.log`: five files, about 10 MB in all.<br>- Each start writes one line with the version, the commit (or "local build"), the OS and the process id.<br>- A log write that fails is dropped. It never shows an error, never stops the app and never waits more than 50 ms for another process.<br>- Two app instances on one data folder may write at the same time. Lines stay whole and none is lost by a rotation.<br>- The MCP bridge (`--mcp-stdio`) logs to stderr only.<br>- A start that fails before the window opens is logged too. |
| FR-UPD-28 | **Panics.** A panic on any thread writes the thread, the message, the location and a backtrace to the log. Then the panic hook that was there before runs. |
| FR-UPD-29 | **UI errors.** Uncaught errors, unhandled promise rejections and React render errors (caught by an error boundary or not) reach the log through `diag_ui_error`.<br>- The core cuts the message at 1 000 characters and each stack at 4 000.<br>- It logs at most 50 UI errors per app session, then one line saying that later ones are left out.<br>- A failed report is dropped. It never causes another report. |
| FR-UPD-30 | **Copy diagnostics** (`upd-diag-copy`) puts one text on the clipboard: version, commit, OS, provider mode, MCP state and the last 200 lines of the log, continuing into the older files when the current one is shorter. The home folder shows as `~`. Project and file names stay in, and the hint next to the button says so, because people paste this text into public bug reports. The button then reads "Copied". If the log can't be read, the text says so. If the copy fails, the row shows an error (`upd-diag-error`). |
| FR-UPD-31 | **Open log folder** (`upd-diag-open`) opens `<data-dir>/logs` through the shell seam (FR-PRJ-59). `diag_open_logs` takes no path, so it can open nothing else. If the folder is missing and can't be made, the row shows the error.<br>Both buttons show in every build, below `upd-row` (`upd-diag`), also when updates are off. |
| FR-UPD-32 | **Never in the log or the copied text:** the Scenario key, any token, prompt text, chat text or file contents.<br>- Text in double quotes or backticks inside a message is replaced by its length, e.g. `"<18 chars>"`, because parser errors and panics quote the data they failed on. Quoted values of the log's own fields (`command="project_open"`) stay.<br>- When a command or a job fails at the provider, the log gets the code only: the provider's own text can repeat the prompt. Reading the model list sends no prompt, so its reason is logged.<br>- No MCP tool reads the log or the diagnostics. The three commands are classified as never exposed (FR-MCP-10). |

## 7. UI/UX notes
- **Row states:**
  - off: the version only
  - idle: Check
  - checking
  - up to date: Check again
  - available: Install & restart. It is disabled, with a tooltip, while a job is in `requested`.
  - updating: the modal with %
  - error: the message and Retry
- **Hint** under Install: "Running jobs pause and resume when you open their project again."
- The status-bar segment has low priority and drops first. It is never a toast or a dialog.
- **Diagnostics** (`upd-diag`), below the row: **Copy diagnostics** and **Open log folder**, with the hint "The last 200 log lines, without prompts, chat or keys. Project and file names are included."
- **Offline** shows as the `offline` error. **Provider unavailable** doesn't apply, because updates never call Scenario.

## 8. Data and file effects
- Nothing is written to the library, the projects or `settings.json`. The launch check keeps only the found update, in memory.
- The log writes `<data-dir>/logs/pocket-forge.log`, `pocket-forge.1.log` to `pocket-forge.4.log`, and an empty `pocket-forge.lock` that two instances use to take turns when they rotate. All of them can be deleted at any time; the next line makes them again.
- The download lives in memory. The install swaps the `.app` bundle at its own path. On APFS this is one atomic `renamex_np` swap, so the path always holds either the old or the new app. Leftover `tauri_current_app*` and `tauri_updated_app*` folders in the temp dir are harmless.
- MCP's endpoint file is removed on exit, and the new process writes it again (FR-MCP-03).
- Keychain: the item is untouched. After the update, macOS asks once before the new build reads the item (#70, accepted).

## 9. Commands and events
| Command | In → out | Errors |
|---|---|---|
| `app_info` (pf-core) | — → adds `commit`, `updates` | — |
| `app_update_check` (Tauri) | — → `up_to_date{current}` \| `available{current, version, notes}` | `disabled`, `offline`, `no_release`, `bad_release` |
| `app_update_install` (Tauri) | — → does not return (restart) | `disabled`, `not_available`, `offline`, `bad_signature`, `install_failed{message}` |
| `diag_ui_error` (pf-core) | `{kind: error \| unhandled_rejection \| react, message, stack?, component_stack?}` → `{logged}` | — (long text is cut; past the cap `logged` is false) |
| `diag_report` (pf-core) | — → `{text}` | — (an unreadable log is named in the text) |
| `diag_open_logs` (pf-core) | — → `{}` | `io`, `not_found` |

- Event: `app:update-progress{downloaded, total?}`, at most once every 100 ms.

## 10. Provider interaction
N/A. Updates never call Scenario. The only provider effect is the Keychain prompt after an update (§11).

## 11. Edge cases
| Case | Behaviour |
|---|---|
| Crash or kill mid-install | On APFS the swap is atomic, so the next launch runs either the old or the new app. On a non-APFS volume the plugin uses two renames and restores on error. A kill between the two renames can leave no app at the path, with the old app in the temp dir; recovery is the bootstrap script. The projects were already closed and saved. |
| Killed after the install, before the relaunch | The new app is in place and runs at the next manual launch. |
| Corrupt download | `bad_signature`; nothing is installed. |
| Truncated download | `offline` (a transport error); nothing is installed. |
| Quit or MCP request during the update | FR-UPD-09. |
| `/Applications` not writable | The plugin asks for an admin password in a macOS dialog. Cancel → `install_failed`. |
| Keychain prompt after the update (#70) | **Allow:** the key is read as before.<br>**Deny:** `KeyringStore::load` maps the error to `StoreUnavailable`. `provider_status` reports `store_unavailable` and `configured: false`. Settings shows "The credential store is unavailable.", and submit stays disabled (not configured, PRV §7). The stored key is untouched. Failures aren't cached, so each later status refresh may prompt again. This is unverified until the owner check (§13). |
| MCP bridge running | It keeps working and reconnects to the new app (ADR 0006). |
| A version is published but held | The app isn't offered it: the endpoint skips pre-releases. A check says "Up to date". |
| The installed version was withdrawn | The app keeps it and says "Up to date", because the latest release is older. The next higher promoted version is offered as usual. |
| Withdraw stops between its two edits | The version is held again, so the app isn't offered it. GitHub picks the latest release itself until someone marks the previous one. The run is red and names both versions. |
| A version is withdrawn while the app downloads it | The download comes from the tagged asset URL, so it completes and installs. |
| Offline, GitHub down, or rate limited | `offline` or `no_release` (FR-UPD-06). |
| Cloud sync conflict or locked file | N/A: only the app bundle is written, not the library. |
| Read-only or full data folder | The app runs as before and logs to stderr only. Copy diagnostics still gives the facts and says that the log can't be read. |
| Two app instances on one data folder | Both write to the same log. Only one rotates at a time; the start lines carry the process id. |
| A rotation can't rename a file (held open on Windows) | Lines go on into the current file, up to twice its size. After that they are dropped until a rename works. |
| Crash in the middle of a log write | At most the last line is cut. |

## 12. Performance budget
- **Check:** answers or fails within 15 s.
- **Download:** fails after 5 min.
- **Install to relaunch:** < 5 s on Apple Silicon (spike: the install took 105 ms).
- **Progress events:** at most one every 100 ms.
- **Log:** at most about 10 MB on disk. Copy diagnostics reads at most the newest two files.
- **CI:** `release-mac` takes about 6–9 min warm and has a 30 min timeout (ADR 0006).

## 13. Test plan
- **Rust, with the fake updater seam:**
  - each plugin error maps to its FR-UPD-06 code (decode → `bad_release`, transport → `offline`, signed-version errors → `bad_signature`);
  - `disabled` makes zero calls;
  - a second check shares the first;
  - `not_available`;
  - the check and download timeouts are separate;
  - the teardown and `request_restart` run only after a successful install;
  - `QUIT.exiting()` is set at the swap;
  - `app_info` with and without the build env (01).
- **Vitest:**
  - the row state machine;
  - the parameterised guard run: a refusal means no install call, and a quit during the run ends in `app_exit`;
  - Install is disabled while a job is `requested`;
  - the launch check stays silent on error.
- **Thin e2e (Playwright, mocked, KQ-33):**
  - check → available → Install → guards;
  - on `unsaved`, Cancel → no `app_update_install`; Close anyway → install is called;
  - the progress modal;
  - each error with Retry;
  - updates off → the version only.
- **CI job:** the version, skip and `latest.json` logic sits in `scripts/release-mac.mjs`, with Node tests (OQ-UPD-08). The orchestrator watches the first held publish.
- **Promote workflow:** every refusal, the override, the withdraw target and the dry run are pure functions in the same script, with tests (23–26). Tests also read both workflow files: the release job never marks a release latest, and no input is pasted into a shell line. The orchestrator does one dry run after the merge, because GitHub can start the workflow only once it is on `main`.
- **Diagnostics, Rust (27–32):**
  - rotation, five files and the total cap; two writers on one folder lose no line;
  - a data folder where `logs` can't be made;
  - a panic on a thread, and the earlier hook still runs;
  - the UI error limits;
  - the home folder replaced, also with doubled backslashes;
  - the marker test: a generate job and a chat turn, good and failing, with marker strings in the key, the prompt and the message. None of them is in the log or the copied text.
- **Diagnostics, Vitest:** the two buttons and their errors; each kind of UI error is reported once, and a failed report causes no other.
- **Fixtures:**
  - Committed: `fixtures/updater/latest.sample.json`, a public-safe `latest.json` with a dummy signature and the URL `https://github.com/<owner>/<repo>/…`. It is the expected output of the script tests and the fake seam's input.
  - Generated by the walk script under `.pf-dev/` and never committed:
    - the `no_release` case: the local server answers 404;
    - `tampered.sig`: one byte of a good `.sig` flipped;
    - `not-gzip.app.tar.gz`: random bytes signed with the walk key;
    - the two walk builds and their `latest.json`.
- **Walkthrough** (test agent, macOS; method OQ-UPD-10, FR-UPD-22):
  1. **Build.** Build 0.1.1 and 0.1.2 with `--features upd-walk` and a walk overlay. The overlay sets its own identifier (`dev.pocketforge.updwalk`) and name, a throwaway updater key generated outside the repo, an endpoint at `http://127.0.0.1:<port>/latest.json`, `dangerousInsecureTransportProtocol` and `requireSignedVersion: true`.
  2. **Install the old version.** Install 0.1.1 under `<worktree>/.pf-dev/upd-walk/`, never `/Applications`. Set `PF_DATA_DIR` and `PF_LIBRARY_DIR` under `.pf-dev/`, `PF_PROVIDER=fake`, and `mcp.enabled` in the walk data dir.
  3. **Error cases.** No server → `offline`. A 404 → `no_release`. `tampered.sig` → `bad_signature`, and the app is unchanged.
  4. **Failed install (FR-UPD-11).** Serve `not-gzip.app.tar.gz` with its valid signature. Expect `install_failed`, with the 0.1.1 bundle unchanged (same cdhash) and still launching. `PreviousAppNotRestored` can't be walked; the seam test covers its message.
  5. **Update.** Serve 0.1.2, which installs and relaunches. Check that:
     - `CFBundleShortVersionString` is 0.1.2;
     - `codesign --verify --deep --strict` passes;
     - there is no quarantine xattr;
     - the endpoint file is gone, then rewritten with a new pid;
     - the environment was kept.
  6. **Up to date.** Check again → `up_to_date`.
  7. **Clean up.** Remove the walk app, its data, the WebKit and Caches residue for the walk identifier, and stop the server.
- **Owner check** (manual, once, on the first real update in `/Applications`):
  - Note which Keychain dialog appears: Allow, or the login password.
  - After a **Deny**, Settings shows "The credential store is unavailable." and submit stays disabled.
  - Note whether later refreshes prompt again.
- **Owner check, diagnostics** (manual, once; macOS has no app walkthrough, BL-61). Start the installed app from Finder, then in Settings → App:
  - **Copy diagnostics**, and paste into a text editor: the facts and the log lines are there, and the home folder shows as `~`.
  - **Open log folder**: Finder shows the folder with `pocket-forge.log`.

## 14. Build split
1. **Orchestrator:** `plugins.updater` (pubkey, `requireSignedVersion`) in `tauri.conf.json` (FR-UPD-13; the endpoint comes from CI, #73), and the `release-mac` job in `ci.yml` with `scripts/release-mac.mjs` and its tests (FR-UPD-14–20).
2. **Builder, core and Tauri:**
   - the `tauri-plugin-updater` dependency in `app/src-tauri/Cargo.toml` (approved in #70);
   - the `AppInfo` fields and the gate constant (01, 02);
   - the updater seam, the two commands, the progress event, the capabilities and `api/` (04, 06, 07, 10–12, 21);
   - the `upd-walk` feature (22).
   Append-only files: `commands.rs`, `acl.rs`, `capabilities/default.json`.
3. **Builder, UI:**
   - the `shell/appClose.ts` refactor to a parameterised final action (08, 09);
   - the `shared/` selector for jobs in `requested`, fed by RGN and GEN;
   - `features/app-update/`: the settings section, the status segment and the progress modal (03, 05, 07);
   - the e2e tests.
4. **Test agent:** the walkthrough, once slices 1–3 are merged. It needs no real release. The owner check follows the first real release.
5. **Builder, release hold (#78):** the held publish in `release-mac`, and `promote-release.yml` (14, 17, 19, 23–26).
6. **Builder, diagnostics (#78):** the log file, the panic hook, the UI error report and the two buttons (27–32).

## 15. Open questions
| ID | Question | Options (pick in **bold**) | Blocking? | Affects |
|---|---|---|---|---|
| OQ-UPD-01 | Check automatically at launch? | **A. One silent check per launch, shown in the row and a status segment** / B. Button only | resolved: A (owner, #72) | 05 |
| OQ-UPD-02 | When is the archive downloaded? | A. On Install, in a separate command / **B. Inside `app_update_install`, after the guards; exactly two commands** | resolved: B (owner, #72) | 07, §9 |
| OQ-UPD-03 | How does the UI know updates are off? | **A. `app_info.updates`, an added field from one constant**: synchronous / B. Call `app_update_check` and get `disabled`: no new field, but an extra round trip | no | 02 |
| OQ-UPD-04 | Label when there is no commit | **A. "0.1.0 (local build)"**: says why there's no hash / B. "0.1.0" only | no | 03 |
| OQ-UPD-05 | "No release yet" vs "rate limited" | **A. One message**, because the plugin reports both as `ReleaseNotFound` / B. A separate pre-request to read the status: more code and another request | no | 06 |
| OQ-UPD-06 | A job is running when Install is pressed | **A. As on a quit: running jobs pause and resume when their project is next opened. Install is disabled while any job is `requested`** / B. Refuse until all jobs finish | resolved: A, corrected (owner, #72) | 08, 09 |
| OQ-UPD-07 | Docs-only push to `main` | **No release.** The test jobs are skipped, so `release-mac` is skipped too, with no ADR change | resolved: integrator ruling (#72) | 15 |
| OQ-UPD-08 | Testing the release job without publishing | **A. The logic goes in `scripts/release-mac.mjs`, with Vitest tests. Build and seal run as a branch dry run only when the job or the script changes**: catches most failures / B. Watch the first publish on `main` only | no | 14–19 |
| OQ-UPD-09 | Keeping walk builds off the owner's Keychain item | Folded into OQ-UPD-10: `upd-walk` swaps in an in-memory store, and PRV is unchanged | resolved: integrator ruling (#72) | 22 |
| OQ-UPD-10 | Who presses Install on macOS (BL-61: no CDP, no OS input injection) | **A. The `upd-walk` Cargo feature (FR-UPD-22) runs check → install through the same functions. Playwright proves the UI and the guards** / B. The owner clicks through a manual walk / C. Wait for BL-61 | resolved: A (integrator ruling, #72) | 22, §13 |
| OQ-UPD-11 | New glossary terms | **A. *Update* (a newer app version installed from Settings) and *Published version* (a signed build CI put on GitHub Releases; it avoids a clash with "release build")** / B. Plain words, no new terms | no | glossary |
| OQ-UPD-12 | Tiers row | **A new owner row in tier A, post-MVP** | resolved (#72) | feature-tiers |
| OQ-UPD-13 | Glossary terms for the diagnostics | **A. *Log file* (what the app writes about its own work and faults, in the data folder) and *Diagnostics* (the text Copy diagnostics puts on the clipboard)** / B. Plain words, no new terms | no | glossary |
