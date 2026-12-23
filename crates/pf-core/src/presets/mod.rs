//! Token and item presets (PRE, [token-item-presets spec](../../../../docs/specs/token-item-presets.md)).
//!
//! A preset is a named set of choices the app already has: helper ticks, shape, background, packs,
//! model and export settings (FR-PRE-01, 02). This module holds the model, its limits, the four
//! built-ins (Appendix A) and the `presets` settings section (FR-PRE-04). [`commands`] are the
//! `pre_*` commands and [`resolve`] works out a preset's values for a model (FR-PRE-06 to 11).
//!
//! The section is kept raw in [`Settings`]: one that can't be read never resets the file. It means
//! built-ins only, with a warning, and the next write sets it aside ([`set_aside`]).

pub mod commands;
pub mod resolve;

#[cfg(test)]
mod tests;

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ulid::Ulid;

use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::export::settings::ExportFormat;
use crate::generate::size::GenSize;
use crate::manifest::{Extra, Kind};
use crate::naming::same_name;
use crate::prompt::helpers::{self, BUILTIN_PREFIX, MAX_LABEL_CHARS, MAX_TICKS};
use crate::region_edit::commands::check_model_id;
use crate::settings::{Settings, SettingsWarning};

/// At most this many user-made presets (FR-PRE-01), checked when one is added.
pub const MAX_PRESETS: usize = 40;
/// Name length, characters (FR-PRE-01).
pub const MAX_NAME_CHARS: usize = 40;
/// At most this many packs in a preset (as the New image draft).
const MAX_PACKS: usize = 1000;
const MAX_ID_CHARS: usize = 100;
const MAX_ASPECT_CHARS: usize = 20;
const MAX_PACK_NAME_CHARS: usize = 255;
/// The settings section (schema §5).
pub const SECTION: &str = "presets";
/// Where an unreadable section is kept once a new one is started (FR-PRE-04).
pub const UNREADABLE: &str = "presets_unreadable";
/// Warning code when the stored section is invalid (FR-PRE-04).
pub const WARNING_INVALID: &str = "presets_invalid";
/// The stored `last` for "No preset".
pub const LAST_NONE: &str = "none";
/// Event: a preset was saved or deleted; payload = the `pre_list` result.
pub const EVENT_CHANGED: &str = "pre:changed";

// ---------------------------------------------------------------- the model

/// A helper a preset ticks. The label is only for the notice when the helper is gone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetHelper {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetShape {
    /// A `w:h` ratio.
    pub aspect: String,
    pub long_side: u32,
    #[serde(flatten)]
    pub extra: Extra,
}

impl PresetShape {
    /// As GEN's draft size.
    pub fn size(&self) -> GenSize {
        GenSize::Ratio {
            aspect: self.aspect.clone(),
            long_side: self.long_side,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    Transparent,
    Opaque,
}

impl Background {
    /// The value of a model's background control.
    pub fn as_str(self) -> &'static str {
        match self {
            Background::Transparent => "transparent",
            Background::Opaque => "opaque",
        }
    }
}

/// A picked pack. The name is only for the notice when the pack is gone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetPack {
    pub pack_id: Ulid,
    pub pack_name: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetExport {
    /// Tokens only; `None` = full resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_px_per_square: Option<i64>,
    pub format: ExportFormat,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The groups of FR-PRE-02. An absent one is left alone when the preset is applied. Unknown
/// fields (a newer version's groups) are kept in the settings file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PresetValues {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helpers: Option<Vec<PresetHelper>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<PresetShape>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packs: Option<Vec<PresetPack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export: Option<PresetExport>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl PresetValues {
    /// Every place that keeps unknown fields, with its path.
    fn extras(&mut self) -> Vec<(String, &mut Extra)> {
        let mut out = vec![("values".to_owned(), &mut self.extra)];
        for (i, h) in self.helpers.iter_mut().flatten().enumerate() {
            out.push((format!("values.helpers[{i}]"), &mut h.extra));
        }
        for (i, p) in self.packs.iter_mut().flatten().enumerate() {
            out.push((format!("values.packs[{i}]"), &mut p.extra));
        }
        if let Some(s) = &mut self.shape {
            out.push(("values.shape".into(), &mut s.extra));
        }
        if let Some(e) = &mut self.export {
            out.push(("values.export".into(), &mut e.extra));
        }
        out
    }

    /// The path of a field this version doesn't know (refused in a command's input).
    fn unknown_field(&self) -> Option<String> {
        self.clone()
            .extras()
            .into_iter()
            .find_map(|(at, extra)| extra.keys().next().map(|k| format!("{at}.{k}")))
    }

    /// Without the fields this version doesn't know, as the commands return it.
    fn known(mut self) -> Self {
        for (_, extra) in self.extras() {
            extra.clear();
        }
        self
    }

    /// Takes over what this version doesn't know from the stored values an update replaces.
    fn keep_unknown(&mut self, old: PresetValues) {
        self.extra = old.extra;
        if let (Some(new), Some(old)) = (&mut self.shape, old.shape) {
            new.extra = old.extra;
        }
        if let (Some(new), Some(old)) = (&mut self.export, old.export) {
            new.extra = old.extra;
        }
        for new in self.helpers.iter_mut().flatten() {
            if let Some(old) = old.helpers.iter().flatten().find(|o| o.id == new.id) {
                new.extra = old.extra.clone();
            }
        }
        for new in self.packs.iter_mut().flatten() {
            let mut olds = old.packs.iter().flatten();
            if let Some(old) = olds.find(|o| o.pack_id == new.pack_id) {
                new.extra = old.extra.clone();
            }
        }
    }
}

/// A preset as the app uses it (FR-PRE-01) and as the commands return it (§9).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Preset {
    pub id: String,
    /// Token or item, never map.
    pub kind: Kind,
    pub name: String,
    pub values: PresetValues,
    pub builtin: bool,
}

