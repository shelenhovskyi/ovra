// A link in a task's answer stays in the task (docs/specs/redesign-board.md,
// K3): a file the task changed opens in its Code tab; another file of the
// project opens in the project's Code sheet over the task, which Close goes
// back to; a web page opens in the browser.

import { SvelteMap } from "svelte/reactivity";
import { chatLink } from "../agents/links";
import type { SessionId } from "../lib/protocol";
import type { TextSpot, Workspace } from "../shell/workspace.svelte";
import { showCode } from "./show";

/** Where a clicked link goes. */
export type TaskLink =
  | { kind: "web"; url: string }
  | { kind: "changed"; path: string }
  | { kind: "project"; path: string; line: number | null }
  | null;

/**
 * `sessionRoot` is the absolute folder the task works in (its copy, or the
 * project itself), `changed` the project-relative paths the task changed.
 * A file the task did not change is the same in its copy as in the project,
 * so the project's own file stands in for it.
 */
export function taskLink(
  href: string,
  projectRoot: string | null,
  sessionRoot: string | null,
  changed: readonly string[],
): TaskLink {
  const link = chatLink(href, sessionRoot, sessionRoot);
  if (!link) return null;
  if (link.kind === "web") return link;
  if (changed.includes(link.path)) return { kind: "changed", path: link.path };
  return projectRoot ? { kind: "project", path: link.path, line: link.line } : null;
}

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
  if (!link) return;
  if (link.kind === "web") {
    openUrl(link.url);
    return;
  }
  if (link.kind === "changed") {
    taskFiles.set(session, link.path);
    workspace.openSheet({ kind: "task", session, tab: "code" });
    return;
  }
  const at: TextSpot | undefined = link.line ? { line: link.line, from: 0, to: 0 } : undefined;
  showCode(workspace, "files");
  workspace.openFile(link.path, "view", at);
}
