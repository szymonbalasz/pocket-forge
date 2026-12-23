// Shapes of core command inputs and outputs (pf-core `commands.rs`). Keep in step with Rust.

/** Normalised command error (`CoreError`). */
export interface CoreErrorShape {
  code: string;
  message: string;
  field?: string;
  detail?: unknown;
}

export interface SettingsWarning {
  code: string;
  message: string;
}

export interface AppInfo {
  /** FR-UPD-01: the build's version (`0.1.N` from CI, `0.1.0` locally). */
  version: string;
  /** FR-UPD-01: the build's short commit; null in a local build. */
  commit?: string | null;
  /** FR-UPD-02: this build checks for updates (release builds on macOS only). */
  updates?: boolean;
  provider_mode: 'fake' | 'scenario';
  data_dir: string;
  library_overridden: boolean;
  warnings: SettingsWarning[];
}

export interface RootStatus {
  path: string;
  available: boolean;
}

export interface LibraryConfig {
  roots: RootStatus[];
  overridden: boolean;
  configured: boolean;
}

/** A library section (#44): the rail entry and its folder (`Maps/`, `Tokens/`, `Items/`). */
export type Section = 'maps' | 'tokens' | 'items';

/** `project.json` `kind`, from the section (FR-PRJ-46). */
export type ProjectKind = 'map' | 'token' | 'item';

export type SkipReason =
  | 'unsupported'
  | 'animated'
  | 'too_large'
  | 'corrupt'
  | 'not_found'
  | 'io'
  | 'not_available_offline';

/** One source of `project_create` (FR-PRJ-03..08). `path` is the project folder. */
export type CreateItem =
  | { status: 'created'; source: string; path: string }
  | { status: 'already_in_library'; source: string; path: string }
  | { status: 'skipped'; source: string; reason: SkipReason };

/** `no_image`: made by Generate new, no pick yet; the card shows a placeholder (FR-GEN-03). */
export type CardBadge =
  'read_only' | 'conflict' | 'unreadable' | 'not_available_offline' | 'no_image';

/** A home-grid card (FR-PRJ-49), read from `project.json` and `.pforge/thumb.jpg` only. */
export interface ProjectCard {
  /** `project_id`; the folder path when `project.json` is unreadable. */
  id: string;
  /** The project folder (absolute), the argument of `project_open` / `project_rename`. */
  path: string;
  name: string;
  kind: ProjectKind;
  /** Jobs with an iteration number (manifest `jobs[].iteration`). */
  iterations: number;
  /** `commit.at`, ISO time; null when `project.json` is unreadable (R45). */
  last_edited: string | null;
  /** Thumbnail URL on the `pf-tiles` scheme (EDT `library` key space, OQ-PRJ-16), or null. */
  thumb_url: string | null;
  badges: CardBadge[];
}

/** Project folders `project_folder_list` / `project_folder_add` take (FR-PRJ-47). */
export type ProjectFolder = 'working' | 'references' | 'structure' | 'parts' | 'exports';

/** A file in a project folder (FR-PRJ-48). `image` = a supported image (it gets a thumbnail). */
export interface FolderFile {
  name: string;
  bytes: number;
  mtime: string;
  image: boolean;
  /** Thumbnail URL on the `pf-tiles` scheme for images, or null (hydrated only on view). */
  thumb_url?:
    | string
    | null; /** Images: `cloud_only` (not hydrated) or `corrupt` (won't decode); absent = ok. GEN's sketch
   *  block badges them (FR-GEN-14). */
  state?: 'ok' | 'cloud_only' | 'corrupt';
}

export interface TrashItem {
  id: string;
  /** Project-relative path the item came from (the first of `files`). */
  path: string;
  kind: string;
  bytes: number;
  trashed_at: string;
  /** Every project path in the item (core, PRJ slice 5). */
  files?: string[];
  /** `trashed_at` + 30 days (FR-PRJ-32). */
  purge_at?: string;
  reason?: string;
  /** Restore is offered only when true: `candidates`, `job_inputs`, `conflict_copy` (R51), but
   *  never a `project.json` conflict copy (R57). */
  restorable: boolean;
}

export type DiskCategory =
  | 'original'
  | 'layers'
  | 'masks'
  | 'job_inputs'
  | 'results'
  | 'trash'
  | 'user_folders'
  | 'exports'
  | 'other';

/** `project_disk_usage` (FR-PRJ-33): bytes per category, from file metadata only. */
export interface DiskUsage {
  bytes: Record<DiskCategory, number>;
  trash_count: number;
  /** When the oldest trash item is purged (30 days, FR-PRJ-32), or null with an empty trash. */
  next_purge: string | null;
  /** Sum of `bytes` (core). */
  total?: number;
}

export interface Layer {
  id: string;
  /** `base`: a picked generate candidate as the bottom image (FR-GEN-27); drawn like the original. */
  kind: 'original' | 'patch' | 'base';
  file: string | null;
  cx: number;
  cy: number;
  scale: number;
  rotation: number;
  opacity: number;
  visible: boolean;
}

export interface Draft {
  final_prompt: string;
  model_id: string | null;
  controls: Record<string, unknown>;
  seed: number | null;
  region: unknown;
  mask_id: string | null;
  /** REF's selection (schema §4.5, #51); null = REF's defaults (FR-REF-17). */
  references?: DraftReferences | null;
  /** #55: append the blend instruction at submit; absent/null = on (the default). */
  blend_instruction?: boolean | null;
  /** GEN's New image tab (FR-GEN-19, schema §4.5 `draft.generate`); absent = defaults. */
  generate?: GenDraft | null;
  /** PRM's helper ticks (FR-PRM-05); absent/null = the defaults. */
  prompt_helpers?: string[] | null;
  updated_at: string;
}

export type RevisionReason = 'create' | 'accept' | 'save' | 'restore' | 'retune' | 'conflict';

export interface RevisionEntry {
  id: string;
  seq: number;
  created_at: string;
  reason: RevisionReason;
  label?: string;
}

/** `base_changed`: a picked base image's file no longer matches its hash (R84, as FR-PRJ-15). */
export type ReadOnlyReason =
  'newer_version' | 'original_changed' | 'original_missing' | 'base_changed';

/** `project_resolve_conflict` `keep` (FR-PRJ-36). */
export type ConflictKeep = 'this' | 'other';

/** One version in the conflict view (FR-PRJ-36). */
export interface ConflictSide {
  side: ConflictKeep;
  /** `project.json`, the conflict copy's name, or null for this machine's state in memory. */
  file: string | null;
  readable: boolean;
  committed_at: string | null;
  seq: number | null;
  machine: 'this' | 'other';
  layers: Layer[];
  newest_revision: RevisionEntry | null;
  /** Files that version needs but haven't synced yet ("Still syncing"). */
  missing_files: string[];
  can_keep: boolean;
}

/** `project_conflict_get`. */
export interface ConflictView {
  /** `copy`: a `project.json` conflict copy; `seq`: changed on disk while open. */
  source: 'copy' | 'seq';
  this: ConflictSide;
  other: ConflictSide;
}

/** `project_open` warning codes (asset-project §9): read-only reasons, `conflict`, `recovered`,
 *  `resumable`, `lost`, `original_missing` (Relink). */

export interface ProjectWarning {
  code: string;
  message: string;
}

export interface ProjectSnapshot {
  project_id: string;
  kind: ProjectKind;
  /** The project folder name (FR-PRJ-44). */
  name: string;
  /** The original (or, after a pick, the base image), `<project_dir>/working/<file>`; null for a
   *  project made by Generate new that has no image yet (FR-GEN-02/03, `original: null`). */
  image_path: string | null;
  /** The project folder (absolute). */
  project_dir: string;
  /** `layers[0].id`: the original's stable image id (#48 (3)) or the base image's layer id
   *  (FR-GEN-33); EDT opens tiles with it. Null with no image. */
  original_image_id?: string | null;
  /** False for a project made by Generate new until its first pick (FR-GEN-03). */
  has_image?: boolean;
  saved: boolean;
  read_only: ReadOnlyReason | null;
  warnings: ProjectWarning[];
  /** `layers[0]`'s size; 0 × 0 with no image. */
  width: number;
  height: number;
  /** `layers[0]`'s format; null with no image. */
  format: 'png' | 'jpeg' | 'webp' | null;
  layers: Layer[];
  draft: Draft | null;
  revisions: RevisionEntry[];
  head_revision: string | null;
  commit_seq: number;
  /** `commit.at` of the loaded manifest (the status bar's "Saved · time"). */
  committed_at?: string;
}

