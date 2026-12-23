//! Export settings (manifest-schema §4.10), their limits and the plan (FR-EXP-06..08, 11, 13,
//! 14, 24). The size maths is `pf-imaging`'s `sizing`; this maps it to commands and the manifest.

use std::path::Path;

use pf_imaging::{
    AlphaInfo, CREATURE_SIZES, GridInput, ImageFormat, InvalidSetting, Limit, MAX_CELLS, STRIP_H,
    Sizing, check_ranges, format_unavailable, plan_size,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::manifest::{EXPORTS_DIR, Kind};
use crate::time::Timestamp;

/// How the grid is entered (FR-EXP-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridMode {
    /// Source px per square.
    Px,
    /// Grid size in cells.
    Cells,
}

/// Grid input `{mode, source_px_per_square?, cols?, rows?}`. Both modes keep their values; only
/// the active mode's are checked. Whole numbers are `i64` so an out-of-range value reaches the
/// limit check (`invalid_settings`) instead of failing to parse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub mode: GridMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_px_per_square: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cols: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i64>,
}

/// Output format (FR-EXP-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Png,
    Jpeg,
    Webp,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 3] = [ExportFormat::Png, ExportFormat::Jpeg, ExportFormat::Webp];

    /// File extension (FR-EXP-14).
    pub fn ext(self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Jpeg => "jpg",
            ExportFormat::Webp => "webp",
        }
    }

    pub fn image_format(self) -> ImageFormat {
        match self {
            ExportFormat::Png => ImageFormat::Png,
            ExportFormat::Jpeg => ImageFormat::Jpeg,
            ExportFormat::Webp => ImageFormat::Webp,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Jpeg => "jpeg",
            ExportFormat::Webp => "webp",
        }
    }
}

/// The settings the owner edits (EXP §9 `export_set_settings`): manifest `export` minus `last`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSettings {
    pub grid: Grid,
    /// Squares a side a token takes (FR-PRE-19); while set, it counts instead of `grid`. `None`:
    /// never set, and in a command input "the project's own" ([`Self::or_current`], R170).
    /// `Some(None)` (`null`): none, so the grid counts.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::project::present_field"
    )]
    pub creature_size: Option<Option<f64>>,
    #[serde(default)]
    pub target_px_per_square: Option<i64>,
    pub format: ExportFormat,
    /// Keep the base image's transparency (FR-EXP-37). `None`: never set, which means on; a
    /// command input without it takes the project's current value ([`Self::or_current`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_alpha: Option<bool>,
}

/// The limit check for whole numbers given as `i64` (a `u32` parameter of `plan_size`).
fn whole(field: &'static str, v: i64, min: i64, max: i64) -> Result<u32, InvalidSetting> {
    let limit = if v < min {
        Limit::Min(min as f64)
    } else if v > max {
        Limit::Max(max as f64)
    } else {
        return Ok(v as u32);
    };
    Err(InvalidSetting { field, limit })
}

impl ExportSettings {
    /// The settings when nothing was ever chosen: no grid, full resolution, PNG.
    pub fn defaults() -> Self {
        ExportSettings {
            grid: Grid {
                mode: GridMode::Px,
                source_px_per_square: None,
                cols: None,
                rows: None,
            },
            creature_size: None,
            target_px_per_square: None,
            format: ExportFormat::Png,
            keep_alpha: None,
        }
    }

    /// The settings with what the caller left out taken from `current` (FR-EXP-06, 37, R170).
    /// "No creature size" for a project that never had one stays unwritten.
    pub fn or_current(mut self, current: &ExportSettings) -> Self {
        self.creature_size = match (self.creature_size, current.creature_size) {
            (None, own) => own,
            (Some(None), None) => None,
            (given, _) => given,
        };
        self.keep_alpha = self.keep_alpha.or(current.keep_alpha);
        self
    }

