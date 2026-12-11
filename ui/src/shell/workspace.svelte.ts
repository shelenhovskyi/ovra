// Workspace state shared by panels. Changing the shape of this class is a
// shared hot spot (see `docs/agents/parallel-work.md`): do it in its own commit.

import type { Project, ProjectId, SessionId } from "../lib/protocol";

export type MainMode = "view" | "edit";

/** What the left sidebar shows. */
export type SidebarView = "files" | "search" | "git";

/** A place in a file to show and select: `from` and `to` are UTF-16 offsets in line `line` (from 1). */
export type TextSpot = { line: number; from: number; to: number };

/** A file's git diff in the main area: index to working tree, or with `staged` HEAD to index. */
export type GitDiffTarget = { project: ProjectId; path: string; staged: boolean };

/** An editor group (docs/specs/split-editor.md): 0 on the left, 1 on the right. */
export type GroupIndex = 0 | 1;

/** What an editor group shows. */
export type GroupShown = { openPath: string | null; mode: MainMode };

/** The tabs of a task's sheet. */
export type TaskTab = "conversation" | "review" | "code" | "preview" | "terminal";

/**
 * The kinds of sheet and what each needs to open (docs/specs/redesign-board.md,
 * 2.3). A sheet is one of these and nothing else: a new kind is a new entry
 * here and in `SHEET_KINDS`, and the sheet host draws by `kind`.
 */
type SheetKinds = {
  /** A task; `part` is the part of it in view, for a task with several. */
  task: { session: SessionId; tab: TaskTab; part?: SessionId };
  /** The whole project's code. */
  code: object;
  /** Earlier tasks. */
  earlier: object;
  /** One of the small views. */
  view: { name: "audit" | "catalog" | "servers" | "week" };
};

/** What a sheet shows. */
export type SheetTarget = { [K in keyof SheetKinds]: { kind: K } & SheetKinds[K] }[keyof SheetKinds];

/** `overTask`: opened from a task's sheet it lies over that task, and closing it goes back there. */
const SHEET_KINDS: Record<keyof SheetKinds, { overTask: boolean }> = {
  task: { overTask: false },
  code: { overTask: true },
  earlier: { overTask: false },
  view: { overTask: false },
};

/** The groups of the Settings window. */
export type SettingsGroup = "general" | "access" | "agents" | "extras" | "devices";

/** What lies over the board: a sheet, the Settings window, both or neither. */
export type Place = { sheet: SheetTarget | null; settings: SettingsGroup | null };

/** What the centre of the list layout shows (docs/specs/redesign-list.md): the Coordinator page or one task. */
export type Selected = "coordinator" | SessionId;

/** The side's tabs: the tools beside the centre; a conversation opens only in the centre (owner, 2026-12-09). */
export type SideTab =
  | "changes"
  | "files"
  | "terminal"
  | "preview"
  | "simulator"
  | "logs"
  | "data"
  | "activity"
  | "monitor";

/**
 * The side beside the centre: closed until the person opens it, then one for
 * the whole window, so moving between the Coordinator and tasks keeps it as
 * it was. `scope` is the task's copy or the whole project; `width` is beside
 * the conversation (`side`, as wide as the person dragged it) or over the whole
 * window (`full`).
 */
export type Side = { open: boolean; tab: SideTab; scope: "task" | "project"; width: "side" | "full" };

const SIDE_CLOSED: Side = { open: false, tab: "changes", scope: "task", width: "side" };

export class Workspace {
  /** The project shown in the window, or null on the start screen. */
  project = $state<Project | null>(null);
  /** Project-relative path of the file in the focused editor group. */
  openPath = $state<string | null>(null);
  /** Whether the focused group shows a viewer or the editor for `openPath`. */
  mode = $state<MainMode>("view");
  /** The focused editor group; 0 while there is only one. */
  group = $state<GroupIndex>(0);
  /** What the other editor group shows, or null while the main area has one group. */
  other = $state<GroupShown | null>(null);
  paletteOpen = $state(false);
  sidebar = $state<SidebarView>("files");
  /** A spot the editor should select once it shows `path`; it clears this when done. */
  reveal = $state<(TextSpot & { path: string }) | null>(null);
  /** A diff the main area shows instead of `openPath`; opening a file closes it. */
  gitDiff = $state<GitDiffTarget | null>(null);
  /**
   * Whether the panel reading this shows the focused editor group: always
   * true here, and in `groupView` true only for the focused group.
   */
  readonly focused: boolean = true;
  /** Where the person is, beside the board itself. */
  place = $state<Place>({ sheet: null, settings: null });
  /** The task under the open sheet, which `closeSheet` returns to; null when closing shows the board. */
  back = $state<SheetTarget | null>(null);
  /** The list layout's centre; the window opens on the Coordinator. */
  selected = $state<Selected>("coordinator");
  /**
   * The Coordinator over several projects the centre shows instead of the
   * project's (ADR 0038): a group's (`group:<id>`) or Home's (`home`).
   */
  over = $state<{ key: ProjectId; name: string } | null>(null);
  /** The window's side, whatever the centre shows. */
  side = $state<Side>({ ...SIDE_CLOSED });

