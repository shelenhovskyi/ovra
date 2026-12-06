// What each palette mode lists and what choosing an entry does.

import { showCode } from "../code/show";
import { modeOf, tabs } from "../editor/open-files.svelte";
import { type Command, listCommands } from "../keys/commands";
import type { Project } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { settingsWindow } from "../settings/window.svelte";
import { focusOpenFile } from "../shell/focus-file";
import { openAnotherFolder } from "../shell/open-folder";
import type { TextSpot, Workspace } from "../shell/workspace.svelte";
import { extCommands } from "./ext-commands";
import { searchExtras } from "./extras";
import { projectFiles } from "./files";
import { type PaletteMode, palette } from "./mode.svelte";
import { recentFileEntries, recentFiles, recentFirst } from "./recent-files.svelte";
import { idleRows, recentIds } from "./search";

export type Entry = {
  id: string;
  /** Matched and highlighted. */
  label: string;
  /** Shown dimmed after the label, not matched. */
  detail?: string;
  /** A command line it runs, shown after the label as code, not matched: an extension's command. */
  line?: string;
  keys?: string;
  /** Shown dimmed before the label: Git, View, Settings. */
  category?: string;
  /** Matched at word starts, after the ranked rows: synonyms and the category. */
  keywords?: string[];
  /** The section it is listed under: Files, Commands, Recent. */
  group?: string;
  run: () => void | Promise<void>;
  /** A file's: opens it in the editor at `spot`, for a query such as `main.rs:42`. */
  openAt?: (spot: TextSpot) => void;
};

export type Source = {
  name: string;
  placeholder: string;
  empty: string;
  /** Rows shown at most, per group; ranking still covers every entry. */
  limit: number;
  entries: () => Entry[] | Promise<Entry[]>;
  /** What an empty query shows instead of every entry. */
  idle?: (entries: Entry[]) => Entry[];
  /** A leading `>` keeps only the commands. */
  prefix?: boolean;
  /** Rows for the typed text itself, listed after every match (see `extras.ts`). */
  forText?: (text: string) => Entry[];
  /** A query may end in a line, `main.rs:42` (see `line-suffix.ts`); a bare `:42` is the shown file. */
  lines?: boolean;
};

type Target = Pick<
  Workspace,
  "project" | "openPath" | "mode" | "openFile" | "paletteOpen" | "sidebar" | "place" | "openSheet" | "setSide"
>;

/**
 * What an empty "Search or run" suggests while a project is open, when
 * registered: the open task's decision first, while its bar is up.
 */
const SUGGESTED = ["review.keep", "review.show_changes", "review.ask", "needs.next", "agents.new_session"];

/** The category of a command that names none, by its id's area. */
const AREAS: Record<string, string> = {
  agents: "Agents",
  approvals: "Agents",
  browser: "Agents",
  inbox: "Agents",
  editor: "Editor",
  git: "Git",
  layout: "View",
  palette: "View",
  projects: "Project",
  search: "Search",
  terminal: "Terminal",
  tree: "Files",
};

/** Opens `project` in the window, leaving the file to the project's saved state. */
async function openProject(transport: Transport, workspace: Target, project: Project): Promise<void> {
  const opened = (await transport.call({ method: "projects.open", params: { id: project.id } })).data;
  workspace.openPath = null;
  workspace.mode = "view";
  workspace.project = opened;
}

function commands(keep: (command: Command) => boolean = () => true, group?: string): Entry[] {
  return listCommands()
    .filter(keep)
    .map((c) => {
      const category = c.category ?? AREAS[c.id.split(".")[0] ?? ""];
      return {
        id: `command:${c.id}`,
        label: c.title,
        keys: c.keys,
        // "Git: commit" names its category already.
        category: category && !/^[\w ]+: /.test(c.title) ? category : undefined,
        keywords: [...(c.keywords ?? []), ...(category ? [category] : [])],
        group,
        run: c.run,
      };
    });
}