    /// Whether an export as `format` keeps the transparency of a base image that has some
    /// (FR-EXP-36, 37).
    pub fn keeps_alpha(&self, format: ExportFormat, base: Option<AlphaInfo>) -> bool {
        format != ExportFormat::Jpeg
            && self.keep_alpha.unwrap_or(true)
            && base.is_some_and(|a| a.transparent)
    }

    /// The creature size, if one is set.
    pub fn size(&self) -> Option<f64> {
        self.creature_size.flatten()
    }

    /// Whether a creature size or a grid gives a source px per square (once there is an image), so
    /// a target can be set (FR-EXP-07, FR-PRE-22).
    pub fn has_source(&self) -> bool {
        self.grid_input().is_ok_and(|g| g.is_some())
    }

    /// Only a token has a creature size: `invalid_settings{field: creature_size}` for a value on
    /// a map or an item (FR-EXP-06).
    pub fn check_kind(&self, kind: Kind) -> CoreResult<()> {
        if kind != Kind::Token && self.size().is_some() {
            return Err(CoreError::new(
                ErrorCode::InvalidSettings,
                "only tokens have a creature size",
            )
            .with_field("creature_size"));
        }
        Ok(())
    }

    /// The settings stored in the manifest `export` record of a `kind` project, if it has any. A
    /// creature size that means nothing here (the folder was moved out of Tokens, or a value this
    /// version doesn't know) counts as never set, so the project still exports.
    pub fn from_record(record: Option<&Value>, kind: Kind) -> Option<Self> {
        let r = record?.as_object()?;
        let usable = |k: &str, v: &Value| {
            k != "creature_size"
                || (kind == Kind::Token
                    && (v.is_null() || v.as_f64().is_some_and(|n| CREATURE_SIZES.contains(&n))))
        };
        let fields: Map<String, Value> = [
            "grid",
            "creature_size",
            "target_px_per_square",
            "format",
            "keep_alpha",
        ]
        .into_iter()
        .filter_map(|k| r.get(k).map(|v| (k, v)))
        .filter(|(k, v)| usable(k, v))
        .map(|(k, v)| (k.to_owned(), v.clone()))
        .collect();
        if !fields.contains_key("grid") || !fields.contains_key("format") {
            return None;
        }
        serde_json::from_value(Value::Object(fields)).ok()
    }

    /// The fields PRJ merges into the manifest `export` record (R30, R6).
    pub fn record_fields(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        }
    }

    /// What gives the source px per square: the creature size, else the grid's active mode.
    fn grid_input(&self) -> Result<Option<GridInput>, InvalidSetting> {
        if let Some(squares) = self.size() {
            return Ok(Some(GridInput::CreatureSize(squares)));
        }
        let max = i64::from(MAX_CELLS);
        Ok(match self.grid.mode {
            GridMode::Px => self.grid.source_px_per_square.map(GridInput::PxPerSquare),
            GridMode::Cells => match self.grid.cols {
                None => None,
                Some(c) => Some(GridInput::Cells {
                    cols: whole("cols", c, 1, max)?,
                    rows: self
                        .grid
                        .rows
                        .map(|r| whole("rows", r, 1, max))
                        .transpose()?,
                }),
            },
        })
    }

    /// The grid and target as `pf-imaging` takes them.
    fn inputs(&self) -> Result<(Option<GridInput>, Option<u32>), InvalidSetting> {
        let grid = self.grid_input()?;
        let target = self
            .target_px_per_square
            .map(|t| {
                if grid.is_none() {
                    // `check_ranges` reports `requires` before the range.
                    return Ok(1);
                }
                let (min, max) = (
                    i64::from(pf_imaging::MIN_PX_PER_SQUARE),
                    i64::from(pf_imaging::MAX_PX_PER_SQUARE),
                );
                whole("target_px_per_square", t, min, max)
            })
            .transpose()?;
        Ok((grid, target))
    }

    fn sizing_raw(&self, width: u32, height: u32) -> Result<Sizing, InvalidSetting> {
        let (grid, target) = self.inputs()?;
        plan_size(width, height, grid, target)
    }

    /// The checks of `export_set_settings`: with an image all of [`Self::sizing`]'s, without one
    /// the ranges only (FR-EXP-04).
    pub fn check(&self, image: Option<(u32, u32)>) -> CoreResult<()> {
        match image {
            Some((w, h)) => self.sizing_raw(w, h).map(drop),
            None => self.inputs().and_then(|(g, t)| check_ranges(g, t)),
        }
        .map_err(invalid_settings)
    }

    /// Output size and scale for a `width × height` original (FR-EXP-06..08), or
    /// `invalid_settings{field, detail.limit}` (R43).
    pub fn sizing(&self, width: u32, height: u32) -> CoreResult<Sizing> {
        self.sizing_raw(width, height).map_err(invalid_settings)
    }

    /// `(source, target)` px per square for EDT's display size (FR-EXP-26). The source follows
    /// the current image: null with none. The target is the saved one also where it doesn't fit
    /// that image, so the panel shows it and the plan says why.
    pub fn px_per_square(&self, image: Option<(u32, u32)>) -> (Option<f64>, Option<i64>) {
        let grid = self.grid_input().ok().flatten();
        let target = self.inputs().ok().and_then(|(_, target)| target);
        let source = grid.zip(image).and_then(|(g, (w, h))| {
            pf_imaging::source_px_per_square(g, w, h)
                .ok()
                .map(|(s, _)| s)
        });
        (source, grid.and(target).map(i64::from))
    }
}

