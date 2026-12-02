// The activity log as a Markdown file for a record someone else keeps
// (LAW-7): every entry of the project, oldest first, each with when, who,
// what and why, as the log view says it. Ovra's own log stays as it is; the
// file is a copy.

import type { AuditEntry, ProjectId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { describe, when } from "./describe";
import { PAGE } from "./trail.svelte";

/** Every entry of `project`, oldest first, read a page at a time. */
export async function wholeLog(transport: Transport, project: ProjectId): Promise<AuditEntry[]> {
  const out: AuditEntry[] = [];
  let after: number | undefined;
  for (;;) {
    const page = await transport.call({
      method: "audit.list",
      params: { project, order: "oldest_first", limit: PAGE, ...(after === undefined ? {} : { after }) },
    });
    out.push(...page.data);
    const last = page.data.at(-1);
    if (page.data.length < PAGE || !last) return out;
    after = last.seq;
  }
}

/** A fence longer than any run of backticks in `text`, so the text cannot close it. */
function fenced(text: string): string {
  const longest = Math.max(2, ...[...text.matchAll(/`+/g)].map((m) => m[0].length));
  const fence = "`".repeat(longest + 1);
  return `${fence}\n${text}\n${fence}`;
}

/** The file: a title, where and when it was saved, then one block per entry. */
export function logMarkdown(
  project: string,
  entries: readonly AuditEntry[],
  who: (session: SessionId) => string,
  at: Date,
): string {
  const count = entries.length === 1 ? "1 entry" : `${entries.length} entries`;
  const parts = [
    `# Activity log: ${project.replace(/\s+/g, " ").trim()}`,
    `_Saved from Ovra ${when(at.getTime())}: all ${count}, oldest first. Times are local. Ovra's own log only grows; this file is a copy._`,
  ];
  for (const entry of entries) {
    const said = describe(entry);
    const by = entry.session ? who(entry.session) : "Project";
    const lines = [`**${when(entry.at_ms)}** · ${by} · ${said.title}`, "", said.detail];
    if (said.input) lines.push("", fenced(said.input));
    if (said.raw) lines.push("", fenced(said.raw));
    parts.push(lines.join("\n"));
  }
  return `${parts.join("\n\n")}\n`;
}

/** "activity-log-2026-12-02.md": the name the save box starts with. */
export function logFileName(at: Date): string {
  return `activity-log-${when(at.getTime()).slice(0, 10)}.md`;
}
