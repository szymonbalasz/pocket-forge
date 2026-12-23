//! Preset commands (spec §9): `pre_list`, `pre_save`, `pre_delete`, `pre_set_last`. Every write is
//! one settings write (temp → rename); a failed command changes nothing (FR-PRE-24). They need no
//! project, so they work while one is read-only (FR-PRE-23).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::*;
use crate::commands::Ok_;
use crate::core::{Command, Core, Validate};
use crate::settings;

/// Changes the section and writes the settings. An unreadable section is set aside first
/// (FR-PRE-04), and its startup warning goes.
fn write<T>(
    core: &Core,
    change: impl FnOnce(&mut PresetSection) -> CoreResult<T>,
) -> CoreResult<T> {
    let mut state = core.state();
    let mut next = state.settings.clone();
    let mut section = match next.presets.take() {
        None => PresetSection::default(),
        Some(v) => parse_section(&v).unwrap_or_else(|_| {
            set_aside(&mut next.extra, v);
            PresetSection::default()
        }),
    };
    let out = change(&mut section)?;
    let value = serde_json::to_value(&section)
        .map_err(|e| CoreError::internal(format!("serialising presets: {e}")))?;
    next.presets = Some(value);
    settings::save(&core.ctx, &next)?;
    state.settings = next;
    state
        .settings_warnings
        .retain(|w| w.code != WARNING_INVALID);
    Ok(out)
}

fn emit_changed(core: &Core) {
    let list = PreListOutput::of(&effective(&core.state().settings), None);
    core.ctx.emit(
        EVENT_CHANGED,
        serde_json::to_value(list).unwrap_or(Value::Null),
    );
}

// ---------------------------------------------------------------- list

/// `pre_list`: the built-ins, then the user's presets by name, and each kind's last choice.
pub struct PreList;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreListInput {
    /// Only this kind's presets. Maps have none.
    #[serde(default)]
    pub kind: Option<Kind>,
}

impl Validate for PreListInput {}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PreListOutput {
    pub presets: Vec<Preset>,
    pub last: Last,
}

impl PreListOutput {
    fn of(section: &PresetSection, kind: Option<Kind>) -> Self {
        let mut presets = section.presets();
        presets.retain(|p| kind.is_none_or(|k| k == p.kind));
        PreListOutput {
            presets,
            last: section.valid_last(),
        }
    }
}

impl Command for PreList {
    const NAME: &'static str = "pre_list";
    type Input = PreListInput;
    type Output = PreListOutput;

    fn run(core: &Core, input: PreListInput) -> CoreResult<PreListOutput> {
        let section = effective(&core.state().settings);
        Ok(PreListOutput::of(&section, input.kind))
    }
}

// ---------------------------------------------------------------- save

/// `pre_save` (FR-PRE-17, 18): a new preset without an `id`, an update or a rename with one.
pub struct PreSave;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreSaveInput {
    #[serde(default)]
    pub id: Option<String>,
    pub kind: Kind,
    pub name: String,
    pub values: PresetValues,
}

fn check_own_id(id: &str) -> CoreResult<()> {
    check_id("id", id)?;
    if is_builtin_id(id) {
        return Err(CoreError::invalid(
            "id",
            "a built-in preset can't be changed; save your own version of it",
        ));
    }
    Ok(())
}

impl Validate for PreSaveInput {
    fn validate(&self) -> CoreResult<()> {
        if let Some(id) = &self.id {
            check_own_id(id)?;
        }
        check_kind("kind", self.kind)?;
        check_name("name", &self.name)?;
        if let Some(field) = self.values.unknown_field() {
            return Err(CoreError::invalid(field, "a preset has no such field"));
        }
        check_values(self.kind, &self.values)
    }
}

impl Command for PreSave {
    const NAME: &'static str = "pre_save";
    type Input = PreSaveInput;
    type Output = Preset;

