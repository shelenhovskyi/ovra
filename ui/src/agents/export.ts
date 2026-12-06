// A conversation as Markdown, to copy or save ("Copy as Markdown", "Save as
// Markdown…" in More): who said what, in order, with the agents' answers as
// they wrote them. A burst of work is one line in italics ("Edited 3 files,
// ran 2 commands"), as in the conversation; tool output stays out.

import type { AgentMessage, MessageFrom } from "../lib/protocol";
import { isInterrupt, withoutEchoes } from "./errors";
import { burstLabel, burstLine, bursts, entries, notesLabel } from "./steps";

const FROM: Record<MessageFrom, string> = {
  person: "You",
  coordinator: "Coordinator",
  ovra: "Ovra",
  unknown: "Sender not recorded",
};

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

/** A task's messages as blocks: what people and agents said, each burst of work as one line. */
export function taskBlocks(messages: AgentMessage[], agent: string): Said[] {
  const shown = withoutEchoes(messages).filter((m) => m.kind !== "started" && m.kind !== "turn_end");
  const out: Said[] = [];
  for (const entry of bursts(entries(shown))) {
    if (entry.kind === "burst") {
      out.push({ who: "", text: `_${burstLine(entry)}_` });
      continue;
    }
    if (entry.kind === "steps") {
      out.push({ who: "", text: `_${burstLabel(entry.steps)}_` });
      continue;
    }
    if (entry.kind === "answer") {
      out.push({ who: "You", text: entry.question ? `> ${entry.question}\n\n${entry.text}` : entry.text });
      continue;
    }
    if (entry.kind === "notes") {
      out.push({ who: "", text: `_Ovra: ${notesLabel(entry.notes)}_` });
      continue;
    }
    const message = entry.message;
    const sub = "parent" in message && message.parent ? "Subagent " : "";
    if (message.kind === "user_text") out.push({ who: FROM[message.from], text: message.text });
    else if (message.kind === "assistant_text") out.push({ who: `${sub}${agent}`, text: message.text });
    else if (isInterrupt(message)) out.push({ who: "", text: "_You interrupted this turn._" });
    else if (message.kind === "error") out.push({ who: "Error", text: message.message });
    else if (message.kind === "compacted")
      out.push({ who: "", text: `---\n\n_${agent} summarized the conversation above._` });
    else if (message.kind === "cleared") out.push({ who: "", text: "---\n\n_New conversation._" });
  }
  return out;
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
