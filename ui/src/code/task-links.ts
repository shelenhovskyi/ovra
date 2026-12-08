// A link in a task's answer stays in the task (docs/specs/redesign-board.md,
// K3): a file the task (or one of its parts) changed and has not kept yet
// opens on that file in its Code tab; a file already kept, or another file of
// the project, opens itself in the project's Code over the task, which Close
// goes back to (owner, 2026-12-06: "open the file, not the list"); a web page
// opens in the browser.

import { SvelteMap } from "svelte/reactivity";
import { chatLink } from "../agents/links";
import type { SessionId } from "../lib/protocol";
import type { TextSpot, Workspace } from "../shell/workspace.svelte";
import { showCode } from "./show";

/** Where a clicked link goes. */
export type TaskLink =
  | { kind: "web"; url: string }
  /** `session`: the task or part whose copy changed it. */
  | { kind: "changed"; path: string; session: SessionId }
  | { kind: "project"; path: string; line: number | null }
  /** A file outside the project, by its absolute path (agents/links.ts). */
  | { kind: "outside"; path: string; line: number | null }
  | null;

/**
 * `sessionRoot` is the absolute folder the task works in (its copy, or the
 * project itself), `changed` the project-relative paths the task and its
 * parts changed, by the session that changed each and whether it is kept.
 * A file the task did not change, or kept, is the same in the project, so
 * the project's own file stands in for it.
 */
export function taskLink(
  href: string,
  projectRoot: string | null,
  sessionRoot: string | null,
  changed: readonly Changed[],
): TaskLink {
  let link = chatLink(href, sessionRoot, sessionRoot);
  // From a task copy, an absolute link into the project's own checkout is a project file.
  if (link?.kind === "outside" && projectRoot && sessionRoot !== projectRoot)
    link = chatLink(href, projectRoot, projectRoot) ?? link;
  if (!link) return null;
  if (link.kind === "web" || link.kind === "outside") return link;
  const own = changed.find((c) => c.path === link.path && !c.kept);
  if (own) return { kind: "changed", path: link.path, session: own.session };
  return projectRoot ? { kind: "project", path: link.path, line: link.line } : null;
}

/** A file a task or a part changed: its project-relative path, whose copy, and whether its change is kept. */
export type Changed = { path: string; session: SessionId; kept: boolean };

/** The file each task's Code tab shows, by task: kept while the tab is away. */
export const taskFiles = new SvelteMap<SessionId, string>();

/**
 * Follows `link` from `session`'s answer. `openUrl` opens a web page; a file
 * opens in the task's Code tab or in the Code sheet over the task.
 */
export function followTaskLink(
  workspace: Workspace,
  session: SessionId,
  link: TaskLink,
  openUrl: (url: string) => void,
): void {
  // A file outside the project shows over the conversation (viewers/peek.svelte.ts).
  if (!link || link.kind === "outside") return;
  if (link.kind === "web") {
    openUrl(link.url);
    return;
  }
  if (link.kind === "changed") {
    // The part's copy has the file: its Code tab opens on it, beside the task.
    taskFiles.set(link.session, link.path);
    workspace.openSheet({
      kind: "task",
      session,
      tab: "code",
      ...(link.session !== session ? { part: link.session } : {}),
    });
    return;
  }
  const at: TextSpot | undefined = link.line ? { line: link.line, from: 0, to: 0 } : undefined;
  showCode(workspace, "files");
  workspace.openFile(link.path, "view", at);
}
