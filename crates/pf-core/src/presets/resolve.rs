//! `pre_resolve` (FR-PRE-06 to 11, 22): what a preset sets in the New image tab and the export
//! settings, for one model. It writes nothing. Each group has its own pure function over the
//! model's capabilities; the command gathers what they need, outside the state lock.

use std::collections::BTreeMap;

use pf_provider::{Capabilities, ControlRole, Operation};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ulid::Ulid;

use super::*;
use crate::commands::{ProviderListModels, no_project};
use crate::core::{Command, Core, Validate};
use crate::generate::commands::{capabilities, output_size};
use crate::generate::size::{self, ratio_value};
use crate::prompt::Helper;
use crate::provider_commands::ListModelsInput;
use crate::references::resolve::{DraftPack, PickedPack, find_picked};

/// Something the preset asked for that came out differently (§9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PresetNotice {
    pub code: &'static str,
    /// A plain sentence, for the window and for agents.
    pub message: String,
    /// The helper, pack, model or ratio it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl PresetNotice {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        PresetNotice {
            code,
            message: message.into(),
            name: None,
        }
    }

    fn about(mut self, name: &str) -> Self {
        self.name = Some(name.to_owned());
        self
    }
}

/// A pack as REF's draft holds it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedPack {
    pub pack_id: Ulid,
    pub name: String,
}

/// The export settings to put into the project; an absent field is left alone.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedExport {
    /// Token presets always have it; `null` = full resolution.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_px_per_square: Option<Option<i64>>,
    pub format: ExportFormat,
    /// Only when the target needs one and the project has no source for it (FR-PRE-22).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creature_size: Option<f64>,
}

/// What to put into the New image draft and the export settings. An absent group is left alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ResolvedValues {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_helpers: Option<Vec<String>>,
    /// What the preset asks for, not the fitted px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<GenSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controls: Option<BTreeMap<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packs: Option<Vec<ResolvedPack>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export: Option<ResolvedExport>,
}

// ---------------------------------------------------------------- the groups

/// FR-PRE-07: the ticks, in helpers-row order. A built-in preset also keeps the helpers that are
/// on by default; the user's own preset is exactly its helpers.
pub(super) fn resolve_helpers(
    preset: &Preset,
    all: &[Helper],
    notices: &mut Vec<PresetNotice>,
) -> Option<Vec<String>> {
    let wanted = preset.values.helpers.as_ref()?;
    for w in wanted {
        let found = all.iter().find(|h| h.id == w.id);
        if found.is_none_or(|h| !h.applies_to(preset.kind)) {
            let label = found.map_or(&w.label, |h| &h.label);
            let message = format!("The prompt helper \"{label}\" isn't available, so it is off.");
            notices.push(PresetNotice::new("helper_missing", message).about(label));
        }
    }
    let ticked = all.iter().filter(|h| {
        h.applies_to(preset.kind)
            && (wanted.iter().any(|w| w.id == h.id) || (preset.builtin && h.default_on))
    });
    Some(ticked.map(|h| h.id.clone()).collect())
}

/// FR-PRE-08: the shape through `gen_size_fit`; the nearest ratio on a model without it.
pub(super) fn resolve_shape(
    preset: &Preset,
    caps: &Capabilities,
    notices: &mut Vec<PresetNotice>,
) -> CoreResult<Option<GenSize>> {
    let Some(shape) = &preset.values.shape else {
        return Ok(None);
    };
    let fit = size::fit(output_size(caps)?, &shape.size())?;
    notices.extend(
        fit.notices
            .into_iter()
            .map(|n| PresetNotice::new(n.code, n.message)),
    );
    let mut aspect = shape.aspect.clone();
    if let Some(used) = fit.aspect {
        if ratio_value(&used) != ratio_value(&aspect) {
            let message = format!("This model has no {aspect}, so {used} is used.");
            notices.push(PresetNotice::new("ratio_changed", message).about(&aspect));
        }
        aspect = used;
    }
    Ok(Some(GenSize::Ratio {
        aspect,
        long_side: shape.long_side,
    }))
}

/// FR-PRE-09: the control with the background role. Nothing goes into the prompt instead.
pub(super) fn resolve_background(
    preset: &Preset,
    caps: &Capabilities,
    notices: &mut Vec<PresetNotice>,
) -> Option<BTreeMap<String, Value>> {
    let wanted = preset.values.background?;
    let value = json!(wanted.as_str());
    let control = caps
        .controls
        .iter()
        .find(|c| c.role == ControlRole::Background && c.allowed.contains(&value));
    if control.is_none() && wanted == Background::Transparent {
        notices.push(PresetNotice::new(
            "background_unavailable",
            "This model can't make a transparent background.",
        ));
    }
    control.map(|c| BTreeMap::from([(c.name.clone(), value)]))
}

/// The preset's packs as [`find_picked`] takes them.
fn picks(preset: &Preset) -> Vec<DraftPack> {
    let packs = preset.values.packs.iter().flatten();
    packs
        .map(|p| DraftPack {
            pack_id: p.pack_id,
            name: p.pack_name.clone(),
            extra: Extra::new(),
        })
        .collect()
}

