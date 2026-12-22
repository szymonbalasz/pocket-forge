//! FR-EXP-38: does an accepted edit draw something outside a transparent base image's outline? An
//! export that keeps transparency leaves that part out, so the plan warns about it. The check
//! reads the base file and the patches, so it runs without the state lock.

use std::path::PathBuf;
use std::sync::Arc;

use image::RgbImage;
use pf_imaging::{RgbaRows, edits_outside_outline};

use super::run::layer_stack;
use super::settings::PlanWarning;
use crate::manifest::Layer;

/// What the check reads, taken under the state lock.
pub(super) struct OutlineCheck {
    /// The stack's hash: the answer holds until it changes.
    pub key: String,
    pub project_dir: PathBuf,
    pub base: PathBuf,
    pub original: Arc<RgbImage>,
    pub layers: Vec<Layer>,
}

impl OutlineCheck {
    /// Whether an edit lies clearly outside the outline; `None` if a file can't be read (the
    /// export says so, FR-EXP-22).
    pub fn run(&self) -> Option<bool> {
        let stack = layer_stack(&self.project_dir, &self.original, &self.layers, || Ok(())).ok()?;
        RgbaRows::open(&self.base)
            .and_then(|rows| edits_outside_outline(&stack, rows))
            .inspect_err(|e| tracing::warn!(error = %e, "can't check the edits' outline"))
            .ok()
    }
}

pub(super) fn warning() -> PlanWarning {
    PlanWarning {
        code: "edit_outside",
        message: "Part of an edit lies outside the outline and won't be exported.".to_owned(),
    }
}
