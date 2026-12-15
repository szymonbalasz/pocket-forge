//! What this build is (app-updates FR-UPD-01, 02). Every value is fixed at compile time from the
//! build environment (`option_env!`); nothing is read at run time.
//!
//! - `PF_BUILD_VERSION`: the published version CI injects (`0.1.<run number>`, FR-UPD-16).
//! - `PF_BUILD_COMMIT`: the commit SHA CI builds.
//! - `PF_UPDATE_ENDPOINT`: the updater's `latest.json` URL. CI derives it from the repository
//!   (integrator ruling #73), so no account name is committed. Local builds have none.

/// The app version `app_info` reports: `PF_BUILD_VERSION`, else the crate version (`0.1.0`).
pub const VERSION: &str = version_of(option_env!("PF_BUILD_VERSION"));

/// The short commit `app_info` reports: the first 7 characters of `PF_BUILD_COMMIT`, else none.
pub const COMMIT: Option<&str> = commit_of(option_env!("PF_BUILD_COMMIT"));

/// The updater endpoint baked into this build, if any.
pub const UPDATE_ENDPOINT: Option<&str> = non_empty(option_env!("PF_UPDATE_ENDPOINT"));

/// FR-UPD-02: the one switch for updates. True only for a release build on macOS that has an
/// endpoint: dev and test builds, Windows, and local release builds (no endpoint) never check.
pub const UPDATES: bool = updates_on(
    !cfg!(debug_assertions),
    cfg!(target_os = "macos"),
    UPDATE_ENDPOINT,
);

const fn non_empty(v: Option<&str>) -> Option<&str> {
    match v {
        Some(s) if !s.is_empty() => Some(s),
        _ => None,
    }
}

pub(crate) const fn version_of(build: Option<&'static str>) -> &'static str {
    match non_empty(build) {
        Some(v) => v,
        None => env!("CARGO_PKG_VERSION"),
    }
}

pub(crate) const fn commit_of(build: Option<&str>) -> Option<&str> {
    match non_empty(build) {
        Some(c) if c.len() > 7 => Some(c.split_at(7).0),
        other => other,
    }
}

pub(crate) const fn updates_on(release: bool, macos: bool, endpoint: Option<&str>) -> bool {
    release && macos && non_empty(endpoint).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_upd_01_version_is_the_build_version_else_the_crate_version() {
        assert_eq!(version_of(Some("0.1.42")), "0.1.42");
        assert_eq!(version_of(None), env!("CARGO_PKG_VERSION"));
        assert_eq!(version_of(Some("")), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn fr_upd_01_commit_is_the_first_7_characters_else_null() {
        assert_eq!(
            commit_of(Some("0123456789abcdef0123456789abcdef01234567")),
            Some("0123456")
        );
        assert_eq!(commit_of(Some("abc12")), Some("abc12"));
        assert_eq!(commit_of(None), None);
        assert_eq!(commit_of(Some("")), None);
    }

    #[test]
    fn fr_upd_02_updates_only_in_a_release_build_on_macos_with_an_endpoint() {
        let url = Some("https://example.invalid/latest.json");
        assert!(updates_on(true, true, url));
        assert!(!updates_on(false, true, url), "dev and test builds");
        assert!(!updates_on(true, false, url), "Windows");
        assert!(!updates_on(true, true, None), "a local release build");
        assert!(!updates_on(true, true, Some("")));
        // The constant follows the rule for this build (off in a debug test build).
        let this_build = updates_on(
            !cfg!(debug_assertions),
            cfg!(target_os = "macos"),
            UPDATE_ENDPOINT,
        );
        assert_eq!(UPDATES, this_build);
    }
}