  /**
   * The message a task's conversation opens at, once: the lead's words written by `at_ms` (its report the
   * Coordinator retold). Null: the conversation opens as it would.
   */
  openAt = $state<{ session: SessionId; at_ms: number } | null>(null);

  /**
   * Shows the task whose session (its coordinator, or its one agent) is `session` in the centre; a sheet over it goes.
   * With `at_ms`, its conversation opens at what the lead wrote by then.
   */
  openTask(session: SessionId, at_ms?: number): void {
    this.over = null;
    this.place.sheet = null;
    this.selected = session;
    this.openAt = at_ms === undefined ? null : { session, at_ms };
  }

  /** Shows the Coordinator page in the centre; a sheet over it goes. */
  openCoordinator(): void {
    this.over = null;
    this.place.sheet = null;
    this.selected = "coordinator";
  }

  /** Shows the Coordinator over a group's projects, or over all of them, in the centre. */
  openOver(key: ProjectId, name: string): void {
    this.place.sheet = null;
    this.selected = "coordinator";
    this.over = { key, name };
  }

  /** Changes the window's side. */
  setSide(patch: Partial<Side>): void {
    this.side = { ...this.side, ...patch };
  }

  /** Opens or closes the side; with `tab`, an open side on another tab moves to it instead of closing. */
  toggleSide(tab?: SideTab): void {
    const side = this.side;
    if (tab && side.open && side.tab !== tab) this.setSide({ tab });
    else this.setSide({ open: !side.open, ...(tab ? { tab } : {}) });
  }

  /** `Esc` on the side: a widened side goes back to its place, else the side closes. False when it was closed. */
  stepBackSide(): boolean {
    const side = this.side;
    if (!side.open) return false;
    this.setSide(side.width === "side" ? { open: false } : { width: "side" });
    return true;
  }

  /** Shows `target` in the sheet. Over a task's sheet, a kind that lies over tasks keeps the task to go back to. */
  openSheet(target: SheetTarget): void {
    const under = this.place.sheet;
    if (!SHEET_KINDS[target.kind].overTask) this.back = null;
    else if (under?.kind === "task") this.back = under;
    this.place.sheet = target;
  }

  /** Closes the sheet: back to the task under it, or to the board. */
  closeSheet(): void {
    this.place.sheet = this.back;
    this.back = null;
  }

  /** Opens `path` in the focused group; with `at`, in the editor with that spot selected. */
  openFile(path: string, mode: MainMode = "view", at?: TextSpot): void {
    this.gitDiff = null;
    this.openPath = path;
    this.mode = at ? "edit" : mode;
    this.reveal = at ? { path, ...at } : null;
  }

  /** Focuses editor group `group`, if it exists: `openPath` and `mode` become its own. */
  focusGroup(group: GroupIndex): void {
    const other = this.other;
    if (group === this.group || !other) return;
    this.other = { openPath: this.openPath, mode: this.mode };
    this.openPath = other.openPath;
    this.mode = other.mode;
    this.group = group;
  }

  /** Adds a group on the right that shows `shown`, and focuses it; with two groups, does nothing. */
  split(shown: GroupShown): void {
    if (this.other) return;
    this.other = shown;
    this.focusGroup(1);
  }

  /** Closes editor group `group`; the one left becomes group 0 and is focused. */
  closeGroup(group: GroupIndex): void {
    const other = this.other;
    if (!other) return;
    if (group === this.group) {
      this.openPath = other.openPath;
      this.mode = other.mode;
    }
    this.other = null;
    this.group = 0;
  }
}

/**
 * The workspace as panels inside editor group `group` see it: `openPath`
 * and `mode` are that group's, opening a file there focuses the group
 * first, and a spot to reveal is the focused group's only. Everything else
 * is the workspace itself.
 */
export function groupView(workspace: Workspace, group: GroupIndex): Workspace {
  const focused = () => workspace.group === group;
  const shown = (): GroupShown =>
    focused()
      ? { openPath: workspace.openPath, mode: workspace.mode }
      : (workspace.other ?? { openPath: null, mode: "view" });
  // Derived, so a panel is told only when its own group's value changes, not on every focus change.
  const isFocused = $derived(focused());
  const openPath = $derived(shown().openPath);
  const mode = $derived(shown().mode);
  const reveal = $derived(isFocused ? workspace.reveal : null);
  return new Proxy(workspace, {
    get(target, prop) {
      if (prop === "openPath") return openPath;
      if (prop === "mode") return mode;
      if (prop === "focused") return isFocused;
      if (prop === "reveal") return reveal;
      if (prop === "openFile")
        return (...args: Parameters<Workspace["openFile"]>) => {
          target.focusGroup(group);
          target.openFile(...args);
        };
      const value = Reflect.get(target, prop, target);
      return typeof value === "function" ? value.bind(target) : value;
    },
    set(target, prop, value) {
      if ((prop === "openPath" || prop === "mode") && !focused()) {
        target.other = { ...shown(), [prop]: value };
        return true;
      }
      return Reflect.set(target, prop, value, target);
    },
  });
}
