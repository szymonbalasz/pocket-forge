//! Normalised command errors. Every command returns [`CoreError`]; codes are `snake_case` and use
//! PRJ's names where they apply (`read_only`, `locked`, `conflict`, …).

use std::fmt;

use serde::Serialize;
use serde_json::Value;

/// Error codes shared by every command. Add codes here; never rename one (the UI matches on them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Input failed validation at the command boundary (`field` says which).
    InvalidInput,
    NotFound,
    Unsupported,
    Animated,
    TooLarge,
    Corrupt,
    OutsideLibrary,
    LibraryUnavailable,
    NotAvailableOffline,
    NoProject,
    ReadOnly,
    Locked,
    Conflict,
    Unchanged,
    UnknownId,
    Unsaved,
    /// `edt_image_open` without `max_side` on an image over 4096 px per side: use tiles.
    UseTiles,
    /// A mask rect outside the image or over 4096 px per side (EDT `edt_mask_submit`).
    InvalidRect,
    /// A mask body that isn't w·h bytes (EDT `edt_mask_submit`).
    SizeMismatch,
    /// A provider error; `detail.provider` holds the normalised provider code.
    Provider,
    Io,
    Internal,
    /// The OS credential store can't be used (FR-PRV-06; no fallback file).
    StoreUnavailable,
    /// The provider has no credentials (`provider_test_connection`).
    NotConfigured,
    /// A fake-only command ran in another provider mode.
    NotFakeMode,
    /// A region under 16 × 16 px (RGN `rgn_region_fit`).
    RegionTooSmall,
    /// A region fully outside the image (RGN).
    OutOfBounds,
    /// An outer rect side over 4096 px (RGN).
    RegionTooLarge,
    /// The provider doesn't know the model (RGN).
    UnknownModel,
    /// The mask failed validation; `detail.reason` = `size|depth|empty` (RGN).
    MaskInvalid,
    /// `draft.mask` shapes cover nothing inside the region (FR-RGN-51, FR-MCP-31).
    MaskEmpty,
    /// The sent image or mask is over a model limit; `detail{field, limit}` (RGN, R20).
    InputTooLarge,
    /// The decoded original isn't ready yet (R11).
    OriginalUnavailable,
    /// A control value the capabilities reject; `detail{name, reason}` (RGN FR-RGN-33).
    InvalidControl,
    /// The estimate id doesn't match the job's cost-affecting inputs (FR-RGN-13).
    EstimateStale,
    /// Session spend + estimate is over the spend cap (FR-RGN-14).
    OverSpendCap,
    /// A needed confirmation wasn't given; `detail.needs` (FR-RGN-15/16).
    ConfirmationMissing,
    /// The asset project already has an active job (FR-RGN-17).
    JobActive,
    /// An agent submit or pick while a `fetched` job the agent didn't submit is unresolved;
    /// `detail.job_id` (FR-RGN-50, FR-MCP-27).
    JobPending,
    /// An agent cancel of a job without `origin: "agent"`; `detail.job_id` (FR-MCP-28).
    NotAgentJob,
    /// An agent pick over patch layers without `drop_patches`; `detail.count` (FR-GEN-38).
    PatchesPresent,
    /// A settings value out of range (RGN `rgn_spend_set`).
    InvalidValue,
    /// A folder without `project.json` (FR-PRJ-14).
    NotAProject,
    /// `project_rename` to a name another project in the section has (FR-PRJ-45).
    NameTaken,
    /// A name that breaks the FR-PRJ-44 rules.
    InvalidName,
    /// The project is open (rename needs it closed, FR-PRJ-45).
    ProjectOpen,
    /// `project_folder_*` with a folder that isn't one of the listed ones.
    UnknownFolder,
    /// Relink with a file whose hash isn't the original's (FR-PRJ-16).
    HashMismatch,
    /// A canceled batch (`project_create_cancel`); `detail.items` holds the partial results.
    Canceled,
    /// A re-pick that's no longer possible (R32, FR-RGN-36).
    RepickUnavailable,
    /// A candidate that won't decode or doesn't belong to the job (RGN §9).
    InvalidCandidate,
    /// A file a re-tune or retry needs is gone (purged from the trash, RGN §9).
    SourceMissing,
    /// A ticked reference can't be read; `detail{key, reason}` (FR-REF-21).
    ReferenceUnavailable,
    /// A reference slot under its minimum; `detail{slot, min}` (FR-REF-18).
    ReferencesRequired,
    /// A reference slot over its maximum; `detail{slot, max}` (FR-REF-18).
    TooManyReferences,
    /// `project_conflict_get` / `project_resolve_conflict` without a conflict (FR-PRJ-36).
    NoConflict,
    /// The version to keep needs files that haven't synced yet (FR-PRJ-36).
    FilesMissing,
    /// `project_trash_restore` of an item kind the next sweep would trash again (R51, BL-24);
    /// `detail.kind` names it.
    NotRestorable,
    /// An export setting out of its limits; `field` + `detail.limit{min|max|requires}` (R43).
    InvalidSettings,
    /// The export destination exists and `replace` wasn't set; `detail{bytes, mtime}` (FR-EXP-15).
    Exists,
    /// An export (or a region job fetching/baking) is already running (FR-EXP-21, R31).
    Busy,
    /// The library root is offline or the project folder isn't writable (EXP §9).
    DestUnavailable,
    /// A layer file is missing or undecodable; `detail.layer_id` (FR-EXP-22).
    LayerUnreadable,
    /// The disk filled up during a write (EXP §11).
    DiskFull,
    /// A large buffer couldn't be reserved (FR-EXP-23).
    OutOfMemory,
    /// An encoder failed (EXP §9).
    EncodeFailed,
    /// More items than a list allows; `field` names the list (PRM `prm_helpers_save`, FR-PRM-01).
    TooMany,
    /// The project has no image yet (Generate new, FR-GEN-03): region edit and export wait.
    NoImage,
    /// A GEN command was given a region edit job, or the reverse (FR-GEN-32, GEN §9).
    WrongOperation,
    /// The prompt chat's privacy notice isn't accepted (FR-PRM-20).
    ConsentRequired,
    /// The prompt chat is off in Settings (FR-PRM-20).
    ChatDisabled,
    /// No prompt block is attached for the project, or not the proposal's host (FR-PRM-27/29).
    NoPromptBlock,
    /// A chat turn is already running for the thread (FR-PRM-27).
    TurnActive,
    /// FR-PRM-37 / Appendix D: the chat backend's codes.
    NotInstalled,
    VersionUnsupported,
    IsolationUnavailable,
    NotLoggedIn,
    UsageLimit,
    Offline,
    Timeout,
    BackendCrashed,
    StreamMalformed,
    BackendError,
    /// FR-PRM-45: Log in… couldn't open a console; run the shown command.
    ConsoleUnavailable,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::InvalidInput => "invalid_input",
            ErrorCode::NotFound => "not_found",
            ErrorCode::Unsupported => "unsupported",
            ErrorCode::Animated => "animated",
            ErrorCode::TooLarge => "too_large",
            ErrorCode::Corrupt => "corrupt",
            ErrorCode::OutsideLibrary => "outside_library",
            ErrorCode::LibraryUnavailable => "library_unavailable",
            ErrorCode::NotAvailableOffline => "not_available_offline",
            ErrorCode::NoProject => "no_project",
            ErrorCode::ReadOnly => "read_only",
            ErrorCode::Locked => "locked",
            ErrorCode::Conflict => "conflict",
            ErrorCode::Unchanged => "unchanged",
            ErrorCode::UnknownId => "unknown_id",
            ErrorCode::Unsaved => "unsaved",
            ErrorCode::UseTiles => "use_tiles",
            ErrorCode::InvalidRect => "invalid_rect",
            ErrorCode::SizeMismatch => "size_mismatch",
            ErrorCode::Provider => "provider",
            ErrorCode::Io => "io",
            ErrorCode::Internal => "internal",
            ErrorCode::StoreUnavailable => "store_unavailable",
            ErrorCode::NotConfigured => "not_configured",
            ErrorCode::NotFakeMode => "not_fake_mode",
            ErrorCode::RegionTooSmall => "region_too_small",
            ErrorCode::OutOfBounds => "out_of_bounds",
            ErrorCode::RegionTooLarge => "region_too_large",
            ErrorCode::UnknownModel => "unknown_model",
            ErrorCode::MaskInvalid => "mask_invalid",
            ErrorCode::MaskEmpty => "mask_empty",
            ErrorCode::InputTooLarge => "input_too_large",
            ErrorCode::OriginalUnavailable => "original_unavailable",
            ErrorCode::InvalidControl => "invalid_control",
            ErrorCode::EstimateStale => "estimate_stale",
            ErrorCode::OverSpendCap => "over_spend_cap",
            ErrorCode::ConfirmationMissing => "confirmation_missing",
            ErrorCode::JobActive => "job_active",
            ErrorCode::JobPending => "job_pending",
            ErrorCode::NotAgentJob => "not_agent_job",
            ErrorCode::PatchesPresent => "patches_present",
            ErrorCode::InvalidValue => "invalid_value",
            ErrorCode::NotAProject => "not_a_project",
            ErrorCode::NameTaken => "name_taken",
            ErrorCode::InvalidName => "invalid_name",
            ErrorCode::ProjectOpen => "project_open",
            ErrorCode::UnknownFolder => "unknown_folder",
            ErrorCode::HashMismatch => "hash_mismatch",
            ErrorCode::Canceled => "canceled",
            ErrorCode::RepickUnavailable => "repick_unavailable",
            ErrorCode::InvalidCandidate => "invalid_candidate",
            ErrorCode::SourceMissing => "source_missing",
            ErrorCode::ReferenceUnavailable => "reference_unavailable",
            ErrorCode::ReferencesRequired => "references_required",
            ErrorCode::TooManyReferences => "too_many_references",
            ErrorCode::NoConflict => "no_conflict",
            ErrorCode::FilesMissing => "files_missing",
            ErrorCode::NotRestorable => "not_restorable",
            ErrorCode::InvalidSettings => "invalid_settings",
            ErrorCode::Exists => "exists",
            ErrorCode::Busy => "busy",
            ErrorCode::DestUnavailable => "dest_unavailable",
            ErrorCode::LayerUnreadable => "layer_unreadable",
            ErrorCode::DiskFull => "disk_full",
            ErrorCode::OutOfMemory => "out_of_memory",
            ErrorCode::EncodeFailed => "encode_failed",
            ErrorCode::TooMany => "too_many",
            ErrorCode::NoImage => "no_image",
            ErrorCode::WrongOperation => "wrong_operation",
            ErrorCode::ConsentRequired => "consent_required",
            ErrorCode::ChatDisabled => "chat_disabled",
            ErrorCode::NoPromptBlock => "no_prompt_block",
            ErrorCode::TurnActive => "turn_active",
            ErrorCode::NotInstalled => "not_installed",
            ErrorCode::VersionUnsupported => "version_unsupported",
            ErrorCode::IsolationUnavailable => "isolation_unavailable",
            ErrorCode::NotLoggedIn => "not_logged_in",
            ErrorCode::UsageLimit => "usage_limit",
            ErrorCode::Offline => "offline",
            ErrorCode::Timeout => "timeout",
            ErrorCode::BackendCrashed => "backend_crashed",
            ErrorCode::StreamMalformed => "stream_malformed",
            ErrorCode::BackendError => "backend_error",
            ErrorCode::ConsoleUnavailable => "console_unavailable",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The error every core command returns, serialised to the UI as
