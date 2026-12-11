// A conversation as Markdown, to copy or save ("Copy as Markdown", "Save as
// Markdown…" in More): who said what, in order, with the agents' answers as
// they wrote them. A burst of work is one line in italics ("Edited 3 files,
// ran 2 commands"), as in the conversation, with the commands it ran under it,
// and the person's `!` commands with how each ended; tool output stays out.

import type { AgentMessage, MessageFrom } from "../lib/protocol";
import { isInterrupt, withoutEchoes } from "./errors";
import { burstLabel, burstLine, bursts, entries, type Note, notesLabel, type Step } from "./steps";

/**
 * Who wrote what an agent was sent, by one rule for the conversation and its export: never "You" for
 * text the person did not write, and never "Coordinator" for an agent's: the protocol's `coordinator`
 * is the task's lead when `part` (a part with a lead), else an agent of another task that started this
 * one. The Coordinator is only the project's conversation (`docs/glossary.md`).
 */
export function senderOf(from: MessageFrom, part: boolean): string {
  switch (from) {
    case "person":
      return "You";
    case "coordinator":
      return part ? "Lead" : "Another task";
    case "ovra":
      return "Ovra";
    case "unknown":
      return "Sender not recorded";
  }
}

/** One block of a conversation: who, then what. */
export type Said = { who: string; text: string };

/** "2026-12-02 16:40", in local time. */
function stamp(at: Date): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())} ${two(at.getHours())}:${two(at.getMinutes())}`;
}

/** The document: a title, where it came from, then each block under its speaker in bold. */
export function markdownOf(title: string, from: string, blocks: Said[], at: Date): string {
  const parts = [
    `# ${title.replace(/\s+/g, " ").trim() || "Conversation"}`,
    `_${from}, saved from Ovra ${stamp(at)}._`,
  ];
  for (const block of blocks) {
    const text = block.text.trim();
    parts.push(block.who ? `**${block.who}**\n\n${text}` : text);
  }
  return `${parts.join("\n\n")}\n`;
}

/** A task's messages as blocks: what people and agents said, each burst of work as one line; `part`: a part with a lead. */
export function taskBlocks(messages: AgentMessage[], agent: string, part = false): Said[] {
  const shown = withoutEchoes(messages).filter((m) => m.kind !== "started" && m.kind !== "turn_end");
  const out: Said[] = [];
  for (const entry of bursts(entries(shown))) {
    if (entry.kind === "burst") {
      out.push({ who: "", text: `_${burstLine(entry)}_${ranBlock(entry.steps)}` });
      continue;
    }
    if (entry.kind === "steps") {
      out.push({ who: "", text: `_${burstLabel(entry.steps)}_${ranBlock(entry.steps)}` });
      continue;
    }
    if (entry.kind === "answer") {
      out.push({ who: "You", text: entry.question ? `> ${entry.question}\n\n${entry.text}` : entry.text });
      continue;
    }
    if (entry.kind === "notes") {
      const yours = personRuns(entry.notes);
      if (yours) out.push({ who: "You ran", text: yours });
      const rest = entry.notes.filter((n) => !isRunsNote(n));
      if (rest.length > 0) out.push({ who: "", text: `_Ovra: ${notesLabel(rest)}_` });
      continue;
    }
    const message = entry.message;
    const sub = "parent" in message && message.parent ? "Subagent " : "";
    if (message.kind === "user_text") out.push({ who: senderOf(message.from, part), text: message.text });
    else if (message.kind === "assistant_text") out.push({ who: `${sub}${agent}`, text: message.text });
    else if (isInterrupt(message)) out.push({ who: "", text: "_You interrupted this turn._" });
    else if (message.kind === "error") out.push({ who: "Error", text: message.message });
    else if (message.kind === "compacted")
      out.push({ who: "", text: `---\n\n_${agent} summarized the conversation above._` });
    else if (message.kind === "cleared") out.push({ who: "", text: "---\n\n_New conversation._" });
  }
  return out;
}

/** A fence longer than any run of backticks in `text`. */
function fence(text: string): string {
  const longest = Math.max(2, ...[...text.matchAll(/`+/g)].map((m) => m[0].length));
  return "`".repeat(longest + 1);
}

/** `text` in a console block. */
export function consoleBlock(text: string): string {
  const f = fence(text);
  return `${f}console\n${text}\n${f}`;
}

/** The commands an agent's steps ran, one `$` line each, `# failed` after one that failed; "" without any. */
function ranBlock(steps: readonly Step[]): string {
  const lines = steps.flatMap((s) => {
    const use = s.use;
    if (use?.call?.kind !== "execute") return [];
    const command = (use.call.command ?? "").replace(/\s*\n\s*/g, " ").trim();
    return command ? [`$ ${command}${s.result?.is_error ? "  # failed" : ""}`] : [];
  });
  return lines.length > 0 ? `\n\n${consoleBlock(lines.join("\n"))}` : "";
}

/** Ovra's note with the output of the person's `!` commands (`steps.ts`, the core's `shell::note`). */
const isRunsNote = (n: Note) => n.line.startsWith("Your command") || n.line.startsWith("Output of your");

/** The person's `!` commands in `notes` with how each ended (`$ ls` and `(exit code 0, 0.1 s)`), output left out; "" without any. */
function personRuns(notes: readonly Note[]): string {
  const lines = notes
    .filter(isRunsNote)
    .flatMap((n) => [...n.rest.matchAll(/^(\$ .*)\n(\(.*\))$/gm)].map((m) => `${m[1]}\n${m[2]}`));
  return lines.length > 0 ? consoleBlock(lines.join("\n")) : "";
}

/** A file name for `title`: its letters and digits joined by dashes, `.md` at the end. */
export function markdownFileName(title: string): string {
  const base = title
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 60)
    .replace(/-+$/, "");
  return `${base || "conversation"}.md`;
}
