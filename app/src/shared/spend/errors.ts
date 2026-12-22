// Command errors as both generate flows keep and show them.

export interface UiError {
  code: string;
  message: string;
  field?: string;
}

/** The api's `ApiError`, as far as the mapping reads it. */
export interface CoreError {
  code: string;
  message: string;
  field?: string;
  detail?: unknown;
}

/** Maps a thrown value for the UI: the provider's own code when the core wraps one. The caller
 *  says what a core error is (`shared/` can't import the api). */
export const uiErrorFrom =
  (isCoreError: (e: unknown) => e is CoreError) =>
  (e: unknown): UiError =>
    isCoreError(e)
      ? {
          code:
            (e.detail as { provider?: { code?: string } } | undefined)?.provider?.code ?? e.code,
          message: e.message,
          ...(e.field ? { field: e.field } : {}),
        }
      : { code: 'ui', message: String(e) };

/** Walk owner-UX L2: why Generate is disabled while the project folder is moved (§11). */
export const FOLDER_MOVED_BLOCKER =
  'The project folder was moved or renamed. Reopen it from home to generate.';

/** Messages for command errors the panel shows inline. */
export function errorText(code: string, message: string): string {
  switch (code) {
    case 'region_too_small':
    case 'region_too_large':
    case 'out_of_bounds':
      return message;
    case 'mask_invalid':
      // Owner 2026-11-08 (region-edit's MASK_HINT; `shared/` can't import it).
      return 'Paint a mask inside the region to choose what changes.';
    case 'original_unavailable':
      return 'The original is still loading. Try again in a moment.';
    case 'corrupt':
      return 'The original can’t be decoded (the file may be damaged).';
    case 'offline':
      return 'The provider can’t be reached (offline).';
    case 'auth':
    case 'not_configured':
      return 'The provider isn’t set up.';
    case 'job_active':
      return 'A job is already running in this project.';
    case 'read_only':
      return 'The project is read-only.';
    case 'invalid_candidate':
      // Walk-p4r L6: the core's text is a clause; shown as a sentence.
      return /[.!?]$/.test(message) ? message : `${message}.`;
    case 'repick_unavailable':
      return 'Only the newest iteration can be accepted (after undoing its accept). Compare, star and discard still work.';
    case 'estimate_stale':
      return 'The settings changed since the estimate; estimating again.';
    case 'io':
      // Walk owner-UX L2: never the OS text (paths, "os error 3").
      return 'Couldn’t read the project’s files. Check the project folder, then try again.';
    default:
      return message || code;
  }
}