/// FR-PRE-10: the packs found by id, under their current names. (REF also finds a pack by its
/// name; a preset doesn't.)
pub(super) fn resolve_packs(
    preset: &Preset,
    picked: Vec<PickedPack>,
    caps: &Capabilities,
    notices: &mut Vec<PresetNotice>,
) -> Option<Vec<ResolvedPack>> {
    preset.values.packs.as_ref()?;
    let mut out = vec![];
    for p in picked {
        let id = p.draft.pack_id;
        match p.found.filter(|f| f.json.pack_id == id) {
            Some(f) => out.push(ResolvedPack {
                pack_id: id,
                name: f.name,
            }),
            None => {
                let name = &p.draft.name;
                let message = format!("The reference pack \"{name}\" wasn't found.");
                notices.push(PresetNotice::new("pack_missing", message).about(name));
            }
        }
    }
    if !out.is_empty() && caps.slots.is_empty() {
        notices.push(PresetNotice::new(
            "references_unavailable",
            "This model takes no references, so the picked packs aren't sent.",
        ));
    }
    Some(out)
}

/// The export group. FR-PRE-22: a target needs a source px per square, so a project that
/// `lacks_source` (no creature size, no grid) gets creature size 1, with a notice.
pub(super) fn resolve_export(
    preset: &Preset,
    lacks_source: bool,
    notices: &mut Vec<PresetNotice>,
) -> Option<ResolvedExport> {
    let e = preset.values.export.as_ref()?;
    let sized = lacks_source && preset.kind == Kind::Token && e.target_px_per_square.is_some();
    if sized {
        notices.push(PresetNotice::new(
            "creature_size_set",
            "The creature size is set to 1, because the target px per square needs one.",
        ));
    }
    Some(ResolvedExport {
        target_px_per_square: (preset.kind == Kind::Token).then_some(e.target_px_per_square),
        format: e.format,
        creature_size: sized.then_some(1.0),
    })
}

// ---------------------------------------------------------------- the command

/// `pre_resolve{preset_id, model_id, project_id?}`.
pub struct PreResolve;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreResolveInput {
    pub preset_id: String,
    /// The model picked now; a model in the preset is used instead when it is offered.
    pub model_id: String,
    /// When given, it must be the open project (as FR-EXP-35).
    #[serde(default)]
    pub project_id: Option<Ulid>,
}

impl Validate for PreResolveInput {
    fn validate(&self) -> CoreResult<()> {
        check_id("preset_id", &self.preset_id)?;
        check_model_id("model_id", &self.model_id)
    }
}

#[derive(Debug, Serialize)]
pub struct PreResolveOutput {
    /// The model the values are for.
    pub model_id: String,
    pub values: ResolvedValues,
    pub notices: Vec<PresetNotice>,
}

/// FR-PRE-11: the preset's model when it is offered, else the current one with a notice.
fn choose_model(
    core: &Core,
    preset: &Preset,
    current: &str,
    notices: &mut Vec<PresetNotice>,
) -> CoreResult<(String, Capabilities)> {
    let current = current.trim();
    if let Some(wanted) = preset.values.model_id.as_deref()
        && wanted != current
    {
        let list = core.run::<ProviderListModels>(ListModelsInput {
            operation: Operation::Generate,
        })?;
        if list.models.iter().any(|m| m.id == wanted) {
            match capabilities(core, wanted) {
                Ok(caps) => return Ok((wanted.to_owned(), caps)),
                Err(e) if e.code == ErrorCode::UnknownModel => {}
                Err(e) => return Err(e),
            }
        }
        let known = core.state().generate.model_names.get(wanted).cloned();
        let name = known.unwrap_or_else(|| wanted.to_owned());
        let message = format!("The model \"{name}\" isn't offered, so the current model stays.");
        notices.push(PresetNotice::new("model_missing", message).about(&name));
    }
    Ok((current.to_owned(), capabilities(core, current)?))
}

impl Command for PreResolve {
    const NAME: &'static str = "pre_resolve";
    type Input = PreResolveInput;
    type Output = PreResolveOutput;

    fn run(core: &Core, input: PreResolveInput) -> CoreResult<PreResolveOutput> {
        // Only this needs the state lock: the model and the pack folders are read without it.
        let (preset, settings, lacks_source) = {
            let state = core.state();
            let preset = effective(&state.settings)
                .find(&input.preset_id)
                .ok_or_else(|| not_found("preset_id"))?;
            let mut lacks_source = false;
            if input.project_id.is_some() {
                let p = state.project.as_ref().ok_or_else(no_project)?;
                crate::project::check_open_id(p, input.project_id)?;
                if p.manifest.kind != preset.kind {
                    return Err(CoreError::invalid(
                        "preset_id",
                        "that preset is for another asset type",
                    ));
                }
                lacks_source = !crate::export::current_settings(&state.exp, p).has_source();
            }
            (preset, state.settings.clone(), lacks_source)
        };
        let mut notices = vec![];
        let (model_id, caps) = choose_model(core, &preset, &input.model_id, &mut notices)?;
        let all = helpers::effective(&settings);
        let prompt_helpers = resolve_helpers(&preset, &all, &mut notices);
        let size = resolve_shape(&preset, &caps, &mut notices)?;
        let controls = resolve_background(&preset, &caps, &mut notices);
        let picked = find_picked(&core.ctx, &settings, &picks(&preset));
        let packs = resolve_packs(&preset, picked, &caps, &mut notices);
        let export = resolve_export(&preset, lacks_source, &mut notices);
        Ok(PreResolveOutput {
            model_id,
            values: ResolvedValues {
                prompt_helpers,
                size,
                controls,
                packs,
                export,
            },
            notices,
        })
    }
}
