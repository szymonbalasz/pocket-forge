# ADR 0007: Releases are held until promoted

> Status: **accepted** 2026-12-22 (#78). Changes two points of [ADR 0006](0006-app-updates.md): *Channel* (what CI publishes) and *Pre-release labelling*. Everything else in ADR 0006 stands.

## Context

- Under ADR 0006 every green `main` is at once the release the installed app offers. That gave six releases in three days (2026-12-15 to 17).
- Some of them shipped with checks in the app still open (BL-63, BL-65, BL-67).
- The app never goes back to an older version, so a bad release can only be followed by a higher one.

## Options

| Option | For | Against |
|---|---|---|
| **A. Publish as a pre-release, promote by hand** | GitHub's `releases/latest` skips pre-releases, so the app and its endpoint don't change. Every build stays downloadable. | One manual step per update. |
| B. Keep publishing every green `main` | Nothing to do | Builds nobody has walked reach the installed app. |
| C. A second update channel, chosen in Settings | The owner could try builds early | New app code, a second endpoint and a setting, for one user. |

## Decision

**Option A.**

- **Hold.** `release-mac` builds, signs and checks as before, then publishes the release as a **pre-release**. It is never marked *latest*, so the installed app doesn't offer it.
- **Promote.** A manual workflow makes one published version the latest release. It refuses unless the release has its three assets, its commit is on `main`, its version is higher than the current latest, and the app walkthrough passed on that commit. The walkthrough check can be overridden with a written reason.
- **Withdraw.** The same workflow can turn the latest release back into a pre-release and make the previous promoted one the latest again. Apps that already installed the withdrawn version keep it. The fix ships as a higher version.
- **Who.** The owner promotes and withdraws, or asks the orchestrator to.
- **Skip rule.** "Already released" now means any published version, held or promoted.

## Consequences

- The installed app updates only when a version is promoted. `main` can move faster than the owner's app.
- Versions published before this ADR stay as they are; the newest of them is the latest until the first promotion.
- Held versions are public, like every release (#70).