/// `invalid_settings` with `field` and `detail.limit{min|max|requires|one_of}` (R43).
pub fn invalid_settings(e: InvalidSetting) -> CoreError {
    let limit = match e.limit {
        Limit::Min(v) => json!({ "min": v }),
        Limit::Max(v) => json!({ "max": v }),
        Limit::Requires(f) => json!({ "requires": f }),
        Limit::OneOf(values) => json!({ "one_of": values }),
    };
    CoreError::new(ErrorCode::InvalidSettings, e.to_string())
        .with_field(e.field)
        .with_detail(json!({ "limit": limit }))
}

/// `<project name>_<target>px.<ext>`, or `<project name>.<ext>` (FR-EXP-14).
pub fn file_name(project: &str, target: Option<i64>, format: ExportFormat) -> String {
    match target {
        Some(t) => format!("{project}_{t}px.{}", format.ext()),
        None => format!("{project}.{}", format.ext()),
    }
}

/// The project-relative destination, `exports/<file name>` (FR-EXP-13, R43).
pub fn rel_path(project: &str, target: Option<i64>, format: ExportFormat) -> String {
    format!("{EXPORTS_DIR}/{}", file_name(project, target, format))
}

/// The absolute path of a project-relative `/` path, with the platform's separators (so
/// `export:done.path` reads as one path on Windows).
pub fn abs_path(dir: &Path, rel: &str) -> std::path::PathBuf {
    rel.split('/')
        .fold(dir.to_path_buf(), |p, part| p.join(part))
}

/// `exists{bytes, mtime}` of a destination file, or `None`.
pub fn existing(path: &Path) -> Option<Value> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    Some(json!({
        "bytes": meta.len(),
        "mtime": crate::project::mtime_of(&meta),
    }))
}

/// One `formats[]` row of the plan (FR-EXP-11).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FormatRow {
    pub format: ExportFormat,
    pub available: bool,
    pub reason: Option<&'static str>,
}

/// A plan warning `{code, message}`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanWarning {
    pub code: &'static str,
    pub message: String,
}

/// `export_plan` result (FR-EXP-24). `path` is project-relative (R43).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub formats: Vec<FormatRow>,
    pub path: String,
    pub exists: Option<Value>,
    pub est_peak_mib: u64,
    /// Whether the base image has transparent pixels; `None` until it is decoded (FR-EXP-39).
    pub transparent: Option<bool>,
    pub warnings: Vec<PlanWarning>,
}

/// Above this estimated peak the plan warns (FR-EXP-24).
pub const PEAK_WARN_MIB: u64 = 2048;