/// `{code, message, field?, detail?}`.
#[derive(Debug, Clone, PartialEq, Serialize, thiserror::Error)]
#[error("{code}: {message}")]
pub struct CoreError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub detail: Value,
}

/// Result of a core command.
pub type CoreResult<T> = Result<T, CoreError>;

impl CoreError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        CoreError {
            code,
            message: message.into(),
            field: None,
            detail: Value::Null,
        }
    }

    /// A field-level validation error.
    pub fn invalid(field: impl Into<String>, message: impl Into<String>) -> Self {
        CoreError {
            field: Some(field.into()),
            ..CoreError::new(ErrorCode::InvalidInput, message)
        }
    }

    pub fn with_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    pub fn with_detail(mut self, detail: Value) -> Self {
        self.detail = detail;
        self
    }

    /// Maps an I/O error: sharing violations become `locked`, missing files `not_found`.
    pub fn io(context: impl fmt::Display, e: &std::io::Error) -> Self {
        let code = if is_locked(e) {
            ErrorCode::Locked
        } else if e.kind() == std::io::ErrorKind::NotFound {
            ErrorCode::NotFound
        } else {
            ErrorCode::Io
        };
        CoreError::new(code, format!("{context}: {e}"))
    }

    /// The message for the log (FR-UPD-32). A provider failure's own text can repeat the prompt,
    /// so only its code goes in.
    pub fn log_message(&self) -> &str {
        let failure = self.code == ErrorCode::Provider
            && self.detail["provider"]["code"] == "provider_failure";
        if failure {
            "provider_failure"
        } else {
            &self.message
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        CoreError::new(ErrorCode::Internal, message)
    }
}