export interface DraftInput {
  final_prompt?: string;
  model_id?: string | null;
  controls?: Record<string, unknown>;
  seed?: number | null;
  region?: unknown;
  mask_id?: string | null;
  /** REF's selection (FR-REF-20, FR-PRJ-54). Sent only once the user changed it. */
  references?: DraftReferences | null;
  /** #55: append the blend instruction at submit; absent/null = on (the default). */
  blend_instruction?: boolean | null;
  /** GEN's New image draft (FR-GEN-19); absent = keep the stored one. */
  generate?: GenDraft | null;
  /** PRM's helper ticks (FR-PRM-05); absent/null = the defaults. */
  prompt_helpers?: string[] | null;
}

export interface ImageOpen {
  key: string;
  url: string;
  width: number;
  height: number;
}

export type ProviderMode = 'fake' | 'scenario';

export type Connectivity = 'unknown' | 'ok' | 'offline' | 'auth_error';

export interface ProviderStatus {
  mode: ProviderMode;
  configured: boolean;
  /** Last 4 characters of the stored key id; the secret is never returned (FR-PRV-07). */
  key_suffix?: string;
  connectivity: Connectivity;
  store_unavailable: boolean;
}

export interface ProviderSettings {
  team_id: string | null;
  project_id: string | null;
}

export type Operation =
  'generate' | 'edit_masked' | 'extend' | 'upscale' | 'remove_background' | 'tile';

export interface ModelSummary {
  id: string;
  name: string;
  operations: Operation[];
}

export type Balance =
  | { kind: 'known'; remaining: number; unit: string; period_end: string | null }
  | { kind: 'unknown' };

/** Generic model capabilities (provider spec Appendix C). */
export interface Capabilities {
  model_id: string;
  operations: Operation[];
  controls: {
    name: string;
    type: 'int' | 'float' | 'enum' | 'bool' | 'string' | 'seed' | 'image' | 'mask';
    /** `background` (GEN, OQ-GEN-07) renders as an ordinary control. The inputs behind
     *  `output_size` are never listed as controls (FR-GEN-11, R76). */
    role:
      | 'source'
      | 'mask'
      | 'prompt'
      | 'candidate_count'
      | 'seed'
      | 'reference'
      | 'background'
      | 'other';
    min: number | null;
    max: number | null;
    step: number | null;
    allowed: unknown[];
    default: unknown;
    required: boolean;
    cost_affecting: boolean;
  }[];
  rules: {
    if: { control: string; op: 'eq' | 'in'; value: unknown };
    then: { control: string; required?: boolean; allowed?: unknown[]; hidden?: boolean };
  }[];
  mask: {
    convention: 'white_edit' | 'black_edit' | 'alpha_transparent_edit';
    soft: { rule: 'pass_through' } | { rule: 'threshold'; level: number };
  } | null;
  input_px: { min: number; max: number; multiple_of: number };
  max_bytes: number;
  seed: boolean;
  prompt_required: boolean;
  slots: CapabilitySlot[];
  warnings: string[];
  /** `generate` only (PRV amendment, #60): how the output size is set. */
  output_size?: OutputSize | null;
  /** `generate` only: the slot a structural sketch is sent in (first), or null (OQ-GEN-05). */
  structure?: { slot: string } | null;
}

/** A generate model's output size (FR-GEN-08/09): exact width × height, or a ratio list.
 *  `min_pixels`: the smallest width × height the model takes (Seedream); absent = none. */
export type OutputSize =
  | { mode: 'wh'; min: number; max: number; step: number; min_pixels?: number | null }
  | { mode: 'aspect'; allowed: string[] };

/** A reference image input of a model (FR-PRV-31, R49). `min` is 1 for a required input;
 *  `array` = the input takes a list (`file_array`) rather than one file. */
export interface CapabilitySlot {
  name: string;
  role: RefRole | null;
  min: number;
  max: number;
  cost_affecting: boolean;
  array: boolean;
}

/** One pyramid level (EDT Appendix B). `scale` = 1 / 2^level. */
export interface TilesLevel {
  level: number;
  scale: number;
  cols: number;
  rows: number;
  ext: 'jpg' | 'webp';
  complete: boolean;
}

/** `edt_tiles_open` result. Tiles are at `${base_url}/<level>/<col>_<row>.<ext>`. */
export interface TilesDescriptor {
  key: string;
  base_url: string;
  width: number;
  height: number;
  tile_size: number;
  levels: TilesLevel[];
}

/** EXP grid input (manifest-schema §4.10, FR-EXP-06): px per square or cells. */
export interface ExportGrid {
  mode: 'px' | 'cells';
  source_px_per_square?: number | null;
  cols?: number | null;
  rows?: number | null;
}

export type ExportFormat = 'png' | 'jpeg' | 'webp';

/** A token's squares a side (FR-PRE-19). */
export type CreatureSize = 0.5 | 1 | 2 | 3 | 4;

/** The export settings the owner edits (EXP §9 `export_set_settings` input). */
export interface ExportSettingsInput {
  grid: ExportGrid;
  /** Tokens only: while set, it counts instead of the grid (FR-EXP-06). Null = none. Left out =
   *  the project's current value (R170). */
  creature_size?: CreatureSize | null;
  target_px_per_square: number | null;
  format: ExportFormat;
  /** Keep the base image's transparency (FR-EXP-37). Left out = the project's current value; never
   *  set = on. */
  keep_alpha?: boolean;
}

/** `export_get_settings` / `export_set_settings` result: the settings plus the derived source
 *  px per square. EDT reads the two px-per-square values (FR-EXP-26, FR-EDT-04). */
export interface ExportSettings extends Partial<ExportSettingsInput> {
  source_px_per_square: number | null;
  target_px_per_square: number | null;
}

/** `invalid_settings` limit (`detail.limit`): the bound the field broke. */
export type ExportLimit =
  { min: number } | { max: number } | { requires: string } | { one_of: number[] };

/** `export_plan` result (FR-EXP-24). `path` is relative to the project folder. */
export interface ExportPlan {
  width: number;
  height: number;
  scale: number;
  formats: { format: ExportFormat; available: boolean; reason: string | null }[];
  path: string;
  exists: { bytes: number; mtime: string } | null;
  est_peak_mib: number;
  /** Whether the base image has transparent pixels; null until it is decoded (FR-EXP-39). */
  transparent: boolean | null;
  warnings: { code: string; message: string }[];
}

export type ExportPhase = 'compose' | 'resize' | 'encode' | 'write';

