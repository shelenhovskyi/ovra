// Which dev server the side's Preview should show next: the one the person
// pressed "Open preview" for, or the one an agent asked to show
// (`open_in_ui`, `orchestration.show` with a server). Preview takes it once.
//
// An agent never moves the person: its server opens beside the task only
// while the person looks at that task, and never takes the focus (as the
// review inbox once did); otherwise the task's "Open preview" line waits.

import type { CoreEvent, SessionId } from "../lib/protocol";
import type { ServerId } from "../lib/protocol/servers";
import type { Selected, Side, Workspace } from "../shell/workspace.svelte";
import { isPage } from "./pages";

export const previewWish = $state<{
  session: SessionId | null;
  server: ServerId | null;
}>({
  session: null,
  server: null,
});

/** Asks the Preview of `session` to show `server` (any of its ready ones when null). */
export function wantPreview(session: SessionId, server: ServerId | null): void {
  previewWish.session = session;
  previewWish.server = server;
}

/** The server Preview of `session` should show now, taken once; `undefined` when nothing is asked for it. */
export function takeWish(session: SessionId): ServerId | null | undefined {
  if (previewWish.session !== session) return undefined;
  const server = previewWish.server;
  previewWish.session = null;
  previewWish.server = null;
  return server;
}

/** The servers an agent opened the side for already: each opens it once, then its line waits in the task. */
const opened = new Set<ServerId>();

/**
 * What an agent's `orchestration.show` of a server does to the side: the patch that opens a closed side on the
 * task's Preview, nothing more when Preview shows already, or null when the person looks elsewhere (another
 * project, another task, another tab of the side) or this server opened it once already.
 */
export function shownServer(
  event: CoreEvent,
  project: string | null,
  selected: Selected,
  side: Side,
): Partial<Side> | null {
  if (event.type !== "orchestration.show" || event.data.target.kind !== "server") return null;
  const { id, session } = event.data.target;
  if (event.data.project !== project || session !== selected) return null;
  if (side.open && side.tab === "preview" && side.scope === "task") {
    wantPreview(session, id);
    return {};
  }
  if (side.open || opened.has(id)) return null;
  opened.add(id);
  wantPreview(session, id);
  return { open: true, tab: "preview", scope: "task", width: "side" };
}

/** Where {@link pageWish} names the project's own Preview, not a task's. */
export const PROJECT = "";

/** The page Preview of a task should show next: one its agent asked to show, or one the person opened. */
export const pageWish = $state<{ session: SessionId | null; path: string | null; work_dir: SessionId | null }>({
  session: null,
  path: null,
  work_dir: null,
});

/** The page `session`'s Preview should show now, taken once; null when none is asked for it. */
export function takePage(session: SessionId): { path: string; work_dir: SessionId | null } | null {
  if (pageWish.session !== session || pageWish.path === null) return null;
  const page = { path: pageWish.path, work_dir: pageWish.work_dir };
  pageWish.session = null;
  pageWish.path = null;
  pageWish.work_dir = null;
  return page;
}

/**
 * Opens `path` (an `.html` or `.htm` file, relative to the project) in Preview beside task `task`, which the centre
 * then shows: from the copy of `work_dir` (a part of the task), else from the project. Without a task, in the
 * project's Preview. The person's own press, from any panel.
 */
export function openInPreview(
  workspace: Workspace,
  task: SessionId | null,
  path: string,
  work_dir: SessionId | null = null,
): void {
  pageWish.session = task ?? PROJECT;
  pageWish.path = path;
  pageWish.work_dir = work_dir;
  if (task && workspace.selected !== task) workspace.openTask(task);
  workspace.setSide({ open: true, tab: "preview", scope: task ? "task" : "project" });
}

/** The pages an agent opened the side for already: each opens it once. */
const openedPages = new Set<string>();

/**
 * What an agent's `orchestration.show` of a page does to the side, as {@link shownServer} for a server: the page
 * shows in the Preview of the task the person looks at when the agent is that task or one of its parts (`task`).
 */
export function shownPage(
  event: CoreEvent,
  project: string | null,
  task: readonly SessionId[],
  side: Side,
): Partial<Side> | null {
  if (event.type !== "orchestration.show" || event.data.target.kind !== "page") return null;
  const { path, session } = event.data.target;
  const lead = task[0];
  if (event.data.project !== project || lead === undefined || !task.includes(session) || !isPage(path)) return null;
  const wish = () => {
    pageWish.session = lead;
    pageWish.path = path;
    pageWish.work_dir = session;
  };
  if (side.open && side.tab === "preview" && side.scope === "task") {
    wish();
    return {};
  }
  const key = `${session}\n${path}`;
  if (side.open || openedPages.has(key)) return null;
  openedPages.add(key);
  wish();
  return { open: true, tab: "preview", scope: "task", width: "side" };
}

/**
 * What the Coordinator's `SHOW` of a project page does to the side: the person asked it to show the page, so while
 * they look at the Coordinator conversation of that project, the side opens (or turns) to the project's Preview with
 * the page; elsewhere nothing moves.
 */
export function shownProjectPage(event: CoreEvent, project: string | null, selected: Selected): Partial<Side> | null {
  if (event.type !== "orchestration.show" || event.data.target.kind !== "project_page") return null;
  const { path } = event.data.target;
  if (event.data.project !== project || selected !== "coordinator" || !isPage(path)) return null;
  pageWish.session = PROJECT;
  pageWish.path = path;
  pageWish.work_dir = null;
  return { open: true, tab: "preview", scope: "project", width: "side" };
}