// ---------------------------------------------------------------- built-ins

/// A built-in as shipped (Appendix A).
#[derive(Debug, Clone, Copy)]
pub struct BuiltinPreset {
    pub id: &'static str,
    pub kind: Kind,
    pub name: &'static str,
    pub helpers: &'static [&'static str],
    pub aspect: &'static str,
    pub background: Background,
    pub target: Option<i64>,
}

/// Appendix A, in its order: the first of each kind is the one a new project starts with.
pub const BUILTINS: [BuiltinPreset; 4] = [
    BuiltinPreset {
        id: "builtin:token-top-down",
        kind: Kind::Token,
        name: "Token, top-down",
        helpers: &["builtin:token-single", "builtin:no-text"],
        aspect: "1:1",
        background: Background::Transparent,
        target: Some(140),
    },
    BuiltinPreset {
        id: "builtin:token-portrait",
        kind: Kind::Token,
        name: "Token, portrait",
        helpers: &["builtin:token-portrait", "builtin:no-text"],
        aspect: "1:1",
        background: Background::Transparent,
        target: Some(140),
    },
    BuiltinPreset {
        id: "builtin:item-icon",
        kind: Kind::Item,
        name: "Item, icon",
        helpers: &[
            "builtin:item-single",
            "builtin:item-icon",
            "builtin:no-text",
        ],
        aspect: "1:1",
        background: Background::Transparent,
        target: None,
    },
    BuiltinPreset {
        id: "builtin:item-illustration",
        kind: Kind::Item,
        name: "Item, illustration",
        helpers: &[
            "builtin:item-single",
            "builtin:item-plain-bg",
            "builtin:no-text",
        ],
        aspect: "4:5",
        background: Background::Opaque,
        target: None,
    },
];

/// The long side of every built-in's shape (Appendix A).
const BUILTIN_LONG_SIDE: u32 = 1024;

impl BuiltinPreset {
    pub fn preset(&self) -> Preset {
        let helpers = self.helpers.iter().map(|id| PresetHelper {
            id: (*id).to_owned(),
            label: helpers::starter(id).map_or(*id, |s| s.label).to_owned(),
            extra: Extra::new(),
        });
        Preset {
            id: self.id.to_owned(),
            kind: self.kind,
            name: self.name.to_owned(),
            values: PresetValues {
                helpers: Some(helpers.collect()),
                shape: Some(PresetShape {
                    aspect: self.aspect.to_owned(),
                    long_side: BUILTIN_LONG_SIDE,
                    extra: Extra::new(),
                }),
                background: Some(self.background),
                export: Some(PresetExport {
                    target_px_per_square: self.target,
                    format: ExportFormat::Png,
                    extra: Extra::new(),
                }),
                ..Default::default()
            },
            builtin: true,
        }
    }
}

// ---------------------------------------------------------------- validation

