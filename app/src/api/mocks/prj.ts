// Mocked PRJ core commands (asset-project §9), for Vitest and Playwright (KQ-33). The core builder
// implements the same names and payloads in pf-core; this mock is the UI's contract with it.
//
// `prjMock` must stay **self-contained** (no imports, no outer-scope references): Playwright
// injects it into the page with `fn.toString()` (e2e/mock-core.ts). Types are erased, so type
// imports are fine. Production code never imports this file.
import type {
  CardBadge,
  ConflictView,
  CreateItem,
  DiskUsage,
  FolderFile,
  ProjectCard,
  ProjectFolder,
  ReadOnlyReason,
  RevisionEntry,
  Section,
  TrashItem,
} from '../types';

export interface PrjMockProject {
  section: Section;
  name: string;
  iterations?: number;
  last_edited: string;
  badges?: CardBadge[];
  /** Original file name in `working/` (default `<name>.png`). */
  original?: string;
  read_only?: ReadOnlyReason | null;
  warnings?: { code: string; message: string }[];
  folders?: Partial<Record<ProjectFolder, FolderFile[]>>;
  trash?: TrashItem[];
  /** No thumbnail yet (`thumb_url: null`). */
  noThumb?: boolean;
  /** Made by Generate new (FR-GEN-02): no image yet (`image_path: null`, `layers: []`). */
  noImage?: boolean;
  /** `project.json` unreadable: the card has no `last_edited` and the `unreadable` badge (R45). */
  unreadable?: boolean;
  /** A save still pending after `locked`: `project_close` answers `unsaved` (FR-PRJ-21). */
  pendingSave?: boolean;
  /** A sync conflict (FR-PRJ-36): `project_conflict_get` returns it; add a `conflict` warning. */
  conflict?: ConflictView;
  /** A job is running (R97): `project_base_from_file`, a rename of the open project and
   *  `project_delete` answer `job_active` (FR-PRJ-55, 56, 57). */
  jobActive?: boolean;
  /** The folder can't be renamed or moved: `project_rename` and `project_delete` answer
   *  `locked` and nothing changes (FR-PRJ-56, 57). */
  folderLocked?: boolean;
}

export interface PrjMockSeed {
  library: string;
  configured: boolean;
  /** The root is offline / missing at startup (FR-PRJ-02). */
  unavailable?: boolean;
  image: { w: number; h: number };
  projects: PrjMockProject[];
  /** Mock clock (FR-PRJ-10 `pasted-<UTC yyyymmdd-hhmmss>`, `mtime`s). */
  now: string;
  /** Folder path → the image paths found in it, recursively (FR-PRJ-07). */
  dirs?: Record<string, string[]>;
  /** Delay per created file, so a test can cancel mid-batch (FR-PRJ-11). */
  createDelayMs?: number;
}

export interface PrjMockEnv {
  /** Emits a core event to the UI. */
  emit(event: string, payload: unknown): void;
  /** Extra snapshot fields a feature mock forces (`window.__pfMockSnapshot` in e2e). */
  snapshotOverride?(): Record<string, unknown> | undefined;
}

type Rec = Record<string, unknown>;
type Handler = (input: Rec) => unknown;

export interface PrjMockState {
  config: { configured: boolean; unavailable: boolean; root: string };
  projects: Map<string, Rec>;
  openPath: string | null;
  /** The library trash (FR-PRJ-57, 58): `{ id, name, section, trashed_at, purge_at, project }`.
   *  R111: an item with `folderMissing` (its folder isn't in the trash) or `purging` (a purge
   *  began) is never listed; its restore is `not_found` / `unknown_id`. */
  trash: Rec[];
  /** Simulates a file dropped into a project folder in Explorer (FR-PRJ-48). */
  addUserFile(projectPath: string, folder: ProjectFolder, file: FolderFile): void;
  /** #63: what `reveal_in_explorer` would show, as the fake shell seam records it
   *  (`/select,<path>` for a file, the folder itself otherwise; FR-PRJ-59). */
  reveals: string[];
  /** #63: `export_file` inputs that started, and files written to `exports/` (project-relative
   *  `exports/<name>` → bytes). */
  fileExports: Rec[];
  exported: Record<string, number>;
  /** #63: the last Save as folder (app data). */
  lastSaveDir: string | null;
  /** Makes the root (un)available, as a disconnected drive would (FR-PRJ-02). */
  setUnavailable(on: boolean): void;
}

