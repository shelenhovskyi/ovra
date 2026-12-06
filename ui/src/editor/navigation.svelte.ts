// Go back and Go forward in the window: the shown file and mode come from the
// workspace, the cursor from the focused group's editor (`noteCursor`), each
// into the open project's history (./navigation.ts), kept in memory.

import type { EditorState } from "@codemirror/state";
import { untrack } from "svelte";
import { registerCommand } from "../keys/commands";
import { isApple } from "../keys/shortcut";
import type { ProjectId } from "../lib/protocol";
import type { Workspace } from "../shell/workspace.svelte";
import { NavigationHistory, type Place } from "./navigation";

/**
 * VS Code's keys: Ctrl+- and Ctrl+Shift+- on Apple keyboards (Cmd+- zooms
 * out there), Alt+Left and Alt+Right elsewhere, which the editor leaves to
 * these commands (buffers.svelte.ts). A browser tab's Back and Forward are
 * the same keys, so headless mode needs no stand-ins.
 */
export const BACK_KEYS = isApple() ? "Ctrl+-" : "Alt+ArrowLeft";
export const FORWARD_KEYS = isApple() ? "Ctrl+Shift+-" : "Alt+ArrowRight";

/** Where the editor's cursor goes: the open project's history, in the window registered last. */
let report: ((place: Place, edited: boolean) => void) | null = null;

/** The cursor in `path`, from the focused group's editor: on every change, and when it shows a buffer. */
export function noteCursor(path: string, state: EditorState, edited: boolean): void {
  const head = state.selection.main.head;
  const line = state.doc.lineAt(head);
  report?.({ path, mode: "edit", line: line.number, column: head - line.from }, edited);
}

type Target = Pick<Workspace, "project" | "openPath" | "mode" | "reveal" | "openFile">;

/** Shows `place` in the focused group, reopening its tab if it was closed, with the cursor where it was. */
function show(workspace: Target, place: Place): void {
  const { path, mode, line, column = 0 } = place;
  if (mode === "edit" && line !== undefined) workspace.openFile(path, "edit", { line, from: column, to: column });
  else workspace.openFile(path, mode);
}

/**
 * Where the file's places are: over it a mouse's side buttons and a swipe go
 * back and forward through them, elsewhere through the window's places
 * (shell/go-back.svelte.ts).
 */
export const FILE_AREA = "#ovra-tabpanel";

/** Records the places the window shows and registers Go back and Go forward in files; returns a function that stops. */
export function registerNavigation(workspace: Target): () => void {
  const histories = new Map<ProjectId, NavigationHistory>();
  /** The open project's history; null on the start screen. */
  let active: NavigationHistory | null = null;
  const visit = (place: Place, edited: boolean) => active?.visit(place, edited);
  report = visit;
  const stop = $effect.root(() => {
    $effect(() => {
      const project = workspace.project?.id;
      const path = workspace.openPath;
      const mode = workspace.mode;
      // A spot asked for in the file (a search result, a definition): the place is there.
      const spot = workspace.reveal;
      untrack(() => {
        active = project ? (histories.get(project) ?? new NavigationHistory()) : null;
        if (project && active) histories.set(project, active);
        if (!path) return;
        if (spot?.path === path) active?.arrive({ path, mode, line: spot.line, column: spot.from });
        else active?.visit({ path, mode });
      });
    });
  });
  const go = (direction: "back" | "forward") => () => {
    const place = direction === "back" ? active?.back() : active?.forward();
    if (place) show(workspace, place);
  };
  const back = go("back");
  const forward = go("forward");
  const unregister = [
    registerCommand({
      id: "editor.go_back",
      title: "Go back in files",
      keys: BACK_KEYS,
      keywords: ["navigate", "previous location", "history"],
      run: back,
    }),
    registerCommand({
      id: "editor.go_forward",
      title: "Go forward in files",
      keys: FORWARD_KEYS,
      keywords: ["navigate", "next location", "history"],
      run: forward,
    }),
  ];
  return () => {
    stop();
    if (report === visit) report = null;
    for (const off of unregister) off();
  };
}