impl From<pf_provider::ProviderError> for CoreError {
    fn from(e: pf_provider::ProviderError) -> Self {
        let detail = serde_json::to_value(&e).unwrap_or(Value::Null);
        CoreError::new(ErrorCode::Provider, e.to_string())
            .with_detail(serde_json::json!({ "provider": detail }))
    }
}

/// True for errors another process holding the file causes (Windows sharing or lock violation).
pub fn is_locked(e: &std::io::Error) -> bool {
    // ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33), ERROR_ACCESS_DENIED (5) on rename
    // over a file another process has open.
    // `ResourceBusy` (EBUSY elsewhere) is treated the same, and is what the `Locked` fault returns.
    (cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)))
        || e.kind() == std::io::ErrorKind::ResourceBusy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialises_code_message_and_field() {
        let e = CoreError::invalid("roots[0]", "folder does not exist");
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({"code": "invalid_input", "message": "folder does not exist", "field": "roots[0]"})
        );
        assert_eq!(ErrorCode::ReadOnly.to_string(), "read_only");
    }

    #[test]
    fn provider_errors_keep_their_normalised_code() {
        let e: CoreError = pf_provider::ProviderError::Offline.into();
        assert_eq!(e.code, ErrorCode::Provider);
        assert_eq!(e.detail["provider"]["code"], "offline");
    }

    #[test]
    fn fr_upd_32_a_provider_failure_is_logged_by_its_code_only() {
        let e: CoreError = pf_provider::ProviderError::ProviderFailure {
            hint: "refused: a mossy floor".into(),
        }
        .into();
        assert!(e.message.contains("a mossy floor"), "the UI still says why");
        assert_eq!(e.log_message(), "provider_failure");
        let e: CoreError = pf_provider::ProviderError::Offline.into();
        assert_eq!(e.log_message(), "the provider can't be reached");
    }
}
