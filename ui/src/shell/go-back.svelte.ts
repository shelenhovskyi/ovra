// Go back and Go forward in the window (./view-history.ts): Cmd+[ and Cmd+]
// (Ctrl off Apple keyboards), a mouse's side buttons and a two-finger swipe
// on a trackpad. Over the open file the buttons and the swipe walk the
// file's places instead (editor/navigation.svelte.ts); in the editor Cmd+[
// and Cmd+] indent, as in other editors.

import { untrack } from "svelte";
import { FILE_AREA } from "../editor/navigation.svelte";
import { registerBoardCommand } from "../keys/board-commands";
import { listCommands } from "../keys/commands";
import type { ProjectId } from "../lib/protocol";
import { type Direction, Swipe, scrollsSideways, type View, ViewHistory } from "./view-history";
import type { Workspace } from "./workspace.svelte";

/** A mouse's back and forward buttons. */
const BUTTONS: Record<number, Direction> = { 3: "back", 4: "forward" };

/** The swipe under way, for the arrow at the window's edge; null while none runs or there is nowhere to go. */
export const swipeHint = $state<{ now: { direction: Direction; amount: number } | null }>({ now: null });

export type GoBackHost = {
  /** Whether `view` can still be shown: its project is open and its task not archived. */
  shows(view: View): boolean;
  /** Makes `project` the window's project; `arrive` shows the place there in the same step (`showProject`). */
  showProject(project: ProjectId, arrive: () => void): Promise<void>;
};

/** The window's place now, or null on the start screen. */
function viewOf(workspace: Workspace): View | null {
  const project = workspace.project?.id;
  if (!project) return null;
  const sheet = workspace.place.sheet;
  const { open, tab, scope } = workspace.side;
  return {
    project,
    selected: workspace.selected,
    sheet: sheet?.kind === "earlier" || sheet?.kind === "view" ? sheet : null,
    side: open ? { tab, scope } : null,
  };
}

/** Records the window's places and goes back and forward through them; returns a function that stops. */
export function registerGoBack(workspace: Workspace, host: GoBackHost, target: Window = window): () => void {
  const history = new ViewHistory();
  /** Going back or forward is under way: what the window passes through is not a place of its own. */
  let moving = false;
  let queued = false;
  const record = () => {
    queued = false;
    const view = viewOf(workspace);
    if (view && !moving) history.visit(view);
  };
  const stop = $effect.root(() => {
    $effect(() => {
      void viewOf(workspace);
      // After the window's own follow-ups (a sheet becomes a task in the centre): one place for one move.
      untrack(() => {
        if (queued) return;
        queued = true;
        queueMicrotask(record);
      });
    });
  });

  const go = async (direction: Direction): Promise<void> => {
    const view = history.go(direction, host.shows);
    if (!view) return;
    moving = true;
    try {
      const arrive = () => {
        workspace.selected = view.selected;
        workspace.place.sheet = view.sheet;
        workspace.back = null;
        workspace.setSide(view.side ? { open: true, ...view.side } : { open: false });
      };
      if (view.project !== workspace.project?.id) await host.showProject(view.project, arrive);
      else arrive();
      // The window's follow-ups run, then the place it settled on is the current one.
      await new Promise<void>((resolve) => queueMicrotask(resolve));
      await new Promise<void>((resolve) => setTimeout(resolve));
    } finally {
      moving = false;
      const now = viewOf(workspace);
      if (now) history.replace(now);
    }
  };
  /** Behind a modal (Settings, the palette) the window does not move. */
  const blocked = () => !!target.document.querySelector("[aria-modal='true'], dialog:modal");
  /** Over the open file, its own places; elsewhere the window's. */
  const goFrom = (from: EventTarget | null, direction: Direction) => {
    if (from instanceof Element && from.closest(FILE_AREA)) {
      const id = direction === "back" ? "editor.go_back" : "editor.go_forward";
      void listCommands()
        .find((c) => c.id === id)
        ?.run();
    } else void go(direction);
  };

  // The buttons also mean the browser's Back and Forward in a browser tab: never that.
  const onButton = (event: MouseEvent): void => {
    const direction = BUTTONS[event.button];
    if (!direction) return;
    event.preventDefault();
    if (event.type === "mouseup" && !blocked()) goFrom(event.target, direction);
  };
  const swipe = new Swipe();
  let hintTimer: ReturnType<typeof setTimeout> | undefined;
  const onWheel = (event: WheelEvent): void => {
    if (blocked()) return;
    const from = event.target instanceof Element ? event.target : null;
    const { go: direction, ours } = swipe.wheel(event, (dx) => scrollsSideways(from, dx));
    // Ours, the page does not scroll sideways, and a browser tab does not swipe to its own last page.
    if (ours) event.preventDefault();
    const progress = swipe.progress;
    const inFile = !!from?.closest(FILE_AREA);
    swipeHint.now = progress && (inFile || history.can(progress.direction, host.shows)) ? progress : null;
    clearTimeout(hintTimer);
    if (swipeHint.now) hintTimer = setTimeout(() => (swipeHint.now = null), 250);
    if (direction) goFrom(from, direction);
  };
  target.addEventListener("mousedown", onButton);
  target.addEventListener("mouseup", onButton);
  target.addEventListener("wheel", onWheel, { passive: false });
  const off = [
    registerBoardCommand("go.back", () => go("back")),
    registerBoardCommand("go.forward", () => go("forward")),
  ];
  return () => {
    stop();
    clearTimeout(hintTimer);
    swipeHint.now = null;
    target.removeEventListener("mousedown", onButton);
    target.removeEventListener("mouseup", onButton);
    target.removeEventListener("wheel", onWheel);
    for (const unregister of off) unregister();
  };
}
