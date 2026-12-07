// The web pages a task made or changed, for its Preview without a dev server
// (`servers.page`): its review items' `.html` and `.htm` files, each in the
// copy that has it now. A kept copy's files are in the project; a discarded
// one's are gone.

import type { SessionId } from "../lib/protocol";
import type { ReviewItem } from "../lib/protocol/review";

/** A page and where it is: a part's copy (`work_dir`), else the project (null). */
export type TaskPage = { path: string; work_dir: SessionId | null };

export function isPage(path: string): boolean {
  return /\.html?$/i.test(path) && !path.split("/").some((part) => part.startsWith("."));
}

/** The pages of `task`'s sessions, an `index.html` first, then by path; each path once, the latest item's. */
export function taskPages(task: readonly SessionId[], items: readonly ReviewItem[]): TaskPage[] {
  const byPath = new Map<string, TaskPage>();
  for (const item of items) {
    if (!task.includes(item.session) || item.state === "rejected") continue;
    const work_dir = item.mode === "isolated" && item.state !== "approved" ? item.session : null;
    for (const file of item.files) {
      if (file.kind === "deleted" || !isPage(file.path)) continue;
      byPath.set(file.path, { path: file.path, work_dir });
    }
  }
  const index = (p: TaskPage) => (/(^|\/)index\.html?$/i.test(p.path) ? 0 : 1);
  return [...byPath.values()].sort((a, b) => index(a) - index(b) || a.path.localeCompare(b.path));
}

/** What a task's reply box takes for an element the person pointed at on a page (HostFrame's Point at). */
export function pointedWords(where: string, pick: { selector?: unknown; text?: unknown }): string {
  const selector = typeof pick.selector === "string" ? pick.selector.slice(0, 300) : "";
  const text = typeof pick.text === "string" ? pick.text.replace(/\s+/g, " ").slice(0, 120) : "";
  return `On the page ${where}, this element: \`${selector}\`${text ? ` ("${text}")` : ""}\n`;
}