export function prjMock(
  seed: PrjMockSeed,
  env: PrjMockEnv,
): { handlers: Record<string, Handler>; state: PrjMockState } {
  const SECTION_DIR: Record<string, string> = { maps: 'Maps', tokens: 'Tokens', items: 'Items' };
  const KIND: Record<string, string> = { maps: 'map', tokens: 'token', items: 'item' };
  const FOLDERS = ['working', 'references', 'structure', 'parts', 'exports'];
  const IMAGE = /\.(png|jpe?g|webp)$/i;
  const fail = (code: string, message: string, extra: Rec = {}) =>
    Promise.reject({ code, message, ...extra });
  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const norm = (p: string) => p.replace(/\\/g, '/').toLowerCase();
  const inLibrary = (p: string) =>
    !/(^|[\\/])\.\.([\\/]|$)/.test(p) && norm(p).startsWith(`${norm(seed.library)}/`);
  const stem = (p: string) => base(p).replace(/\.[^.]*$/, '');
  let ids = 0;
  const nextId = () => `01JMOCKPRJ${String(++ids).padStart(16, '0')}`;
  let revIds = 0;
  const nextRev = () => `01JMOCKREV${String(++revIds).padStart(16, '0')}`;

  // FR-PRJ-44 name rules (the real ones are pf-core's; this is close enough for the UI).
  const RESERVED = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;
  const sanitize = (raw: string): string => {
    let n = raw.replace(/[<>:"/\\|?*\u0000-\u001f]/g, '-').replace(/[. ]+$/, '');
    if (RESERVED.test(n)) n += '_';
    n = n.slice(0, 64);
    return n || 'untitled';
  };

  const state: PrjMockState = {
    config: { configured: seed.configured, unavailable: !!seed.unavailable, root: seed.library },
    projects: new Map(),
    openPath: null,
    trash: [],
    reveals: [],
    fileExports: [],
    exported: {},
    lastSaveDir: null,
    addUserFile(projectPath, folder, file) {
      const p = state.projects.get(projectPath);
      if (!p) return;
      const folders = p.folders as Record<string, FolderFile[]>;
      (folders[folder] ??= []).push(file);
    },
    setUnavailable(on) {
      state.config.unavailable = on;
    },
  };

  const sectionDir = (section: string) => `${state.config.root}/${SECTION_DIR[section]}`;
  const projectPath = (section: string, name: string) => `${sectionDir(section)}/${name}`;
  const taken = (section: string, name: string, except?: string) =>
    [...state.projects.values()].some(
      (p) =>
        p.section === section &&
        p.path !== except &&
        String(p.name).toLowerCase() === name.toLowerCase(),
    );
  const freeName = (section: string, wanted: string) => {
    if (!taken(section, wanted)) return wanted;
    for (let i = 2; ; i++) {
      const n = `${wanted} (${i})`;
      if (!taken(section, n)) return n;
    }
  };

  const addProject = (p: PrjMockProject & { source?: string }): Rec => {
    const id = nextId();
    const path = projectPath(p.section, p.name);
    const original = p.original ?? `${p.name}.png`;
    const rec: Rec = {
      id,
      path,
      section: p.section,
      name: p.name,
      iterations: p.iterations ?? 0,
      last_edited: p.last_edited,
      badges: p.badges ?? [],
      thumb: !p.noThumb,
      unreadable: !!p.unreadable,
      original,
      noImage: !!p.noImage,
      source: p.source ?? null,
      read_only: p.read_only ?? null,
      warnings: p.warnings ?? [],
      folders: {
        working: p.noImage
          ? []
          : [{ name: original, bytes: 4096, mtime: p.last_edited, image: true }],
        references: [],
        structure: [],
        parts: [],
        exports: [],
        ...(p.folders ?? {}),
      },
      trash: p.trash ?? [],
      pendingSave: !!p.pendingSave,
      conflict: p.conflict ?? null,
      revisions: [
        { id: nextRev(), seq: 0, created_at: p.last_edited, reason: 'create' },
      ] as RevisionEntry[],
      dirty: false,
      seq: 1,
      jobActive: !!p.jobActive,
      folderLocked: !!p.folderLocked,
      /** FR-PRJ-55: the base image dropped on Working (`working/<name>`), else null. */
      base: null,
      /** Revision id → the bottom image it holds, so a restore (undo) brings it back. */
      bases: {},
    };
    (rec.bases as Rec)[(rec.revisions as RevisionEntry[])[0]!.id] = {
      base: null,
      noImage: !!p.noImage,
    };
    state.projects.set(path, rec);
    return rec;
  };
  for (const p of seed.projects) addProject(p);

  const card = (p: Rec): ProjectCard => ({
    id: String(p.id),
    path: String(p.path),
    name: String(p.name),
    kind: KIND[String(p.section)] as ProjectCard['kind'],
    iterations: Number(p.iterations),
    last_edited: p.unreadable ? null : String(p.last_edited),
    thumb_url: p.thumb ? `http://pf-tiles.localhost/i/lib-${String(p.id)}.jpg` : null,
    badges: [
      ...(p.badges as CardBadge[]),
      ...(p.unreadable ? (['unreadable'] as const) : []),
      // FR-GEN-03: no image yet → placeholder + badge (pf-core `library_list_projects`).
      ...(p.noImage ? (['no_image'] as const) : []),
    ],
  });

  const open = (): Rec | null =>
    state.openPath ? (state.projects.get(state.openPath) ?? null) : null;
  /** Records the bottom image a new revision holds (FR-PRJ-55 undo). */
  const remember = (p: Rec, revId: string) => {
    (p.bases as Rec)[revId] = { base: p.base ?? null, noImage: !!p.noImage };
  };

  const snapshot = (p: Rec): Rec => {
    const revisions = p.revisions as RevisionEntry[];
    const dropped = typeof p.base === 'string' ? p.base : null;
    const layerId = dropped ? `01JLAYERD${String(dropped.length).padStart(16, '0')}` : null;
    return {
      project_id: p.id,
      kind: KIND[String(p.section)],
      name: p.name,
      image_path: p.noImage ? null : `${String(p.path)}/working/${dropped ?? String(p.original)}`,
      has_image: !p.noImage,
      original_image_id: p.noImage ? null : (layerId ?? '01JLAYER00000000000000000'),
      project_dir: p.path,
      saved: true,
      read_only: p.read_only,
      warnings: [...(p.warnings as Rec[])],
      width: p.noImage ? 0 : seed.image.w,
      height: p.noImage ? 0 : seed.image.h,
      format: p.noImage ? null : 'png',
      layers: p.noImage
        ? []
        : [
            {
              id: layerId ?? '01JLAYER00000000000000000',
              kind: dropped ? 'base' : 'original',
              file: dropped ? `working/${dropped}` : null,
              cx: seed.image.w / 2,
              cy: seed.image.h / 2,
              scale: 1,
              rotation: 0,
              opacity: 1,
              visible: true,
            },
          ],
      draft: null,
      revisions: [...revisions],
      head_revision: revisions.at(-1)?.id ?? null,
      commit_seq: p.seq,
      committed_at: p.last_edited,
      ...(env.snapshotOverride?.() ?? {}),
    };
  };

  const pad = (n: number) => String(n).padStart(2, '0');
  const stamp = () => {
    const d = new Date(seed.now);
    return `${d.getUTCFullYear()}${pad(d.getUTCMonth() + 1)}${pad(d.getUTCDate())}-${pad(d.getUTCHours())}${pad(d.getUTCMinutes())}${pad(d.getUTCSeconds())}`;
  };
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  let canceled = false;

  const createOne = (section: string, source: string): CreateItem => {
    const name = base(source);
    if (/corrupt/i.test(name)) return { status: 'skipped', source, reason: 'corrupt' };
    if (/animated/i.test(name)) return { status: 'skipped', source, reason: 'animated' };
    if (/huge/i.test(name)) return { status: 'skipped', source, reason: 'too_large' };
    if (!IMAGE.test(name)) return { status: 'skipped', source, reason: 'unsupported' };
    const dup = [...state.projects.values()].find(
      (p) => p.section === section && p.source === source,
    );
    if (dup) return { status: 'already_in_library', source, path: String(dup.path) };
    const rec = addProject({
      section: section as Section,
      name: freeName(section, sanitize(stem(name))),
      original: name,
      last_edited: seed.now,
      source,
    });
    return { status: 'created', source, path: String(rec.path) };
  };

  const handlers: Record<string, Handler> = {
    library_get_config: () => ({
      roots: state.config.configured
        ? [{ path: state.config.root, available: !state.config.unavailable }]
        : [],
      overridden: false,
      configured: state.config.configured,
    }),
    library_set_roots: (input) => {
      const roots = (input.roots as string[]) ?? [];
      const root = (roots[0] ?? '').trim();
      if (!root) return fail('invalid_root', 'Pick a folder', { field: 'roots[0]' });
      if (/missing/i.test(root))
        return fail('not_found', 'That folder does not exist', { field: 'roots[0]' });
      state.config = { configured: true, unavailable: false, root };
      return handlers.library_get_config!({});
    },
    library_list_projects: (input) => {
      if (state.config.unavailable) return fail('library_unavailable', 'Library unavailable');
      return (
        [...state.projects.values()]
          .filter((p) => p.section === input.section)
          .map(card)
          // Newest first; cards without a time (unreadable) last.
          .sort((a, b) => (b.last_edited ?? '').localeCompare(a.last_edited ?? ''))
      );
    },
    project_create: async (input) => {
      if (state.config.unavailable) return fail('library_unavailable', 'Library unavailable');
      const section = String(input.section);
      const sources = (input.paths as string[]).flatMap((p) => seed.dirs?.[p] ?? [p]);
      const items: CreateItem[] = [];
      canceled = false;
      for (const [i, source] of sources.entries()) {
        if (seed.createDelayMs) await sleep(seed.createDelayMs);
        if (canceled) return fail('canceled', 'Creation canceled', { detail: { items } });
        items.push(createOne(section, source));
        env.emit('import:progress', { done: i + 1, total: sources.length });
      }
      env.emit('import:done', { total: sources.length });
      return { items };
    },
    project_create_cancel: () => {
      canceled = true;
      return {};
    },
    project_create_from_clipboard: (input) => {
      const section = String(input.section);
      if (!input.data_b64) return fail('unsupported', 'The clipboard holds no image');
      const name = freeName(section, `pasted-${stamp()}`);
      const rec = addProject({
        section: section as Section,
        name,
        original: `${name}.png`,
        last_edited: seed.now,
      });
      return { path: rec.path };
    },
    // GEN (FR-GEN-01/02): a project with no image, named as asked (FR-PRJ-44 rules).
    gen_project_create: (input) => {
      if (state.config.unavailable) return fail('library_unavailable', 'Library unavailable');
      const section = String(input.section);
      if (!SECTION_DIR[section])
        return fail('invalid_input', 'Unknown section', { field: 'section' });
      const raw = String(input.name ?? '').trim();
      if (!raw) return fail('invalid_name', 'Enter a name', { field: 'name' });
      const name = sanitize(raw);
      if (taken(section, name)) return fail('name_taken', `“${name}” is taken`, { field: 'name' });
      const rec = addProject({
        section: section as Section,
        name,
        last_edited: seed.now,
        noImage: true,
        noThumb: true,
      });
      return { path: rec.path };
    },
    project_rename: (input) => {
      const path = String(input.path);
      const p = state.projects.get(path);
      if (!p) return fail('not_found', 'Project not found');
      const isOpen = state.openPath === path;
      // FR-PRJ-56: the open project's folder was moved already.
      if (isOpen && (p.warnings as Rec[]).some((w) => w.code === 'folder_moved'))
        return fail('not_found', 'The project folder was moved or renamed.', {
          detail: { reason: 'folder_moved' },
        });
      const raw = String(input.name).trim();
      if (!raw) return fail('invalid_name', 'Enter a name', { field: 'name' });
      const name = sanitize(raw);
      if (name === p.name) return { path };
      if (taken(String(p.section), name, path))
        return fail('name_taken', `“${name}” is taken`, { field: 'name' });
      // R97, R111: open or closed.
      if (p.jobActive)
        return fail(
          'job_active',
          'A job is running in this project. Rename it when the job has finished.',
        );
      if (isOpen && p.pendingSave)
        return fail(
          'unsaved',
          'Your latest changes aren’t saved yet: the file is locked. The name can’t change until they are saved.',
          { detail: { reason: 'locked' } },
        );
      if (p.folderLocked) return fail('locked', 'The folder is in use by another program.');
      const next = projectPath(String(p.section), name);
      state.projects.delete(path);
      p.name = name;
      p.path = next;
      state.projects.set(next, p);
      // FR-PRJ-56: the open project stays open under its new name.
      if (isOpen) state.openPath = next;
      return { path: next };
    },
    // FR-PRJ-57: to the library trash; the open project is closed first.
    project_delete: (input) => {
      const path = String(input.path);
      const p = state.projects.get(path);
      if (!p) return fail('not_found', 'Project not found');
      if (p.jobActive)
        return fail(
          'job_active',
          'A job is running in this project. Delete it when the job has finished.',
        );
      if (p.folderLocked) return fail('locked', 'The folder is in use by another program.');
      state.projects.delete(path);
      if (state.openPath === path) state.openPath = null;
      const at = Date.parse(seed.now) + state.trash.length * 1000;
      const item: Rec = {
        id: nextId(),
        name: p.name,
        section: p.section,
        trashed_at: new Date(at).toISOString(),
        purge_at: new Date(at + 30 * 86_400_000).toISOString(),
        project: p,
      };
      state.trash.push(item);
      return { item_id: item.id };
    },
    // FR-PRJ-58: Recently deleted of one section, newest first.
    library_trash_list: (input) => {
      if (state.config.unavailable) return fail('library_unavailable', 'Library unavailable');
      return state.trash
        .filter((t) => t.section === input.section && !t.folderMissing && !t.purging)
        .map(({ id, name, section, trashed_at, purge_at }) => ({
          id,
          name,
          section,
          trashed_at,
          purge_at,
        }))
        .sort((a, b) => String(b.trashed_at).localeCompare(String(a.trashed_at)));
    },
    // FR-PRJ-58: back to its section, with a ` (2)` suffix if the name is taken by then.
    library_trash_restore: (input) => {
      const i = state.trash.findIndex((t) => t.id === input.id);
      const item = state.trash[i];
      if (!item || item.purging)
        return fail('unknown_id', 'No such item in Recently deleted', { field: 'id' });
      if (item.folderMissing)
        return fail('not_found', `“${String(item.name)}” is no longer in Recently deleted.`, {
          field: 'id',
        });
      const p = item.project as Rec;
      if (p.folderLocked) return fail('locked', 'The folder is in use by another program.');
      state.trash.splice(i, 1);
      p.name = freeName(String(p.section), String(p.name));
      p.path = projectPath(String(p.section), String(p.name));
      state.projects.set(String(p.path), p);
      return { path: p.path };
    },
    project_open: (input) => {
      const path = String(input.path);
      const p = state.projects.get(path);
      if (!p) return fail('not_found', 'Project not found');
      if (state.openPath) state.openPath = null;
      state.openPath = path;
      return snapshot(p);
    },
    project_get: () => {
      const p = open();
      return p ? snapshot(p) : null;
    },
    project_close: (input) => {
      const p = open();
      if (p?.pendingSave && !input.force)
        return fail('unsaved', 'A save is still pending (the file is locked); close anyway?');
      state.openPath = null;
      return {};
    },
    project_put_draft: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      if (input.project_id && input.project_id !== p.id)
        return fail('unknown_id', 'that asset project is not open', { field: 'project_id' });
      if (p.read_only) return fail('read_only', 'Read-only');
      p.dirty = true;
      p.seq = Number(p.seq) + 1;
      return { seq: p.seq };
    },
    project_save_revision: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      if (p.read_only) return fail('read_only', 'Read-only');
      // The waiting draft goes first; still locked → `locked`, never `unchanged` (FR-PRJ-21).
      if (p.pendingSave) return fail('locked', 'The file is locked');
      const label = typeof input.label === 'string' && input.label ? input.label : undefined;
      if (!p.dirty && !label) return fail('unchanged', 'Nothing changed since the last revision');
      const revs = p.revisions as RevisionEntry[];
      const rev: RevisionEntry = {
        id: nextRev(),
        seq: revs.length,
        created_at: seed.now,
        reason: 'save',
        ...(label ? { label } : {}),
      };
      revs.push(rev);
      remember(p, rev.id);
      p.dirty = false;
      p.last_edited = seed.now;
      p.seq = Number(p.seq) + 1;
      return rev;
    },
    project_list_revisions: () => {
      const p = open();
      return p ? [...(p.revisions as RevisionEntry[])] : [];
    },
    project_restore_revision: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      if (p.read_only) return fail('read_only', 'Read-only');
      const revs = p.revisions as RevisionEntry[];
      if (!revs.some((r) => r.id === input.rev_id)) return fail('unknown_id', 'Unknown revision');
      const rev: RevisionEntry = {
        id: nextRev(),
        seq: revs.length,
        created_at: seed.now,
        reason: 'restore',
      };
      const held = (p.bases as Record<string, { base: string | null; noImage: boolean }>)[
        String(input.rev_id)
      ];
      if (held) {
        p.base = held.base;
        p.noImage = held.noImage;
      }
      revs.push(rev);
      remember(p, rev.id);
      p.seq = Number(p.seq) + 1;
      return rev;
    },
    project_folder_list: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      const folder = String(input.folder);
      if (!FOLDERS.includes(folder)) return fail('unknown_folder', `Unknown folder ${folder}`);
      return [...((p.folders as Record<string, FolderFile[]>)[folder] ?? [])];
    },
    project_folder_add: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      const folder = String(input.folder);
      if (!FOLDERS.includes(folder)) return fail('unknown_folder', `Unknown folder ${folder}`);
      if (p.read_only) return fail('read_only', 'Read-only');
      for (const path of input.paths as string[])
        if (seed.dirs?.[path] || /missing/i.test(path))
          return fail('not_found', `${path} is not a file`);
      for (const path of input.paths as string[])
        state.addUserFile(String(p.path), folder as ProjectFolder, {
          name: base(path),
          bytes: 2048,
          mtime: seed.now,
          image: IMAGE.test(path),
        });
      return [...((p.folders as Record<string, FolderFile[]>)[folder] ?? [])];
    },
    // FR-PRJ-55 (#61): one image dropped on Working becomes the base image (one `accept`
    // revision). Names in the path pick the creation checks' refusals, as `createOne` does.
    project_base_from_file: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      if (p.read_only) return fail('read_only', 'Read-only');
      if (p.jobActive)
        return fail('job_active', 'a job is running in this project; pick when it has finished');
      const path = String(input.path);
      const name = base(path);
      if (seed.dirs?.[path] || /missing/i.test(name))
        return fail('not_found', `${path} is not a file`, { field: 'path' });
      if (/corrupt/i.test(name)) return fail('corrupt', 'the image is damaged');
      if (/animated/i.test(name)) return fail('animated', 'animated images are not supported');
      if (/huge/i.test(name)) return fail('too_large', 'the image is larger than 16384 px');
      if (!IMAGE.test(name)) return fail('unsupported', 'not a PNG, JPEG or WebP image');
      const working = (p.folders as Record<string, FolderFile[]>).working!;
      const ext = name.match(/\.[^.]*$/)?.[0]?.toLowerCase() ?? '';
      let file = `${sanitize(stem(name))}${ext}`;
      for (let i = 2; working.some((f) => f.name === file); i++)
        file = `${sanitize(stem(name))} (${i})${ext}`;
      working.push({ name: file, bytes: 4096, mtime: seed.now, image: true });
      const revs = p.revisions as RevisionEntry[];
      const parent = revs.at(-1)?.id ?? '';
      const rev: RevisionEntry = {
        id: nextRev(),
        seq: revs.length,
        created_at: seed.now,
        reason: 'accept',
        label: `Dropped: ${name.slice(0, 40)}`,
      };
      p.base = file;
      p.noImage = false;
      revs.push(rev);
      remember(p, rev.id);
      p.seq = Number(p.seq) + 1;
      return {
        layer_id: `01JLAYERD${String(file.length).padStart(16, '0')}`,
        revision_id: rev.id,
        file: `working/${file}`,
        patches_dropped: 0,
        parent_revision: parent,
      };
    },
    project_trash_list: () => [...((open()?.trash as TrashItem[]) ?? [])],
    project_trash_restore: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      if (p.read_only) return fail('read_only', 'Read-only');
      const trash = p.trash as TrashItem[];
      const i = trash.findIndex((t) => t.id === input.item_id);
      if (i < 0) return fail('unknown_id', 'Unknown trash item');
      if (!trash[i]?.restorable) return fail('not_restorable', "This trash item can't be restored");
      trash.splice(i, 1);
      return {};
    },
    project_disk_usage: (): DiskUsage => {
      const p = open();
      const trash = (p?.trash as TrashItem[]) ?? [];
      const sum = (f: string) =>
        ((p?.folders as Record<string, FolderFile[]>)?.[f] ?? []).reduce((s, x) => s + x.bytes, 0);
      const oldest = trash.map((t) => t.trashed_at).sort()[0];
      return {
        bytes: {
          original: sum('working'),
          layers: 0,
          masks: 0,
          job_inputs: 0,
          results: 0,
          trash: trash.reduce((s, t) => s + t.bytes, 0),
          user_folders: sum('references') + sum('structure') + sum('parts'),
          exports: sum('exports'),
          other: 0,
        },
        trash_count: trash.length,
        next_purge: oldest
          ? new Date(new Date(oldest).getTime() + 30 * 86400_000).toISOString()
          : null,
      };
    },
    project_conflict_get: () => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      if (!p.conflict) return fail('no_conflict', 'This project has no conflict');
      return p.conflict;
    },
    project_resolve_conflict: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      const c = p.conflict as ConflictView | null;
      if (!c) return fail('no_conflict', 'This project has no conflict');
      const side = input.keep === 'other' ? c.other : c.this;
      if (!side.can_keep)
        return fail('files_missing', 'Still syncing', { detail: { files: side.missing_files } });
      const lost = input.keep === 'other' ? c.this : c.other;
      const revisions = p.revisions as RevisionEntry[];
      const rev: RevisionEntry = {
        id: nextRev(),
        seq: revisions.length,
        created_at: seed.now,
        reason: 'conflict',
        label: `Not kept (${lost.machine === 'this' ? 'this machine' : 'other machine'})`,
      };
      revisions.push(rev);
      p.conflict = null;
      p.warnings = (p.warnings as Rec[]).filter((w) => w.code !== 'conflict');
      return rev;
    },
    // #63 (FR-PRJ-59): the fake shell seam records instead of starting Explorer.
    reveal_in_explorer: (input) => {
      const path = String(input.path);
      if (!inLibrary(path)) return fail('outside_library', 'the path is outside the library');
      // A file has an extension here; folders don't (close enough for the UI).
      state.reveals.push(/\.[A-Za-z0-9]+$/.test(base(path)) ? `/select,${path}` : path);
      return {};
    },
    // #63 (FR-EXP-32): one image file to the open project's exports/ or a Save as path. Progress
    // and done follow as the core's events; the panel's EXP mock (e2e) replaces export_start.
    export_file: (input) => {
      const source = String(input.source);
      const dest = String(input.dest);
      if (!inLibrary(source)) return fail('outside_library', 'the path is outside the library');
      const fromExt = (p: string) =>
        /\.png$/i.test(p)
          ? 'png'
          : /\.jpe?g$/i.test(p)
            ? 'jpeg'
            : /\.webp$/i.test(p)
              ? 'webp'
              : null;
      const format = dest === 'exports' ? (input.format as string | undefined) : fromExt(dest);
      if (!format)
        return fail('invalid_settings', 'the file name must end in .png, .jpg or .webp', {
          field: dest === 'exports' ? 'format' : 'dest',
        });
      let written = dest;
      if (dest === 'exports') {
        const p = open();
        if (!p || !norm(source).startsWith(`${norm(String(p.path))}/`))
          return fail('invalid_settings', 'a pack image has no exports folder; use Save as', {
            field: 'dest',
          });
        if (p.read_only) return fail('read_only', 'the project is read-only');
        const rel = source.slice(String(p.path).length + 1).replace(/\\/g, '/');
        const m = /^results\/(\d{3,}) [^/]*\/(\d+)\.[^.]+$/.exec(rel);
        const ext = format === 'jpeg' ? 'jpg' : format;
        const name = m ? `${p.name}_${m[1]}-${m[2]}.${ext}` : `${p.name}_${stem(rel)}.${ext}`;
        const relPath = `exports/${name}`;
        if (relPath in state.exported && input.replace !== true)
          return fail('exists', `${relPath} exists`, {
            detail: { path: relPath, bytes: state.exported[relPath], mtime: seed.now },
          });
        state.exported[relPath] = 12_300_000;
        written = `${String(p.path)}/${relPath}`;
      } else {
        state.lastSaveDir = dest.replace(/[\\/][^\\/]*$/, '');
      }
      state.fileExports.push(input);
      const id = `01JMOCKEXPFILE${String(state.fileExports.length).padStart(12, '0')}`;
      setTimeout(
        () => env.emit('export:progress', { export_id: id, phase: 'encode', fraction: 0.5 }),
        30,
      );
      setTimeout(
        () =>
          env.emit('export:done', {
            export_id: id,
            path: written,
            width: 512,
            height: 640,
            bytes: 12_300_000,
            format,
            fallback: null,
            record_saved: true,
          }),
        80,
      );
      return { export_id: id };
    },
    export_save_default: (input) => {
      const p = open();
      const source = input.source ? String(input.source) : null;
      const ext =
        (input.format as string | undefined) === 'jpeg'
          ? 'jpg'
          : ((input.format as string | undefined) ?? 'png');
      const name = source
        ? p && norm(source).startsWith(`${norm(String(p.path))}/`)
          ? `${p.name}_${stem(source)}.${ext}`
          : `${stem(source)}.${ext}`
        : `${p ? String(p.name) : 'export'}.${ext}`;
      const dir = state.lastSaveDir ?? (p ? `${String(p.path)}/exports` : null);
      return { path: dir ? `${dir}/${name}` : name };
    },
    project_relink_original: (input) => {
      const p = open();
      if (!p) return fail('no_project', 'No asset project is open');
      if (base(String(input.path)) !== p.original)
        return fail('hash_mismatch', 'That file is not the original');
      p.warnings = (p.warnings as Rec[]).filter((w) => w.code !== 'original_missing');
      if (p.read_only === 'original_missing') p.read_only = null;
      return {};
    },
  };

  return { handlers, state };
}

/** A small public-safe library: two maps, a token, nothing in Items. */
export function samplePrjSeed(library = 'C:/pf-mock/library'): PrjMockSeed {
  return {
    library,
    configured: true,
    image: { w: 512, h: 640 },
    now: '2026-11-08T12:00:00.000Z',
    projects: [
      { section: 'maps', name: 'Crypt', iterations: 3, last_edited: '2026-11-07T10:00:00.000Z' },
      {
        section: 'maps',
        name: 'Harbour',
        iterations: 1,
        last_edited: '2026-11-08T09:00:00.000Z',
        badges: ['read_only'],
        noThumb: true,
      },
      { section: 'tokens', name: 'Goblin', last_edited: '2026-11-06T08:00:00.000Z' },
    ],
    dirs: {
      'D:/art/tokens': ['D:/art/tokens/orc.png', 'D:/art/tokens/sub/elf.webp'],
    },
  };
}