/// FR-PRE-01: only tokens and items have presets.
pub fn check_kind(field: &str, kind: Kind) -> CoreResult<()> {
    if kind == Kind::Map {
        return Err(CoreError::invalid(field, "maps have no presets"));
    }
    Ok(())
}

fn length(field: &str, what: &str, s: &str, max: usize) -> CoreResult<()> {
    let n = s.trim().chars().count();
    if n == 0 || n > max {
        return Err(CoreError::invalid(
            field,
            format!("{what} is 1 to {max} characters"),
        ));
    }
    Ok(())
}

pub fn check_name(field: &str, name: &str) -> CoreResult<()> {
    length(field, "a preset name", name, MAX_NAME_CHARS)
}

/// FR-PRE-02's limits. Ids that point at nothing are fine: a deleted helper, pack or model is
/// skipped with a notice when the preset is applied.
pub fn check_values(kind: Kind, v: &PresetValues) -> CoreResult<()> {
    let list = v.helpers.as_deref().unwrap_or_default();
    if list.len() > MAX_TICKS {
        return Err(CoreError::invalid("values.helpers", "too many helpers"));
    }
    let mut seen = HashSet::new();
    for (i, h) in list.iter().enumerate() {
        let id = format!("values.helpers[{i}].id");
        length(&id, "a helper id", &h.id, MAX_ID_CHARS)?;
        if !seen.insert(h.id.as_str()) {
            return Err(CoreError::invalid(id, "the same helper is listed twice"));
        }
        let label = format!("values.helpers[{i}].label");
        length(&label, "a helper label", &h.label, MAX_LABEL_CHARS)?;
    }
    if let Some(s) = &v.shape {
        length(
            "values.shape.aspect",
            "the ratio",
            &s.aspect,
            MAX_ASPECT_CHARS,
        )?;
        s.size().validate("values.shape")?;
    }
    let packs = v.packs.as_deref().unwrap_or_default();
    if packs.len() > MAX_PACKS {
        return Err(CoreError::invalid("values.packs", "too many packs"));
    }
    let mut seen = HashSet::new();
    for (i, p) in packs.iter().enumerate() {
        if !seen.insert(p.pack_id) {
            return Err(CoreError::invalid(
                format!("values.packs[{i}].pack_id"),
                "the same pack is listed twice",
            ));
        }
        let name = format!("values.packs[{i}].pack_name");
        length(&name, "a pack name", &p.pack_name, MAX_PACK_NAME_CHARS)?;
    }
    if let Some(m) = &v.model_id {
        check_model_id("values.model_id", m)?;
    }
    if let Some(t) = v.export.as_ref().and_then(|e| e.target_px_per_square) {
        const FIELD: &str = "values.export.target_px_per_square";
        if kind != Kind::Token {
            return Err(CoreError::invalid(
                FIELD,
                "only a token preset has a target px per square",
            ));
        }
        let (min, max) = (pf_imaging::MIN_PX_PER_SQUARE, pf_imaging::MAX_PX_PER_SQUARE);
        if !(i64::from(min)..=i64::from(max)).contains(&t) {
            return Err(CoreError::invalid(
                FIELD,
                format!("the target is {min} to {max} px per square"),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- the settings section

/// A stored preset: `items[]{id, kind, name, values}`. Unknown fields are kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredPreset {
    pub id: Ulid,
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub values: PresetValues,
    #[serde(flatten)]
    pub extra: Extra,
}

impl StoredPreset {
    pub fn preset(&self) -> Preset {
        Preset {
            id: self.id.to_string(),
            kind: self.kind,
            name: self.name.clone(),
            values: self.values.clone().known(),
            builtin: false,
        }
    }
}

/// Each kind's last choice for a new project (FR-PRE-15): a preset id or [`LAST_NONE`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Last {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Last {
    /// Each kind's slot. Maps have none.
    fn slots(&mut self) -> [(Kind, &mut Option<String>); 2] {
        [(Kind::Token, &mut self.token), (Kind::Item, &mut self.item)]
    }
}

/// The section `presets{items[], last{}}` (schema §5). Unknown fields are kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PresetSection {
    #[serde(default)]
    pub items: Vec<StoredPreset>,
    #[serde(default)]
    pub last: Last,
    #[serde(flatten)]
    pub extra: Extra,
}

impl PresetSection {
    /// The built-ins in Appendix A's order, then the user's by name.
    pub fn presets(&self) -> Vec<Preset> {
        let mut mine: Vec<Preset> = self.items.iter().map(StoredPreset::preset).collect();
        mine.sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
        let mut out: Vec<Preset> = BUILTINS.iter().map(BuiltinPreset::preset).collect();
        out.append(&mut mine);
        out
    }

    pub fn find(&self, id: &str) -> Option<Preset> {
        self.presets().into_iter().find(|p| p.id == id)
    }

    /// The last choices that can still be made: a preset that is gone is left out.
    pub fn valid_last(&self) -> Last {
        let mut last = self.last.clone();
        last.extra.clear();
        for (kind, slot) in last.slots() {
            slot.take_if(|id| {
                id != LAST_NONE && self.find(id).is_none_or(|preset| preset.kind != kind)
            });
        }
        last
    }
}

/// Parses and checks a stored section. Rules a newer version can break without the user's doing
/// don't count: the limit of 40, a built-in's name, and ids that point at nothing.
pub fn parse_section(value: &Value) -> CoreResult<PresetSection> {
    let section: PresetSection = serde_json::from_value(value.clone())
        .map_err(|e| CoreError::invalid(SECTION, format!("invalid {SECTION} settings: {e}")))?;
    for (i, p) in section.items.iter().enumerate() {
        check_kind(&format!("items[{i}].kind"), p.kind)?;
        check_name(&format!("items[{i}].name"), &p.name)?;
        check_values(p.kind, &p.values)?;
        for other in &section.items[..i] {
            if other.id == p.id {
                return Err(CoreError::invalid(
                    format!("items[{i}].id"),
                    "the same preset is listed twice",
                ));
            }
            if other.kind == p.kind && same_name(&other.name, &p.name) {
                return Err(CoreError::invalid(
                    format!("items[{i}].name"),
                    "two presets have the same name",
                ));
            }
        }
    }
    Ok(section)
}

/// The section in use: an absent or an invalid one means built-ins only.
pub fn effective(settings: &Settings) -> PresetSection {
    settings
        .presets
        .as_ref()
        .and_then(|v| parse_section(v).ok())
        .unwrap_or_default()
}

/// The load warning for an invalid section, if any. The parser's text goes to the log only.
pub fn load_warning(settings: &Settings) -> Option<SettingsWarning> {
    let e = parse_section(settings.presets.as_ref()?).err()?;
    tracing::warn!(code = %e.code, error = %e.message, "presets settings invalid; built-ins only");
    Some(SettingsWarning {
        code: WARNING_INVALID,
        message: "Your own presets couldn't be read, so only the built-in ones are shown. The \
                  unreadable part stays in the settings file."
            .into(),
    })
}

/// FR-PRE-04: keeps an unreadable section beside the new one. The first goes to
/// `presets_unreadable`; when that is taken by another one, to `presets_unreadable_2`, `_3`, …
pub(crate) fn set_aside(extra: &mut Extra, section: Value) {
    let mut key = UNREADABLE.to_owned();
    let mut n = 1;
    while let Some(kept) = extra.get(&key) {
        if *kept == section {
            return;
        }
        n += 1;
        key = format!("{UNREADABLE}_{n}");
    }
    extra.insert(key, section);
}

// ---------------------------------------------------------------- errors

pub(crate) fn not_found(field: &str) -> CoreError {
    CoreError::new(ErrorCode::NotFound, "no such preset").with_field(field)
}

fn name_taken(name: &str) -> CoreError {
    CoreError::new(
        ErrorCode::NameTaken,
        format!("there is already a preset named {name:?}"),
    )
    .with_field("name")
}

fn too_many() -> CoreError {
    CoreError::new(
        ErrorCode::TooMany,
        format!("at most {MAX_PRESETS} presets of your own"),
    )
    .with_detail(json!({ "max": MAX_PRESETS }))
}

/// A preset id in a command's input: longer than any id is refused before it is looked up.
fn check_id(field: &str, id: &str) -> CoreResult<()> {
    if id.is_empty() || id.len() > MAX_ID_CHARS {
        return Err(CoreError::invalid(field, "not a preset id"));
    }
    Ok(())
}

/// True for the id of a built-in, also one this version doesn't know.
fn is_builtin_id(id: &str) -> bool {
    id.starts_with(BUILTIN_PREFIX)
}