/// Estimated peak memory of an export in MiB (FR-EXP-24, EXP §12): PRJ's decoded original plus
/// a strip and its encoder copy when streaming; otherwise the full flatten, and for a rescale the
/// resampler's intermediate (output width × source height) and the output, and for WebP the
/// encoder's copy of the output.
pub fn est_peak_mib(width: u32, height: u32, sizing: &Sizing, format: ExportFormat) -> u64 {
    const MIB: f64 = 1024.0 * 1024.0;
    let rgb = |w: u32, h: u32| f64::from(w) * f64::from(h) * 3.0;
    let original = rgb(width, height);
    let streams = !sizing.rescales() && format != ExportFormat::Webp;
    let extra = if streams {
        rgb(width, STRIP_H) * 2.0
    } else {
        let out = rgb(sizing.width, sizing.height);
        let resize = if sizing.rescales() {
            rgb(sizing.width, height) + out
        } else {
            0.0
        };
        let webp = if format == ExportFormat::Webp {
            out * 2.0
        } else {
            0.0
        };
        original + resize + webp
    };
    ((original + extra) / MIB).ceil() as u64
}

/// [`est_peak_mib`] for an export that keeps transparency (FR-EXP-39): 4 bytes per px, the base
/// file's rows besides the flatten (all of them when the file can't be `streamed`), and a rescale
/// that frees its source after the first pass.
pub fn est_peak_mib_alpha(
    width: u32,
    height: u32,
    sizing: &Sizing,
    format: ExportFormat,
    streamed: bool,
) -> u64 {
    const MIB: f64 = 1024.0 * 1024.0;
    let px = |w: u32, h: u32| f64::from(w) * f64::from(h);
    let original = px(width, height) * 3.0;
    let base = if streamed {
        px(width, STRIP_H)
    } else {
        px(width, height)
    } * 4.0;
    let flatten = px(width, STRIP_H) * 6.0 + base;
    let extra = if !sizing.rescales() && format != ExportFormat::Webp {
        flatten
    } else {
        let full = px(width, height) * 4.0;
        let out = px(sizing.width, sizing.height) * 4.0;
        let resize = if sizing.rescales() {
            let pass = px(width, sizing.height) * 4.0;
            (full + pass).max(pass + out)
        } else {
            0.0
        };
        let webp = if format == ExportFormat::Webp {
            out * 3.0
        } else {
            0.0
        };
        (full + flatten).max(resize).max(webp)
    };
    ((original + extra) / MIB).ceil() as u64
}

/// Why `format` can't be written at this size, or `None` (FR-EXP-11).
pub fn unavailable(format: ExportFormat, sizing: &Sizing) -> Option<&'static str> {
    format_unavailable(format.image_format(), sizing.width, sizing.height)
}

/// The plan for `settings` on a `width × height` original in project `name` at `dir` (pure: it
/// only stats the destination, FR-EXP-24).
pub fn plan(
    settings: &ExportSettings,
    name: &str,
    dir: &Path,
    width: u32,
    height: u32,
    alpha: Option<AlphaInfo>,
) -> CoreResult<Plan> {
    let sizing = settings.sizing(width, height)?;
    let path = rel_path(name, settings.target_px_per_square, settings.format);
    let mut warnings: Vec<PlanWarning> = sizing
        .warnings
        .iter()
        .map(|w| PlanWarning {
            code: match w {
                pf_imaging::SizeWarning::GridNotSquare => "grid_not_square",
                pf_imaging::SizeWarning::Upscaled => "upscaled",
            },
            message: w.message().to_owned(),
        })
        .collect();
    let est = match alpha {
        Some(a) if settings.keeps_alpha(settings.format, alpha) => {
            est_peak_mib_alpha(width, height, &sizing, settings.format, a.streamed)
        }
        _ => est_peak_mib(width, height, &sizing, settings.format),
    };
    if est > PEAK_WARN_MIB {
        warnings.push(PlanWarning {
            code: "memory",
            message: format!("Needs about {est} MiB of memory"),
        });
    }
    Ok(Plan {
        width: sizing.width,
        height: sizing.height,
        scale: sizing.scale,
        formats: ExportFormat::ALL
            .into_iter()
            .map(|format| {
                let reason = unavailable(format, &sizing);
                FormatRow {
                    format,
                    available: reason.is_none(),
                    reason,
                }
            })
            .collect(),
        exists: existing(&abs_path(dir, &path)),
        path,
        est_peak_mib: est,
        transparent: alpha.map(|a| a.transparent),
        warnings,
    })
}