async function files(transport: Transport, workspace: Target, project: Project, group?: string): Promise<Entry[]> {
  const open = (path: string, at?: TextSpot) => {
    // Settings over the files makes way, also for the file already open, and the file gets the focus Settings had.
    const covered = settingsWindow.open;
    settingsWindow.close(false);
    // The window keeps the project's Code out of sight until asked: the file brings it up.
    showCode(workspace);
    // Picking the file already shown keeps its preview tab, as Enter in the tree does.
    if (workspace.openPath === path) tabs.current?.makePermanent(path);
    // An open file comes back in the mode its tab had; a new one keeps
    // the current mode, so going to a file while editing keeps editing.
    workspace.openFile(path, modeOf(path, workspace.mode), at);
    if (covered) void focusOpenFile(workspace.mode === "edit");
  };
  return (await projectFiles(transport, project.id)).map((path) => ({
    id: `file:${path}`,
    label: path,
    group,
    run: () => open(path),
    openAt: (spot) => open(path, spot),
  }));
}

async function projects(transport: Transport, workspace: Target, group?: string): Promise<Entry[]> {
  return [
    ...(await transport.call({ method: "projects.list" })).data.map((p) => ({
      id: `project:${p.id}`,
      label: p.name,
      detail: p.root,
      group,
      run: () => openProject(transport, workspace, p),
    })),
    // A folder that is not a project yet; the open project stays until the new one opens.
    { id: "palette.open_folder", label: "Open a folder…", group, run: openAnotherFolder },
  ];
}

export function source(mode: PaletteMode, transport: Transport, workspace: Target): Source {
  switch (mode) {
    case "search": {
      const project = workspace.project;
      const what = project ? "files" : "projects";
      const extras = project ? searchExtras() : null;
      return {
        name: "Search or run",
        placeholder: `Search ${what}, or type > for commands`,
        empty: `No matching ${what} or commands`,
        limit: 10,
        prefix: true,
        lines: project !== null,
        forText: extras?.forText,
        entries: async () => [
          ...(extras?.entries() ?? []),
          ...(project
            ? await files(transport, workspace, project, "Files")
            : await projects(transport, workspace, "Projects")),
          ...commands(undefined, "Commands"),
          ...(project ? await extCommands(transport, workspace, project, "Commands") : []),
        ],
        // The tasks that need the person lead an empty query: the palette is where to go next (design-leads 6A).
        idle: (entries) => [
          ...entries
            .filter((e) => e.group === "Tasks" && e.detail === "Needs you")
            // Under the Needs you heading, the row does not say it again.
            .map(({ detail: _said, ...e }) => ({ ...e, group: "Needs you" })),
          ...idleRows(entries, recentIds(), project ? SUGGESTED.map((id) => `command:${id}`) : null).filter(
            (e) => !(e.group === "Recent" && e.detail === "Needs you" && e.id.startsWith("task:")),
          ),
        ],
      };
    }
    case "commands":
      return {
        name: "Commands",
        placeholder: "Type a command",
        empty: "No matching commands",
        limit: 200,
        entries: async () => [
          ...commands(),
          ...(workspace.project ? await extCommands(transport, workspace, workspace.project) : []),
        ],
      };
    case "shortcuts":
      return {
        name: "Keyboard shortcuts",
        placeholder: "Search keyboard shortcuts",
        empty: "No matching shortcuts",
        limit: 200,
        entries: () => commands((c) => c.keys !== undefined),
      };
    case "files": {
      const project = workspace.project;
      return {
        name: "Files",
        placeholder: project ? `Go to file in ${project.name}` : "Open a project first",
        empty: "No matching files",
        limit: 50,
        lines: true,
        entries: async () => (project ? files(transport, workspace, project) : []),
        // With nothing opened lately, an empty query ranks every file as usual.
        idle:
          project && recentFiles(project.id).length > 0
            ? (entries) =>
                recentFirst(recentFileEntries(project.id, entries, workspace.openPath), entries, 50) ??
                entries.slice(0, 50)
            : undefined,
      };
    }
    case "recent": {
      const project = workspace.project;
      return {
        name: "Recent files",
        placeholder: project ? `Recent files in ${project.name}` : "Open a project first",
        empty: "No recent files",
        limit: 50,
        lines: true,
        entries: async () =>
          project ? recentFileEntries(project.id, await files(transport, workspace, project), workspace.openPath) : [],
        idle: (entries) => entries,
      };
    }
    case "list":
      return palette.list ?? { name: "List", placeholder: "", empty: "Nothing to show", limit: 0, entries: () => [] };
    case "projects":
      return {
        name: "Projects",
        placeholder: "Switch to project",
        empty: "No matching projects",
        limit: 200,
        entries: () => projects(transport, workspace),
      };
  }
}
