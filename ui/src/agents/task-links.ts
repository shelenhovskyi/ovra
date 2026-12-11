// A task the Coordinator names by its title in quotes («Share hub», "Share
// hub") becomes a link to that task, with a dot while it works (owner picked
// "folded report", 2026-12-09). Only titles of the project's own tasks link,
// matched whole; everything else stays as written.

/** A task a title in a message may name. */
export interface NamedTask {
  id: string;
  works: boolean;
}

/** The scheme of a task link: `onlink` gets `task:<id>`. */
export const TASK_LINK = "task:";

/** A title in quotes: guillemets, typographic or straight double quotes. */
const QUOTED = /«([^«»\n]{2,120})»|“([^“”\n]{2,120})”|"([^"\n]{2,120})"/g;

/**
 * The key of `tasks` that `title` names: the title as listed, else the one that differs only in letter case
 * (owner, 2026-12-11: a sentence starting with the task "gather facts" in capitals was no link). Null for none.
 */
function keyOf(tasks: ReadonlyMap<string, unknown>, title: string): string | null {
  if (tasks.has(title)) return title;
  const lower = title.toLocaleLowerCase();
  for (const key of tasks.keys()) if (key.toLocaleLowerCase() === lower) return key;
  return null;
}

/** The titles of `tasks` that `text` names in quotes, each once, as listed, in the order it names them. */
export function namedTitles(text: string, tasks: ReadonlyMap<string, unknown>): string[] {
  const out = new Set<string>();
  for (const match of text.matchAll(QUOTED)) {
    const key = keyOf(tasks, (match[1] ?? match[2] ?? match[3] ?? "").trim());
    if (key !== null) out.add(key);
  }
  return [...out];
}

/** Turns the quoted titles under `root` that name one of `tasks` into links to it. */
export function linkTasks(root: HTMLElement, tasks: ReadonlyMap<string, NamedTask>): void {
  // Links made before keep up with their task: its dot comes and goes.
  for (const link of root.querySelectorAll<HTMLAnchorElement>("a.task")) {
    const id = link.getAttribute("href")?.slice(TASK_LINK.length);
    link.classList.toggle(
      "works",
      [...tasks.values()].some((t) => t.id === id && t.works),
    );
  }
  if (tasks.size === 0) return;
  const walker = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const found: Text[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node as Text;
    // A link in a link would follow the inner one; code is the agent's own words.
    if (text.parentElement?.closest("a, code, pre, button")) continue;
    if (/[«“"]/.test(text.data)) found.push(text);
  }
  for (const text of found) split(text, tasks);
}

function split(text: Text, tasks: ReadonlyMap<string, NamedTask>): void {
  const doc = text.ownerDocument;
  const parts: (string | Node)[] = [];
  let at = 0;
  for (const match of text.data.matchAll(QUOTED)) {
    const title = match[1] ?? match[2] ?? match[3] ?? "";
    const key = keyOf(tasks, title.trim());
    const task = key === null ? undefined : tasks.get(key);
    if (!task) continue;
    const start = (match.index ?? 0) + 1;
    parts.push(text.data.slice(at, start));
    const link = doc.createElement("a");
    link.className = task.works ? "task works" : "task";
    link.setAttribute("href", `${TASK_LINK}${task.id}`);
    link.append(title);
    parts.push(link);
    at = start + title.length;
  }
  if (parts.length === 0) return;
  parts.push(text.data.slice(at));
  text.replaceWith(...parts);
}