/// `dest_unavailable` (EXP §9): the project folder is gone (root offline) or `exports/` can't
/// be a folder.
pub fn check_destination(dir: &Path) -> CoreResult<()> {
    let exports = dir.join(EXPORTS_DIR);
    if !dir.is_dir() || (exports.exists() && !exports.is_dir()) {
        return Err(CoreError::new(
            ErrorCode::DestUnavailable,
            "the project folder can't be written (library offline?)",
        ));
    }
    Ok(())
}

/// A `Timestamp` as JSON (for `last.at`).
pub fn stamp(t: Timestamp) -> Value {
    serde_json::to_value(t).unwrap_or(Value::Null)
}

/// `invalid_settings{field: dest}` (FR-EXP-31, 32).
fn invalid_dest(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorCode::InvalidSettings, message).with_field("dest")
}

/// FR-EXP-31: a Save as path from the dialog and the format its extension picks (`.png`,
/// `.jpg`/`.jpeg`, `.webp`, any case); `invalid_settings{field: dest}` otherwise.
pub fn save_as_target(dest: &str) -> CoreResult<(std::path::PathBuf, ExportFormat)> {
    let path = Path::new(dest);
    if !path.is_absolute() {
        return Err(invalid_dest("the Save as path must be absolute"));
    }
    let format = format_of_extension(path)
        .ok_or_else(|| invalid_dest("the file name must end in .png, .jpg, .jpeg or .webp"))?;
    Ok((crate::library::normalise(path), format))
}

/// FR-EXP-31: the Save as folder must be there (it's never made); `dest_unavailable` otherwise.
pub fn check_save_dir(path: &Path) -> CoreResult<()> {
    match path.parent() {
        Some(dir) if dir.is_dir() => Ok(()),
        _ => Err(CoreError::new(
            ErrorCode::DestUnavailable,
            "the folder isn't there (moved or offline?)",
        )),
    }
}

/// A file name's stem (`01.png` → `01`).
fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

/// FR-EXP-32: a single file's name in `exports/`. `results/NNN <slug>/NN.<ext>` (a candidate)
/// → `<project>_<NNN>-<NN>.<ext>`; any other file (`rel`: project-relative, `/`) →
/// `<project>_<file stem>.<ext>`.
pub fn file_export_name(project: &str, rel: &str, format: ExportFormat) -> String {
    let parts: Vec<&str> = rel.split('/').collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let [dir, iteration, file] = parts.as_slice()
        && *dir == crate::manifest::RESULTS_DIR
    {
        let nnn = iteration.split(' ').next().unwrap_or("");
        let nn = stem(file);
        if nnn.len() >= 3 && digits(nnn) && digits(nn) {
            return format!("{project}_{nnn}-{nn}.{}", format.ext());
        }
    }
    let file = parts.last().copied().unwrap_or(rel);
    format!("{project}_{}.{}", stem(file), format.ext())
}

/// A pack image's (or any non-project file's) Save as name: its own stem (FR-EXP-32).
pub fn plain_export_name(file: &str, format: ExportFormat) -> String {
    format!("{}.{}", stem(file), format.ext())
}

/// The format a file's extension names, if it is one the export writes.
pub fn format_of_extension(path: &Path) -> Option<ExportFormat> {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => Some(ExportFormat::Png),
        Some("jpg" | "jpeg") => Some(ExportFormat::Jpeg),
        Some("webp") => Some(ExportFormat::Webp),
        _ => None,
    }
}
