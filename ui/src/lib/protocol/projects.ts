import type { SessionId } from "./agents";
import type { ProtocolError } from "./index";

export type ProjectId = string;

export type Project = {
  id: ProjectId;
  name: string;
  root: string;
  /** The git repository the folder sits inside (`tgym` for `tgym/ios`), shown before the name. */
  parent?: string;
  last_opened_ms: number | null;
  /** Whether the user trusts the project's own agent configuration; it loads only while unchanged. */
  trusted: boolean;
};

/** What a project looked like when it was last left. Paths are relative to the root. */
export type ProjectState = {
  /** Open tabs, in tab order. */
  open_files: string[];
  active_file: string | null;
  /** Expanded folders in the file tree. */
  expanded_dirs: string[];
  /**
   * Pinned tabs, a subset of `open_files`. Optional here so fixtures that
   * predate it stay valid; the core always sends it.
   */
  pinned_files?: string[];
  /** The editor group on the right, if the main area was split; absent with one group. */
  second_group?: EditorGroup;
};

/** The tabs of the second editor group, as `ProjectState` keeps the first's. */
export type EditorGroup = {
  open_files: string[];
  active_file: string | null;
  pinned_files: string[];
};

/**
 * Only the fields present are written, so panels save their own part without
 * overwriting each other's. `active_file: null` clears it; leaving it out keeps it.
 * `second_group` is written whole; one without open files closes the group.
 */
export type ProjectStatePatch = Partial<ProjectState>;

export type ProjectsRequest =
  | { method: "projects.list" }
  | { method: "projects.add"; params: { root: string } }
  | { method: "projects.remove"; params: { id: ProjectId } }
  | { method: "projects.open"; params: { id: ProjectId } }
  /**
   * Sessions started afterwards load the project's agent configuration or not.
   * Trusting needs the `fingerprint` of what the user reviewed; `conflict` if it changed.
   */
  | { method: "projects.trust"; params: { id: ProjectId; trusted: boolean; fingerprint?: string } }
  /** What the window shows, for the phone to show the same; answers ok, `projects.shown` follows. */
  | { method: "projects.set_shown"; params: { shown: Shown } }
  /** What the window last said it shows; null before it said anything. */
  | { method: "projects.shown" }
  | { method: "projects.get_state"; params: { id: ProjectId } }
  | { method: "projects.set_state"; params: { id: ProjectId; state: ProjectStatePatch } }
  /**
   * The folders inside the absolute `path`, or the home folder when absent: for
   * choosing a project where there is no system folder dialog. No hidden folders.
   */
  | { method: "projects.folders"; params: { path?: string } }
  /**
   * "Start a new project": makes the empty folder `name` inside the absolute `parent` and adds it.
   * `bad_request` for a name that is not one plain folder name, `conflict` when it is taken.
   */
  | { method: "projects.create"; params: { parent: string; name: string } }
  /**
   * "Clone from URL": copies the repository at `url` (https, or ssh as `ssh://host/path` or
   * `user@host:path`) into the new folder `name` inside the absolute `parent` with the person's
   * own git, then adds it as a project they do not trust yet. No hook runs, no submodule is
   * fetched. Answers at once; `projects.clone_progress` and one `projects.clone_done` follow.
   */
  | { method: "projects.clone"; params: { url: string; parent: string; name: string } }
  /** Stops a clone and removes its folder; answers `ok`, also for one that ended. */
  | { method: "projects.clone_cancel"; params: { id: CloneId } }
  /** The groups (ADR 0038), each with its projects in order. */
  | { method: "projects.groups" }
  /** Makes a group, taking each project out of its old group; `bad_request` for a bad name or none. */
  | { method: "projects.group"; params: { name: string; projects: ProjectId[] } }
  | { method: "projects.rename_group"; params: { id: GroupId; name: string } }
  /** Removes the group; its projects stay with their tasks. */
  | { method: "projects.ungroup"; params: { id: GroupId } }
  /** Sets a project of a group to read only, or back (ADR 0038); `not_found` outside a group, `conflict` while agents work there. */
  | { method: "projects.set_read_only"; params: { id: ProjectId; read_only: boolean } }
  /** Into `group` before `before` (its end without it), or out of any group without `group`. */
  | { method: "projects.move"; params: { id: ProjectId; group?: GroupId; before?: ProjectId } }
  /** Ovra's display name for the project; its folder keeps its own. */
  | { method: "projects.rename"; params: { id: ProjectId; name: string } }
  /** Points the project at another folder; `bad_request` for a non-folder or another project's. */
  | { method: "projects.relocate"; params: { id: ProjectId; root: string } };

/** Assigned by the core (ADR 0038). */
export type GroupId = string;

/** Open projects kept together; each keeps its own Coordinator and tasks. */
/** `read_only`: those of `projects` agents only read (ADR 0038). */
export type Group = { id: GroupId; name: string; projects: ProjectId[]; read_only?: ProjectId[] };

/** Assigned by the core when a clone starts. */
export type CloneId = number;

/** What a running clone does now, as git reports it. */
export type CloneStage = "connecting" | "receiving" | "resolving" | "checking_out";

export type ProjectsResponse =
  | { type: "projects.list"; data: Project[] }
  | { type: "projects.project"; data: Project }
  | { type: "projects.state"; data: ProjectState }
  | { type: "projects.folders"; data: FolderListing }
  | { type: "projects.clone_started"; data: { id: CloneId } }
  | { type: "projects.shown"; data: Shown | null }
  | { type: "projects.groups"; data: Group[] }
  | { type: "projects.group"; data: Group };

/** What a window shows (`projects.set_shown`). */
export type Shown = {
  /** The projects open in it, in its order. */
  projects: ProjectId[];
  /** Sessions it hid: archived tasks and their parts. */
  hidden: SessionId[];
};

/** The answer to `projects.folders`. */
export type FolderListing = {
  /** The absolute path that was listed. */
  path: string;
  /** The folder above it; null at the top of the file system. */
  parent: string | null;
  /** Sorted by name, ignoring case; at most 1000. */
  folders: Folder[];
  /** Whether some folders were left out to stay within the limit. */
  truncated: boolean;
};

export type Folder = {
  name: string;
  /** Whether the folder holds a git repository. */
  git: boolean;
};

/**
 * The list or the set of open projects changed. `open` lists the projects
 * some client has open (each connection holds the one it opened last).
 */
export type ProjectsEvent =
  | { type: "projects.changed"; data: { open: ProjectId[] } }
  /** A window said what it shows now (`projects.set_shown`). */
  | { type: "projects.shown"; data: Shown }
  /** How far a clone is; `percent` of the stage, 0 to 100. */
  | { type: "projects.clone_progress"; data: { id: CloneId; stage: CloneStage; percent: number } }
  /** A clone ended: with the new `project`, with an `error` (its folder removed), or `cancelled`. */
  | {
      type: "projects.clone_done";
      data: { id: CloneId; project?: Project; error?: ProtocolError; cancelled: boolean };
    };