/** Integer image-px rectangle. */
export interface RectPx {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** `rgn_region_fit` result (RGN §9). */
export interface RegionFit {
  inner: RectPx;
  outer: RectPx;
  margin: number;
  sent_w: number;
  sent_h: number;
  scale: number;
}

/** One control as the Generate panel renders it (`rgn_controls_evaluate`, FR-RGN-33). */
export interface ControlState {
  name: string;
  type: Capabilities['controls'][number]['type'];
  role: Capabilities['controls'][number]['role'];
  min: number | null;
  max: number | null;
  step: number | null;
  default: unknown;
  cost_affecting: boolean;
  /** False when a rule hides it: neither shown nor sent. */
  visible: boolean;
  /** Effective allowed values (empty = any value in range). */
  allowed: unknown[];
  required: boolean;
  /** The value to show: the user's, or the default after a reset; null = unset. */
  value: unknown;
  /** The user's value was rejected and reset; show a notice. */
  reset: boolean;
  error?: { control: string; code: string; message: string };
}

/** `rgn_controls_evaluate` result. Image inputs (source, mask, reference) are never listed. */
export interface ControlsEvaluation {
  model_id: string;
  controls: ControlState[];
  /** Required controls without a value: submit is disabled, naming them. */
  required_missing: string[];
  /** Given names this model has no control for (dropped with a notice, FR-RGN-11). */
  unknown: string[];
  warnings: string[];
  prompt_required: boolean;
  seed: boolean;
}

/** The job draft estimate and submit act on (RGN §9). */
export interface JobDraft {
  region: { inner: RectPx; margin?: number };
  mask_id: string;
  model_id: string;
  final_prompt: string;
  /** Control name → value, as the user set them (FR-RGN-34). */
  controls: Record<string, unknown>;
  /** Pinned seed, or null = random. */
  seed: number | null;
  /** REF's selection (FR-RGN-41, schema §4.5); null/absent = REF's defaults (FR-REF-17). */
  references?: DraftReferences | null;
  /** #55: append the blend instruction at submit; absent = on (the default). */
  blend_instruction?: boolean;
  /** PRM's helper ticks (FR-PRM-05); absent/null = the defaults. */
  prompt_helpers?: string[] | null;
}

/** `rgn_job_retry_draft` (FR-RGN-21, FR-PRM-10): the job's draft, its helper ids as the ticks,
 *  and the prompt block's badges (absent = nothing changed or missing). */
export interface RgnRetryDraft extends JobDraft {
  prompt_retry?: PromptRetryBadges;
}

/** `rgn_blend_instruction_get` / `_set` result (#55). */
export interface BlendInstruction {
  /** The text in use (the setting, or the default). */
  text: string;
  default_text: string;
  is_default: boolean;
  /** What the open project appends (text + kind sentence); null without one. */
  for_project: string | null;
}

export type SpendNeed = 'threshold' | 'unknown_cost' | 'set_cap';

/** `rgn_job_estimate` result (FR-RGN-12..16). */
export interface JobEstimate {
  estimate_id: string;
  cost: { amount: number | 'unknown'; unit: string };
  fit: RegionFit;
  candidate_count: number;
  spend: number;
  cap: number | null;
  threshold: number | null;
  needs: SpendNeed[];
  /** spend + estimate > cap: submit fails with `over_spend_cap` until the cap is raised. */
  over_cap: boolean;
  /** References that will be sent, after dedupe (confirm text, FR-RGN-45). */
  references: number;
  /** REF's prepare notices (`duplicate`: identical bytes sent once, FR-REF-21). */
  reference_notices: RefNotice[];
}

/** `rgn_spend_get` / `rgn_spend_set` result. */
export interface Spend {
  spend: number;
  cap: number | null;
  threshold: number | null;
}

/** `edt_mask_submit` result (FR-EDT-18). */
export interface MaskRef {
  mask_id: string;
  rect: RectPx;
}

/** `edt_mask_read` result: rect + the raw w·h bytes as base64 (FR-EDT-18). */
export interface MaskRead {
  mask_id: string;
  rect: RectPx;
  data_b64: string;
}

/** A decoded `edt_mask_read` (what `api.mask.read` returns). */
export interface MaskBytes {
  rect: RectPx;
  bytes: Uint8Array;
}

// ── Region edit (RGN §9) ──────────────────────────────────────────────────────────────────────

/** PRV's generic cost (`Cost`): provider units, or "unknown". */
export interface CostValue {
  amount: number | 'unknown';
  unit: string;
}

export type JobState =
  | 'requested'
  | 'submitted'
  | 'queued'
  | 'running'
  | 'succeeded'
  | 'fetched'
  | 'closed'
  | 'failed'
  | 'canceled'
  | 'unknown'
  | 'lost';

/** `rgn_iterations_list` row (FR-RGN-40). The active job before it has candidates has
 *  `n`, `dir` and `slug` null. */
export interface RgnIteration {
  job_id: string;
  n: number | null;
  dir: string | null;
  slug: string | null;
  state: JobState;
  kept: number;
  returned: number;
  /** #61: candidates Discard all would bin (not accepted, not in the trash). */
  discardable?: number;
  cost: CostValue | null;
  accepted_in_stack: boolean;
  /** `references[]` count for the chip (FR-RGN-45). */
  references: number;
  /** FR-GEN-25 (RGN-40 amended): `generate` rows get the `new image` badge; absent = edit. */
  operation?: Operation;
  /** A generate job's sent size (FR-GEN-22 `output`). */
  output?: GenOutput | null;
  /** The chip tooltip: each file sent, its pack (null = the project) and role (FR-RGN-45). */
  reference_files: { file: string; pack_name: string | null; role: RefRole | null }[];
  /** R108: the provider handle is saved (a `lost` job may still finish at the provider). */
  handle_kept?: boolean;
  /** The job's normalised error, `null` when none (the strip's hint after a reopen, R108). */
  error?: { code: string; hint?: string; message?: string } | null;
  /** FR-RGN-52: `agent` for a job an agent submitted (the chip's badge). */
  origin?: JobOrigin | null;
  /** FR-RGN-53: an agent job's request as sent; null on owner jobs. */
  request?: AgentRequest | null;
}

export interface RgnBlend {
  feather_px: number;
  colour_match: boolean;
}

/** `rgn_candidate_preview` (R16). `url` is the transient key's URL: the UI never builds hosts
 *  (EDT Appendix A). */
export interface RgnPreview {
  key: string;
  url: string;
  rect: RectPx;
  /** `colour_match_skipped`: under 1 % of the outer rect is unmasked (FR-RGN-26). */
  notices?: string[];
}

/** A manifest candidate (schema §4.7) as `project_get` returns it. */
export interface CandidateRecord {
  id: string;
  job_id: string;
  index: number;
  file: string;
  status: 'new' | 'accepted' | 'dismissed' | 'discarded' | 'trashed' | 'invalid';
  starred: boolean;
  trash_id: string | null;
  /** Set when the 30-day purge deleted the file (BL-23); `trash_id` then names the purged item. */
  purged_at?: string;
  width?: number;
  height?: number;
  /** Aspect differs from the sent one by > 1 % (FR-RGN-24). */
  aspect_warning?: boolean;
}

/** Core command name → [input, output]. Append new commands. */
export interface Commands {
  app_info: [Record<string, never>, AppInfo];
  library_get_config: [Record<string, never>, LibraryConfig];
  library_set_roots: [{ roots: string[] }, LibraryConfig];
  project_open: [{ path: string }, ProjectSnapshot];
  /** `force`: close although a save is still pending (FR-PRJ-21, `unsaved` otherwise). */
  project_close: [{ force?: boolean }, Record<string, never>];
  project_get: [{ project_id?: string }, ProjectSnapshot | null];
  /** `project_id`: another project open by then → `unknown_id`, nothing written (FR-PRJ-19). */
  project_put_draft: [{ draft: DraftInput; project_id?: string }, { seq: number }];
  project_save_revision: [{ label?: string }, RevisionEntry];
  project_list_revisions: [{ project_id?: string }, RevisionEntry[]];
  edt_image_open: [{ project_id: string; image_id: string; max_side?: number }, ImageOpen];
  provider_status: [Record<string, never>, ProviderStatus];
  edt_tiles_open: [{ project_id: string; image_id: string; rebuild?: boolean }, TilesDescriptor];
  export_get_settings: [Record<string, never>, ExportSettings];
  rgn_region_fit: [
    { project_id: string; inner: RectPx; margin?: number; model_id?: string | null },
    RegionFit,
  ];
  edt_mask_read: [{ project_id: string; mask_id: string }, MaskRead];
  edt_mask_submit: [{ project_id: string; rect: RectPx; data_b64: string }, MaskRef];
  project_restore_revision: [{ rev_id: string }, RevisionEntry];
  provider_credentials_set: [{ key: string; secret: string }, Record<string, never>];
  provider_credentials_clear: [Record<string, never>, Record<string, never>];
  provider_test_connection: [Record<string, never>, Record<string, never>];
  provider_settings_get: [Record<string, never>, ProviderSettings];
  provider_settings_set: [
    { team_id?: string | null; project_id?: string | null },
    ProviderSettings,
  ];
  provider_list_models: [{ operation: Operation }, { models: ModelSummary[]; stale: boolean }];
  /** `operation` absent = `edit_masked` (GEN: `generate`, PRV amendment #60). */
  provider_get_capabilities: [{ model_id: string; operation?: Operation }, Capabilities];
  provider_balance: [Record<string, never>, Balance];
  provider_fake_set_case: [{ case: string }, Record<string, never>];
  rgn_controls_evaluate: [
    { model_id: string; values: Record<string, unknown> },
    ControlsEvaluation,
  ];
  rgn_job_estimate: [{ project_id?: string; draft: JobDraft }, JobEstimate];
  rgn_spend_get: [Record<string, never>, Spend];
  /** A missing field keeps its value; null clears it. */
  rgn_spend_set: [{ cap?: number | null; threshold?: number | null }, Spend];
  rgn_job_submit: [
    { draft: JobDraft; estimate_id: string; confirmations: SpendNeed[] },
    { job_id: string },
  ];
  rgn_job_cancel: [
    { job_id: string; project_id?: string; origin?: JobOrigin },
    { result: 'canceled' | 'not_cancellable' },
  ];
  rgn_job_retry_draft: [{ job_id: string }, RgnRetryDraft];
  rgn_blend_instruction_get: [Record<string, never>, BlendInstruction];
  /** null resets to the default. */
  rgn_blend_instruction_set: [{ text: string | null }, BlendInstruction];
  rgn_job_dismiss: [{ job_id: string }, { trashed: number }];
  /** R102: fetch a succeeded job's results again (never resubmits). */
  rgn_job_fetch_again: [{ job_id: string }, { job_id: string }];
  rgn_candidate_preview: [{ job_id: string; candidate_id: string; blend: RgnBlend }, RgnPreview];
  rgn_candidate_accept: [
    { job_id: string; candidate_id: string; blend: RgnBlend },
    { layer_id: string; revision_id: string },
  ];
  rgn_candidate_star: [
    { job_id: string; candidate_id: string; starred: boolean },
    Record<string, never>,
  ];
  rgn_candidate_discard: [{ job_id: string; candidate_id: string }, Record<string, never>];
  rgn_patch_retune: [
    { layer_id: string; blend: RgnBlend },
    { layer_id: string; revision_id: string },
  ];
  rgn_iterations_list: [{ project_id?: string }, RgnIteration[]];
  export_set_settings: [{ settings: ExportSettingsInput }, ExportSettings];
  export_plan: [{ settings: ExportSettingsInput }, ExportPlan];
  /** `format_override`: Export as from the canvas menu, a one-off format (FR-EXP-30); `dest`: Save
   *  as, an absolute path whose extension picks the format (FR-EXP-31). */
  export_start: [
    {
      settings: ExportSettingsInput;
      replace: boolean;
      format_override?: ExportFormat;
      dest?: string;
    },
    { export_id: string },
  ];
  export_cancel: [{ export_id: string }, Record<string, never>];
  project_prefetch_original: [Record<string, never>, { ready?: boolean } | null];
  // asset-project §9 (#44)
  library_list_projects: [{ section: Section }, ProjectCard[]];
  project_create: [{ section: Section; paths: string[] }, { items: CreateItem[] }];
  project_create_cancel: [Record<string, never>, Record<string, never>];
  project_create_from_clipboard: [{ section: Section; data_b64: string }, { path: string }];
  /** A closed project (FR-PRJ-45) or the open one (FR-PRJ-56: the UI then reads `project_get`). */
  project_rename: [{ path: string; name: string }, { path: string }];
  /** FR-PRJ-57: the folder moves to the library trash; the open project is closed first. */
  project_delete: [{ path: string }, { item_id: string }];
  /** FR-PRJ-58: Recently deleted of one section, newest first, and Restore. */
  library_trash_list: [{ section: Section }, LibraryTrashItem[]];
  library_trash_restore: [{ id: string }, { path: string }];
  project_folder_list: [{ folder: ProjectFolder }, FolderFile[]];
  /** FR-PRJ-71: `canceled` when the project was closed meanwhile (the files that landed stay). */
  project_folder_add: [
    { project_id?: string; folder: ProjectFolder; paths: string[] },
    FolderFile[],
  ];
  /** FR-PRJ-55 (#61): one image dropped on Working becomes the base image (one `accept`
   *  revision, like a pick); `file` = `working/<file name>`; `parent_revision` = the head it
   *  replaced (FR-PRJ-72). */
  project_base_from_file: [
    { path: string },
    {
      layer_id: string;
      revision_id: string;
      file: string;
      patches_dropped: number;
      parent_revision: string;
    },
  ];
  project_trash_list: [Record<string, never>, TrashItem[]];
  project_trash_restore: [{ item_id: string }, Record<string, never>];
  project_disk_usage: [Record<string, never>, DiskUsage];
  project_relink_original: [{ path: string }, Record<string, never>];
  // reference-packs §9 (#51, #54)
  ref_list_packs: [Record<string, never>, PackCard[]];
  ref_pack_get: [{ pack_id: string }, Pack];
  ref_pack_create: [
    { name: string; paths?: string[]; suffix_if_taken?: boolean },
    { pack: Pack; items: PackAddItem[] },
  ];
  ref_pack_rename: [{ pack_id: string; name: string }, Pack];
  ref_pack_update: [
    { pack_id: string; notes?: string; roles?: Record<string, RefRole | null> },
    Pack,
  ];
  ref_pack_add_images: [{ pack_id: string; paths: string[] }, { items: PackAddItem[]; pack: Pack }];
  ref_pack_remove_images: [{ pack_id: string; files: string[] }, { item_id: string }];
  ref_pack_delete: [{ pack_id: string }, { item_id: string }];
  ref_trash_list: [Record<string, never>, RefTrashItem[]];
  ref_trash_restore: [{ id: string }, { path: string }];
  /** GEN (FR-GEN-13): `operation: generate` resolves against the generate slots; `structure` =
   *  the chosen sketch, whose slot's `max` is reduced by 1. */
  ref_resolve: [
    {
      model_id: string;
      references: DraftReferences | null;
      operation?: Operation;
      structure?: string | null;
    },
    RefResolved,
  ];
  project_conflict_get: [Record<string, never>, ConflictView];
  project_resolve_conflict: [{ keep: ConflictKeep }, RevisionEntry];
  /** #56: "Discard the rest": every candidate of the job but the accepted and starred ones. */
  rgn_job_discard_rest: [{ job_id: string }, { trashed: number }];
  /** #61: Discard all of a result set (never the accepted one); `undo_id` null = nothing done. */
  rgn_iteration_discard_all: [{ job_id: string }, { trashed: number; undo_id: string | null }];
  /** #61: the toast's Undo: every candidate back as it was, star included. */
  rgn_iteration_discard_all_undo: [{ undo_id: string }, { restored: number }];
  // new-asset-generation §9 (GEN, #59, #60)
  gen_project_create: [{ section: Section; name: string }, { path: string }];
  gen_size_fit: [{ model_id: string; kind: ProjectKind; size: GenSize }, GenSizeFit];
  gen_controls_evaluate: [
    { model_id: string; values: Record<string, unknown> },
    ControlsEvaluation,
  ];
  gen_job_estimate: [{ draft: GenJobDraft }, GenEstimate];
  gen_job_submit: [
    { draft: GenJobDraft; estimate_id: string; confirmations: SpendNeed[] },
    { job_id: string },
  ];
  gen_job_retry_draft: [{ job_id: string }, GenRetryDraft];
  gen_candidate_preview: [
    { job_id: string; candidate_id: string },
    { key: string; url: string; rect: RectPx; same_size: boolean },
  ];
  /** FR-GEN-27/28: `file` = `working/NNN <slug> NN.<ext>`; `patches_dropped` = patch layers of
   *  the previous stack kept in history only. */
  gen_candidate_pick: [
    {
      job_id: string;
      candidate_id: string;
      project_id?: string;
      origin?: JobOrigin;
      drop_patches?: boolean;
    },
    { layer_id: string; revision_id: string; file?: string; patches_dropped?: number },
  ];
  prm_helpers_list: [{ kind?: ProjectKind }, PromptHelper[]];
  prm_helpers_save: [{ helpers: PromptHelperInput[] }, PromptHelper[]];
  prm_helpers_reset: [{ id: string } | { all: true }, PromptHelper[]];
  prm_compose_preview: [ComposePreviewInput, ComposePreview];
  // token-item-presets §9 (PRE, #79)
  /** Built-ins first (Appendix A's order), then the user's by name. */
  pre_list: [{ kind?: ProjectKind }, PresetList];
  /** No `id` = a new preset; an `id` = update or rename. */
  pre_save: [{ id?: string; kind: PresetKind; name: string; values: PresetValues }, Preset];
  pre_delete: [{ id: string }, Record<string, never>];
  /** `null` = "No preset". Emits nothing. */
  pre_set_last: [{ kind: PresetKind; preset_id: string | null }, Record<string, never>];
  /** Writes nothing (FR-PRE-06). */
  pre_resolve: [{ preset_id: string; model_id: string; project_id?: string }, PresetResolved];
  /** PRM slice 5 (§9): the prompt chat core. `refresh` re-detects (panel open, focus, Recheck);
   *  `cached` starts nothing (the dock's state at startup, #61). */
  prm_chat_status: [{ refresh?: boolean; cached?: boolean }, ChatStatus];
  prm_chat_consent: [{ accept: boolean }, ChatStatus];
  /** Settings → Prompt chat (on/off, the Claude Code path) and the dock's state (#61). `null`
   *  clears the path. */
  prm_chat_settings_put: [
    { enabled?: boolean; claude_path?: string | null; dock?: Partial<ChatDock> },
    ChatStatus,
  ];
  prm_chat_logout: [Record<string, never>, ChatStatus];
  /** Ends the backend session (FR-PRM-35): the next turn starts a fresh one. */
  prm_chat_session_end: [Record<string, never>, Record<string, never>];
  prm_context_publish: [
    { project_id: string; host: ChatHostId; input: unknown },
    Record<string, never>,
  ];
  prm_context_clear: [{ project_id: string; host: ChatHostId }, Record<string, never>];
  prm_chat_thread_get: [{ project_id: string }, ChatThreadView];
  /** #61 (FR-PRM-46): New chat; `null` when the shown thread has no turns (nothing changed). */
  prm_chat_thread_new: [{ project_id: string }, { thread_id: string | null }];
  prm_chat_send: [{ project_id: string; text: string; include_images?: boolean }, ChatSendResult];
  prm_chat_cancel: [{ turn_id: string }, Record<string, never>];
  prm_chat_insert: [
    { project_id: string; proposal_id: string },
    { proposal_id: string; host: ChatHostId; inserted_at: string },
  ];
  prm_chat_fake_set_case: [{ case: string }, Record<string, never>];
  prm_chat_preview: [{ project_id: string; include_images?: boolean }, ChatPreview];
  /** #77 (FR-PRM-57–59): chat history, the read-only view and Continue. */
  prm_chat_threads_list: [{ project_id: string }, ChatThreadEntry[]];
  prm_chat_thread_read: [{ project_id: string; thread_id: string }, ChatThread];
  prm_chat_thread_continue: [{ project_id: string; thread_id: string }, { thread_id: string }];
  /** Tauri layer (FR-PRM-45): a console running `claude auth login` for the chat's folder. */
  prm_chat_login: [Record<string, never>, null];
  /** #77 (FR-PRM-52): the project brief. */
  prm_brief_get: [{ project_id: string }, ChatBrief];
  /** FR-PRM-52/53: Save (and Undo, a put of `previous_text`); 0–4000 chars. */
  prm_brief_put: [{ project_id: string; text: string }, ChatBrief];
  /** FR-PRM-55: Save to brief on a brief proposal. */
  prm_chat_brief_accept: [{ project_id: string; proposal_id: string }, ChatBrief];
  /** FR-EXP-32 (#63): one image file to the project's `exports/` (`dest: 'exports'`) or a Save as
   *  path (its extension picks the format; `format` may be left out). */
  export_file: [
    { source: string; format?: ExportFormat; dest: string; replace?: boolean },
    { export_id: string },
  ];
  /** #63: where the save dialog opens: the last Save as folder, else the project's `exports/`,
   *  with the default name (FR-EXP-14 on the canvas, FR-EXP-32 for a file). */
  export_save_default: [{ source?: string; format?: ExportFormat }, { path: string }];
  /** FR-PRJ-59: Explorer at a path inside the library, a file shown selected. */
  reveal_in_explorer: [{ path: string }, Record<string, never>];
  /** FR-RGN-48: the MCP endpoint's request (it waits up to 120 s); the window never calls it. */
  rgn_confirm_request: [
    { estimate_id: string; kind: 'rgn' | 'gen' },
    { outcome: AgentConfirmOutcome; request_id: string | null },
  ];
  /** FR-RGN-48: the Agent job dialog's Approve or Decline. */
  rgn_confirm_answer: [
    { request_id: string; outcome: 'approved' | 'declined' },
    Record<string, never>,
  ];
  /** FR-PRJ-62: the MCP endpoint's request (it waits up to 30 s); the window never calls it. */
  project_show_request: [
    { path: string },
    (
      | { outcome: 'opened'; project: { project_id: string; name: string; path: string } }
      | { outcome: 'refused'; reason: 'owner_cancelled' | 'unsaved' | 'timeout' }
    ),
  ];
  /** FR-PRJ-62: the window's answer to `project:show-requested`. */
  project_show_answer: [ShowAnswer, Record<string, never>];
  /** FR-MCP-30: the agent's image view (MCP endpoint only). */
  mcp_image_get: [
    { project_id: string; source: unknown; max_px?: number },
    { jpeg_b64: string; width: number; height: number; scale: number; path: string },
  ];
  /** MCP §9 (slice 1): Agent connections in Settings. */
  mcp_settings_get: [Record<string, never>, McpSettings];
  mcp_settings_set: [{ enabled: boolean }, McpSettings];
  /** FR-UPD-29: an error the UI met, for the log. `logged` is false past the session's cap. */
  diag_ui_error: [UiError, { logged: boolean }];
  /** FR-UPD-30: the text Copy diagnostics puts on the clipboard. */
  diag_report: [Record<string, never>, { text: string }];
  /** FR-UPD-31: opens the log folder, and nothing else. */
  diag_open_logs: [Record<string, never>, Record<string, never>];
}

/** `diag_ui_error`'s input (FR-UPD-29). The core cuts long text. */
export interface UiError {
  kind: 'error' | 'unhandled_rejection' | 'react';
  message: string;
  stack?: string;
  component_stack?: string;
}

export type CommandName = keyof Commands;

/** `app_update_check` (FR-UPD-04). */
export type UpdateCheck =
  | { status: 'up_to_date'; current: string }
  | { status: 'available'; current: string; version: string; notes: string | null };

/** FR-UPD-06 error codes of the two update commands. */
export type UpdateErrorCode =
  | 'disabled'
  | 'offline'
  | 'no_release'
  | 'bad_release'
  | 'bad_signature'
  | 'not_available'
  | 'install_failed';

/** Core events (name → payload). Append new events. */
export interface Events {
  /** R101: the window X or an app quit; the UI closes the project through its guards first. */
  'app:close-requested': null;
  /** FR-UPD-07: the update download (at most every 100 ms). */
  'app:update-progress': { downloaded: number; total: number | null };
  /** FR-PRJ-60: the core always sends `head_revision`; the window reloads its snapshot when it
   *  isn't the one it holds (MCP slice 5). Optional here only for older test emitters. */
  'project:committed': { seq: number; head_revision?: string };
  'import:done': { total: number };
  'edt:tiles-progress': { key: string; level: number };
  'edt:tiles-ready': { key: string };
  'edt:tiles-failed': { key: string; error: CoreErrorShape | string };
  'export:settings-changed': { source: number | null; target: number | null };
  'provider:status-changed': { connectivity: Connectivity };
  'rgn:job-state': {
    job_id: string;
    state: JobState;
    progress: number | null;
    cost: CostValue | null;
    error?: { code: string; hint?: string; message?: string } | null;
    /** FR-PRV-19 `long_running` (from 180 s). */
    long_running?: boolean;
  };
  'rgn:candidate-ready': { job_id: string; candidate_id: string; status: 'ready' | 'invalid' };
  'rgn:spend': { spend: number; cap: number | null };
  'rgn:blend-instruction': BlendInstruction;
  'project:original-ready': Record<string, never> | null;
  /** R104: the background decode failed (`corrupt`, `io`, `not_found`, …); it isn't retried. */
  'project:original-failed': { project_id: string; code: string };
  'export:progress': { export_id: string; phase: ExportPhase; fraction: number };
  'export:done': {
    export_id: string;
    path: string;
    width: number;
    height: number;
    bytes: number;
    format: ExportFormat;
    fallback: 'lossless' | null;
    record_saved: boolean;
  };
  'export:failed': { export_id: string; code: string; detail: unknown };
  'export:canceled': { export_id: string };
  'import:progress': { done: number; total: number };
  'project:save-failed': { reason: string; retrying: boolean };
  /** A spooled job write the store refused for good was deleted (BL-25). */
  'project:spool-dropped': {
    project_id: string;
    job_id: string;
    seq: number;
    op: 'update_job' | 'add_candidates';
    code: string;
  };
  'project:conflict': Record<string, never>;
  'project:recovered': Record<string, never>;
  'project:thumb-updated': { project_id: string };
  /** A 30-day purge: a project's own trash (`project_id`, FR-PRJ-32) or the library trash at
   *  startup (no `project_id`, FR-PRJ-58). */
  'trash:purged': { project_id?: string; count: number; bytes: number };
  'ref:packs-changed': Record<string, never> | null;
  'ref:add-progress': { done: number; total: number };
  'ref:thumb-updated': { pack_id: string };
  'ref:trash-purged': { count: number; bytes: number };
  /** The helper definitions changed (save or reset): the full list (PRM §9). */
  'prm:helpers-changed': PromptHelper[];
  /** A preset was saved or deleted: the full list (PRE §9). */
  'pre:changed': PresetList;
  /** More reply text for a running chat turn (the reply = the deltas joined). */
  'prm:chat-delta': { turn_id: string; text: string };
  /** A chat turn ended. */
  'prm:chat-turn': {
    turn_id: string;
    state: ChatTurnState;
    saved: boolean;
    usage?: ChatUsage;
    error?: ChatBackendError;
    proposals?: ChatProposal[];
  };
  /** A fresh detection changed the backend status (`backend` only), or a settings, consent,
   *  logout or fake-case change (the whole status, L2). */
  'prm:chat-status': { backend: ChatBackendStatus } & Partial<ChatStatus>;
  /** BL-41: the open project or its attached host changed (the chat panel follows it). */
  'prm:chat-context': { project_id: string | null; host: ChatHostId | null };
  /** #61: the project's shown thread changed (New chat, after an accept or a pick). */
  'prm:chat-thread': {
    project_id: string;
    thread_id: string;
    started_after: ChatStartedAfter | null;
    /** #77 (FR-PRM-59): Continue copied this thread from that one. */
    continued_from?: string | null;
  };
  /** #77 (FR-PRM-52): the project brief changed (Save, Save to brief, Undo). */
  'prm:brief-changed': { project_id: string; updated_at: string };
  /** Replace (FR-PRM-29): applied only by that host's attached prompt block. */
  'prm:insert': { project_id: string; host: ChatHostId; proposal_id: string; text: string };
  /** FR-PRJ-61: `project_folder_add` copied files into `folder` (any caller). */
  'project:folder-changed': { project_id: string; folder: ProjectFolder };
  /** FR-PRJ-61: a command added a project to `section` (any caller). */
  'library:changed': { section: Section };
  /** FR-PRJ-62: an agent asks the window to open `path` through its close guards; the window
   *  answers with `project_show_answer` (MCP slice 5 handles it). */
  'project:show-requested': { request_id: string; path: string };
  /** FR-RGN-48: an agent job needs the owner's confirmation (the Agent job dialog). */
  'rgn:confirm-requested': AgentConfirmRequest;
  /** FR-RGN-48: the request was answered or timed out; its dialog closes. */
  'rgn:confirm-closed': { request_id: string; outcome: AgentConfirmOutcome };
  /** MCP (R119): the endpoint's state; and each tool call (FR-MCP-15). */
  'mcp:status': { serving: boolean; connections: number };
  'mcp:activity': { tool: string; ok: boolean; at: string };
}

// ── MCP endpoint (#66, #67; core side) ──────────────────────────────────────────────────────

/** Who asked for a job (FR-RGN-47): absent = the owner. */
export type JobOrigin = 'agent';

/** FR-RGN-48 / FR-GEN-39: what the Agent job dialog shows, from the core's estimate cache. */
export interface AgentConfirmRequest {
  request_id: string;
  kind: 'rgn' | 'gen';
  /** RFC 3339; the request times out then (120 s after it was made). */
  expires_at: string;
  timeout_ms: number;
  estimate: Omit<JobEstimate, 'fit'>;
  /** A New image job's output ("New image · W × H"); null for a region edit. */
  output: GenOutput | null;
  /** A New image job sends a structural sketch. */
  sketch: boolean;
}

export type AgentConfirmOutcome = 'approved' | 'declined' | 'timeout';

/** FR-PRJ-62: the window's answer to a show request. */
export type ShowAnswer =
  | { request_id: string; outcome: 'opened' }
  | { request_id: string; outcome: 'refused'; reason: 'owner_cancelled' | 'unsaved' };

/** FR-RGN-53: an agent job's request as sent (read-only in the tracker and Results). */
export interface AgentRequest {
  final_prompt: string;
  model_id: string;
  controls: Record<string, unknown>;
}

// ── Prompt chat (PRM part B, slice 5; pf-core `prompt/chat/`) ─────────────────────────────

/** The tab a turn is sent from (FR-PRM-43). */
export type ChatHostId = 'rgn' | 'gen';

/** An FR-PRM-37 backend error with Appendix D's message and fix. */
export interface ChatBackendError {
  code:
    | 'not_installed'
    | 'version_unsupported'
    | 'isolation_unavailable'
    | 'not_logged_in'
    | 'usage_limit'
    | 'offline'
    | 'timeout'
    | 'backend_crashed'
    | 'stream_malformed'
    | 'backend_error';
  message: string;
  fix: string;
  /** The CLI's message or the stderr tail (home path as `<home>`); never stored. */
  detail?: string;
  found?: string;
  min?: string;
  exit_code?: number | null;
}

export type ChatBackendStatus =
  | { state: 'not_checked' }
  | {
      state: 'ok';
      version: string;
      auth_method: string | null;
      plan: string | null;
      /** FR-PRM-38: plan usage, not billed per call. */
      notional: boolean;
    }
  | ({ state: 'error' } & ChatBackendError);

export interface ChatStatus {
  enabled: boolean;
  /** The current privacy notice is accepted (FR-PRM-20). */
  consent: boolean;
  notice_version: number;
  mode: 'fake' | 'claude-code';
  backend: ChatBackendStatus;
  /** Fake mode only (FR-PRM-39). */
  fake_case?: string;
  /** The login command shown for copying (after consent; null in fake mode or not found). */
  login_command: string | null;
  /** The Claude Code path override (Settings → Prompt chat). */
  claude_path: string | null;
  /** Why the saved path is ignored (R96: checked on use), or null when unset or valid. */
  claude_path_issue: string | null;
  /** The chat dock's remembered state (#61). */
  dock: ChatDock;
}

/** The chat dock (FR-PRM-21, #61): open or closed, and its width in px (320–720). */
export interface ChatDock {
  open: boolean;
  width: number;
  /** #77 (FR-PRM-53): the brief section is expanded; absent = collapsed. */
  brief_open?: boolean;
}

/** #77 (FR-PRM-52): the project brief, as `prm_brief_get` / `_put` / `prm_chat_brief_accept`
 *  return it. */
export interface ChatBrief {
  text: string;
  /** `null`: no brief saved yet. */
  updated_at: string | null;
  /** The text before the last change: what Undo puts back. */
  previous_text: string | null;
  /** A read-only project: shown, not editable. */
  read_only: boolean;
  /** The brief wouldn't parse and was set aside (`brief.corrupt-<UTC>.json`): a notice. */
  corrupt_set_aside: boolean;
}

export type ChatTurnState = 'pending' | 'done' | 'canceled' | 'failed' | 'interrupted';

export interface ChatUsage {
  input_tokens: number;
  output_tokens: number;
  cost_usd?: number;
  notional: boolean;
}

export interface ChatProposal {
  id: string;
  text: string;
  /** #77: absent = `prompt` (Replace); `brief` = a brief proposal (Save to brief, FR-PRM-55). */
  kind?: 'prompt' | 'brief';
  /** Set by Replace ("Inserted", with the time). */
  inserted_at?: string;
  /** #77: a brief proposal saved to the brief ("Saved", with the time). */
  saved_at?: string;
}

export interface ChatSentImage {
  id: string;
  role: 'region_overlay' | 'structure' | 'reference' | 'overview';
  w: number;
  h: number;
  hash: string;
}

/** One turn of the thread file (§8). User turns carry `context`; replies carry the rest. */
export interface ChatTurn {
  id: string;
  at: string;
  role: 'user' | 'assistant';
  host: ChatHostId;
  text: string;
  state: ChatTurnState;
  error?: { code: string; message: string; fix?: string };
  context?: {
    summary: string;
    images: ChatSentImage[];
    dropped: string[];
    final_prompt: string;
    model_id: string;
    controls: Record<string, unknown>;
    /** #77 (FR-PRM-54): the `updated_at` of the brief the turn sent; absent: no brief. */
    brief_updated_at?: string;
  };
  proposals?: ChatProposal[];
  usage?: ChatUsage;
  /** The user turn started a fresh session; since #77 the earlier turns were re-sent as text
   *  (FR-PRM-60). */
  fresh_session?: boolean;
}

export interface ChatThread {
  schema_version: number;
  id: string;
  created_at: string;
  updated_at: string;
  backend: 'fake' | 'claude-code';
  turns: ChatTurn[];
  /** #61: the thread this one replaced (New chat, or after an accept or a pick). */
  previous_thread_id?: string;
  /** #61: why the core started this thread (the divider, "New chat after accepting r12"). */
  started_after?: ChatStartedAfter;
  /** #77 (FR-PRM-59): Continue copied this thread's turns from that thread. */
  continued_from?: string;
}

/** #77 (FR-PRM-57): one row of the chat history, newest `updated_at` first. */
export interface ChatThreadEntry {
  thread_id: string;
  created_at: string;
  updated_at: string;
  /** User messages and replies. */
  turns: number;
  /** The first user message cut to 80 chars, or "Empty chat". */
  title: string;
  started_after?: ChatStartedAfter;
  continued_from?: string;
  /** The thread the panel shows ("Current"). */
  shown: boolean;
}

/** #61 (FR-PRM-47): the commit after which the core started a thread. */
export interface ChatStartedAfter {
  reason: 'accepted' | 'picked' | 'dropped';
  revision_id: string;
  seq: number;
}

export interface ChatThreadView {
  /** `null` before the first send. */
  thread: ChatThread | null;
  running_turn_id: string | null;
  /** A corrupt thread file was set aside and a new thread starts (§11). */
  corrupt_set_aside: boolean;
  /** The next turn starts a fresh session (FR-PRM-35). */
  fresh_session_next: boolean;
  /** The host whose prompt block is attached (the visible tab), or null (FR-PRM-27/43). */
  current_host: ChatHostId | null;
  /** Turns kept in memory only (a read-only project, §7 / R94, or a locked thread file, §11):
   *  shown "Not saved". */
  unsaved_turn_ids: string[];
}

/** `prm_chat_preview` (FR-PRM-26, BL-42): what the next turn would send. */
export interface ChatPreview {
  host: ChatHostId | null;
  summary: string;
  images: {
    id: string;
    label: string;
    w: number;
    h: number;
    /** A small JPEG data URL. */
    thumb: string;
    /** Already received by the current session: not attached again. */
    already_sent: boolean;
  }[];
  /** Labels the turn limit would drop. */
  dropped: string[];
}

export interface ChatSendResult {
  /** The reply's turn id (events, cancel). */
  turn_id: string;
  user_turn_id: string;
  thread_id: string;
  host: ChatHostId;
  context_summary: string;
  /** Labels of the images the turn limit dropped (FR-PRM-25). */
  dropped: string[];
  fresh_session: boolean;
  /** False: the thread could not be written (read-only project, a locked file). */
  saved: boolean;
}

// ── Reference packs (REF §9, #51, #54; shapes final per R50, pf-core `references/`) ──────────

/** A per-image role (FR-REF-11); `null` = none. */
export type RefRole = 'style' | 'structure' | 'identity';

export type PackBadge = 'not_ready' | 'not_available_offline' | 'conflict';

/** Something a listing did that the user is told about (R50): `adopted`, `new_id`,
 *  `conflict_resolved`, `pack_json_replaced`. */
export interface RefNotice {
  code: string;
  message: string;
  /** The item a `ref_resolve` notice is about. */
  key?: string;
}

/** A packs-home card (FR-REF-06), from `pack.json`, the thumbnail and a directory listing. */
export interface PackCard {
  /** The pack id, or the folder path when the pack has no usable `pack.json` (record id). */
  id: string;
  /** null while the pack has no `pack.json` (`not_ready`, FR-REF-04): it can't be opened or
   *  attached until a later listing adopts it. */
  pack_id: string | null;
  /** The folder name (OQ-REF-01). */
  name: string;
  /** Absolute pack folder. */
  path: string;
  /** The pack folder relative to its library root (`References/<name>`), for the tooltip (BL-35). */
  rel_path?: string;
  image_count: number;
  /** The first line of the notes ("" when none). */
  notes_first_line: string;
  /** `References/<pack>/.pforge/thumb.jpg` on the `pf-tiles` scheme, or null (placeholder). */
  thumb_url: string | null;
  badges: PackBadge[];
  notices: RefNotice[];
}

export type PackImageState = 'ok' | 'cloud_only' | 'corrupt' | 'unsupported';

/** A pack image (`ref_pack_get`, FR-REF-01, 14). */
export interface PackImage {
  file: string;
  /** Absolute path. */
  path: string;
  bytes: number;
  mtime: string;
  w?: number;
  h?: number;
  role: RefRole | null;
  state: PackImageState;
  /** Thumbnail on the `pf-tiles` scheme (EDT `library` keys, FR-REF-14); absent = none. */
  thumb_url?: string;
}

export interface Pack {
  pack_id: string;
  name: string;
  /** Absolute pack folder. */
  path: string;
  notes: string;
  images: PackImage[];
}

/** One source of `ref_pack_create` / `ref_pack_add_images` (FR-REF-07, 08). */
export type PackAddItem =
  | { status: 'added'; source: string; file: string }
  | { status: 'already_in_pack'; source: string; file: string }
  | { status: 'skipped'; source: string; reason: SkipReason };

/** A Recently deleted project (FR-PRJ-58): a library trash item. */
export interface LibraryTrashItem {
  id: string;
  /** The project's folder name. */
  name: string;
  section: Section;
  trashed_at: string;
  /** When it will be purged (30 days). */
  purge_at: string;
}

/** A Recently deleted row (FR-REF-12). */
export interface RefTrashItem {
  id: string;
  kind: 'pack' | 'images';
  pack_id: string | null;
  pack_name: string;
  files: string[];
  trashed_at: string;
  /** When it will be purged (30 days). */
  purge_at: string;
  /** False for a trashed `pack.json` (R61): no Restore. */
  restorable: boolean;
}

/** The draft's `references` (schema §4.5). Retry (FR-REF-26) marks restored items with
 *  `retry_of` (the iteration `NNN`) and `changed` (bytes differ from what that job sent). */
export interface DraftReferences {
  packs: { pack_id: string; name: string }[];
  items: {
    key: string;
    on: boolean;
    role: RefRole | null;
    retry_of?: string;
    changed?: boolean;
  }[];
}

/** A model reference slot as `ref_resolve` reports it; `on` = items ticked in it. */
export interface RefSlot {
  name: string;
  role: RefRole | null;
  min: number;
  max: number;
  cost_affecting: boolean;
  on: number;
}

export type RefItemState = 'ok' | 'cloud_only' | 'corrupt' | 'missing';

/** An available item (FR-REF-16). Badges: `cloud`, `missing`, `corrupt`, `duplicate`,
 *  `changed_since:<NNN>` (FR-REF-26). */
export interface RefItem {
  /** `project:<file>` or `pack:<pack_id>:<file>`. */
  key: string;
  source: 'project' | 'pack';
  pack_id: string | null;
  pack_name: string | null;
  file: string;
  role: RefRole | null;
  /** The slot it is sent in. */
  slot: string;
  on: boolean;
  state: RefItemState;
  badges: string[];
  /** False for missing and corrupt items (they can't be ticked). */
  checkable: boolean;
  thumb_key?: string;
  thumb_url?: string;
}

/** `ref_resolve` (FR-REF-15..19, 27). */
export interface RefResolved {
  /** False when the model has no slots: the block is hidden (FR-REF-15). */
  visible: boolean;
  slots: RefSlot[];
  items: RefItem[];
  notices: RefNotice[];
  /** The reconciled draft value, for the draft save (FR-REF-20). */
  references: DraftReferences;
  /** Every slot is at or over its `min` (FR-REF-18). */
  ready: boolean;
  /** Read-only project (FR-REF-27). */
  read_only: boolean;
}

// ── New-asset generation (GEN §9, #59, #60) ──────────────────────────────────────────────────

/** The size the New image tab asks for (FR-GEN-07/10): a grid for Maps, a ratio for Tokens and
 *  Items. */
export type GenSize =
  | { mode: 'grid'; cols: number; rows: number; pps: number }
  | { mode: 'ratio'; aspect: string; long_side: number };

/** `gen_size_fit` notice codes: `model_limit` (pps lowered, FR-GEN-08), `model_minimum` (scaled
 *  up to the model's minimum area, FR-GEN-08/10), `cells_not_square` (nearest ratio off by > 1 %,
 *  FR-GEN-09). */
export interface GenNotice {
  code: string;
  message: string;
}

/** `gen_size_fit` (FR-GEN-08/09): what is sent. `wh` models get `w`/`h`, aspect models `aspect`;
 *  `pps` is the grid's px per square after a model-limit lowering (null for a ratio size). */
export interface GenSizeFit {
  mode: 'wh' | 'aspect';
  w?: number | null;
  h?: number | null;
  aspect?: string | null;
  pps: number | null;
  notices: GenNotice[];
}

/** A generate job's `output` (schema §4.6, FR-GEN-22). */
export interface GenOutput {
  mode: 'wh' | 'aspect';
  w?: number | null;
  h?: number | null;
  aspect?: string | null;
  grid?: { cols: number; rows: number; pps: number } | null;
}

/** `draft.generate` (FR-GEN-19, schema §4.5): the New image tab as saved. PRM's prompt fields
 *  (`prompt_helpers`) join in slice 6. */
export interface GenDraft {
  model_id: string | null;
  controls: Record<string, unknown>;
  seed: number | null;
  size: GenSize | null;
  /** The chosen sketch in `structure/`, or null = None (FR-GEN-14). */
  structure: { file: string } | null;
  references: DraftReferences | null;
  typed_prompt: string;
  prompt_helpers?: string[];
  /** The last applied preset (FR-PRE-12); absent or null = No preset. */
  preset?: PresetLabel | null;
}

/** The draft estimate and submit act on (`gen_job_estimate` / `_submit`). They take no preset
 *  label (FR-PRE-14). */
export interface GenJobDraft extends Omit<GenDraft, 'preset'> {
  model_id: string;
  size: GenSize;
  /** PRM's composed final prompt (FR-GEN-16); the typed prompt until slice 6. */
  final_prompt: string;
}

/** `gen_job_estimate` (FR-GEN-20/21): RGN's estimate without a region fit, plus the output. */
export interface GenEstimate extends Omit<JobEstimate, 'fit'> {
  output: GenOutput;
}

/** `gen_job_retry_draft` (FR-GEN-32): the job's draft; the sketch is flagged when its bytes
 *  changed since that job (`changed_since` = `NNN`) or it is gone (`missing`). */
export interface GenRetryDraft extends GenDraft {
  structure: { file: string; changed_since?: string | null; missing?: boolean } | null;
  /** FR-PRM-10: the prompt block's badges, as RGN's retry draft has them; absent = none. */
  prompt_retry?: PromptRetryBadges;
  /** FR-PRM-10: ticked helpers whose text changed since the job (`changed since NNN`). */
  prompt_helpers_changed?: string[];
  /** FR-PRM-10: recorded helpers that can't be sent any more (listed, unticked). */
  prompt_helpers_missing?: { id: string; label: string; text: string }[];
}

// ── Prompt helper (PRM §9, pf-core `prompt/`) ───────────────────────────────────────────────

/** A prompt helper (FR-PRM-01), as `prm_helpers_list` returns it, in settings order. */
export interface PromptHelper {
  /** `builtin:<slug>` or a ULID. */
  id: string;
  /** 1–40 characters. */
  label: string;
  /** 1–500 characters. */
  text: string;
  /** In `map, token, item` order; at least one. */
  kinds: ProjectKind[];
  default_on: boolean;
  builtin: boolean;
  hidden: boolean;
  /** A built-in whose label, text, kinds or `default_on` differ from the starter. */
  modified: boolean;
}

/** One helper for `prm_helpers_save` (the full ordered list). No `id` = a new helper. A list
 *  row can be sent back as is (`builtin`, `modified` are ignored). */
export interface PromptHelperInput {
  id?: string;
  label: string;
  text: string;
  kinds: ProjectKind[];
  default_on: boolean;
  hidden: boolean;
}

export interface ComposePreviewInput {
  kind: ProjectKind;
  typed_prompt: string;
  /** The draft's ticks; null = the defaults (FR-PRM-05). */
  helper_ids: string[] | null;
  /** The blend instruction as appended (RGN, while on); null = none. */
  blend_instruction: string | null;
}

export type PromptPartSource = 'typed' | 'helper' | 'blend';

export interface PromptPart {
  source: PromptPartSource;
  /** Helper parts: the helper id. */
  id?: string;
  text: string;
}

export type HelperSkipReason = 'duplicate' | 'in_blend_instruction';

/** `prm_compose_preview` (FR-PRM-08): the final prompt as it would be sent. */
export interface ComposePreview {
  text: string;
  parts: PromptPart[];
  skipped: { id: string; reason: HelperSkipReason }[];
  chars: number;
}

/** A job's `prompt_helpers[]` entry (FR-PRM-09): every ticked helper (R94). */
export interface SentHelper {
  id: string;
  label: string;
  text: string;
  /** Ticked but not sent (FR-PRM-07); Retry still restores the tick. */
  skipped?: HelperSkipReason;
}

/** FR-PRM-10: what a Retry badges in the prompt block (pf-core `PromptRetry`). */
export interface PromptRetryBadges {
  /** The job's iteration `NNN`, or "the job". */
  since: string;
  /** Ticked ids whose text changed since that job (the current text is sent). */
  changed: string[];
  /** Recorded helpers that are deleted, hidden or not for this kind: unticked, not sent. */
  missing: SentHelper[];
}

/** `mcp_settings_get` / `_set` (mcp-endpoint §9, FR-MCP-02, 06, 08). */
export interface McpSettings {
  /** The toggle: `mcp.enabled` (or `PF_MCP=1` at start in dev and test builds). */
  enabled: boolean;
  serving: boolean;
  /** Open connections that presented the token (FR-MCP-22). */
  connections: number;
  /** Why it isn't serving although it's on. */
  reason?: 'other_instance' | 'start_failed';
  detail?: string;
  /** The one-time `claude mcp add` line (FR-MCP-08). */
  setup_command: string;
}

// ── Token and item presets (PRE §9, #79) ────────────────────────────────────────────────────

/** Maps have no presets. */
export type PresetKind = Exclude<ProjectKind, 'map'>;

/** What a preset holds (FR-PRE-02): ids and settings, no text and no images. An absent group is
 *  left alone when the preset is applied. */
export interface PresetValues {
  helpers?: { id: string; label: string }[];
  shape?: { aspect: string; long_side: number };
  background?: 'transparent' | 'opaque';
  packs?: { pack_id: string; pack_name: string }[];
  model_id?: string;
  /** `target_px_per_square`: tokens only; null or absent = full resolution. */
  export?: { target_px_per_square?: number | null; format: ExportFormat };
}

export interface Preset {
  /** `builtin:<slug>` or a ULID. */
  id: string;
  kind: PresetKind;
  /** 1–40 characters, unique per kind. */
  name: string;
  values: PresetValues;
  builtin: boolean;
}

export interface PresetList {
  presets: Preset[];
  /** Per kind the last choice for a new project: a preset id, `none` = No preset; absent = never
   *  chosen, or that preset was deleted. */
  last: Partial<Record<PresetKind, string>>;
}

/** `draft.generate.preset` (FR-PRE-12). */
export interface PresetLabel {
  id: string;
  name: string;
  /** The user edited something a group of the preset set. */
  changed: boolean;
}

/** `helper_missing`, `pack_missing`, `model_missing`, `ratio_changed`, `background_unavailable`,
 *  `references_unavailable`, `creature_size_set`, or one of `gen_size_fit`'s own. */
export interface PresetNotice {
  code: string;
  message: string;
  /** The helper's, pack's or model's name; for `ratio_changed` the ratio the preset asked for. */
  name?: string;
}

/** `pre_resolve`: the values for `model_id` (the preset's own model when it is offered). */
export interface PresetResolved {
  model_id: string;
  values: {
    prompt_helpers?: string[];
    /** What the preset asks for, not the fitted size. */
    size?: Extract<GenSize, { mode: 'ratio' }>;
    /** Keyed by the capability control's name. */
    controls?: Record<string, unknown>;
    packs?: DraftReferences['packs'];
    export?: {
      creature_size?: CreatureSize | null;
      target_px_per_square?: number | null;
      format?: ExportFormat;
    };
  };
  notices: PresetNotice[];
}