    fn run(core: &Core, input: PreSaveInput) -> CoreResult<Preset> {
        let PreSaveInput {
            id,
            kind,
            name,
            mut values,
        } = input;
        let name = name.trim().to_owned();
        values.model_id = values.model_id.map(|m| m.trim().to_owned());
        let saved = write(core, |section| {
            let at = match &id {
                None => None,
                Some(id) => Some(
                    section
                        .items
                        .iter()
                        .position(|p| p.id.to_string() == *id)
                        .ok_or_else(|| not_found("id"))?,
                ),
            };
            let old = at.map(|i| &section.items[i]);
            if old.is_some_and(|p| p.kind != kind) {
                return Err(CoreError::invalid(
                    "kind",
                    "a saved preset keeps its asset type",
                ));
            }
            // A name that stays is fine even if a newer version has a built-in by that name.
            let renamed = old.is_none_or(|p| p.name != name);
            if renamed {
                let own = old.map(|p| p.id.to_string());
                let taken = section.presets().iter().any(|p| {
                    p.kind == kind && Some(&p.id) != own.as_ref() && same_name(&p.name, &name)
                });
                if taken {
                    return Err(name_taken(&name));
                }
            }
            let i = match at {
                Some(i) => {
                    let item = &mut section.items[i];
                    values.keep_unknown(std::mem::take(&mut item.values));
                    item.name = name;
                    item.values = values;
                    i
                }
                None => {
                    if section.items.len() >= MAX_PRESETS {
                        return Err(too_many());
                    }
                    section.items.push(StoredPreset {
                        id: core.ctx.new_id(),
                        kind,
                        name,
                        values,
                        extra: Extra::new(),
                    });
                    section.items.len() - 1
                }
            };
            Ok(section.items[i].preset())
        })?;
        emit_changed(core);
        Ok(saved)
    }
}

// ---------------------------------------------------------------- delete

/// `pre_delete` (FR-PRE-18): there is no trash. Projects keep the values they copied.
pub struct PreDelete;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreDeleteInput {
    pub id: String,
}

impl Validate for PreDeleteInput {
    fn validate(&self) -> CoreResult<()> {
        check_own_id(&self.id)
    }
}

impl Command for PreDelete {
    const NAME: &'static str = "pre_delete";
    type Input = PreDeleteInput;
    type Output = Ok_;

    fn run(core: &Core, input: PreDeleteInput) -> CoreResult<Ok_> {
        write(core, |section| {
            let before = section.items.len();
            section.items.retain(|p| p.id.to_string() != input.id);
            if section.items.len() == before {
                return Err(not_found("id"));
            }
            for (_, slot) in section.last.slots() {
                slot.take_if(|id| *id == input.id);
            }
            Ok(())
        })?;
        emit_changed(core);
        Ok(Ok_ {})
    }
}

// ---------------------------------------------------------------- the last choice

/// `pre_set_last` (FR-PRE-15): what the next new project of this kind starts with.
pub struct PreSetLast;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreSetLastInput {
    pub kind: Kind,
    /// `null` = "No preset".
    pub preset_id: Option<String>,
}

impl Validate for PreSetLastInput {
    fn validate(&self) -> CoreResult<()> {
        check_kind("kind", self.kind)?;
        self.preset_id
            .as_deref()
            .map_or(Ok(()), |id| check_id("preset_id", id))
    }
}

impl Command for PreSetLast {
    const NAME: &'static str = "pre_set_last";
    type Input = PreSetLastInput;
    type Output = Ok_;

    fn run(core: &Core, input: PreSetLastInput) -> CoreResult<Ok_> {
        write(core, |section| {
            let choice = match input.preset_id {
                None => LAST_NONE.to_owned(),
                Some(id) => {
                    section
                        .find(&id)
                        .filter(|p| p.kind == input.kind)
                        .ok_or_else(|| not_found("preset_id"))?
                        .id
                }
            };
            for (kind, slot) in section.last.slots() {
                if kind == input.kind {
                    *slot = Some(choice.clone());
                }
            }
            Ok(())
        })?;
        Ok(Ok_ {})
    }
}
