// An agent's report in the shape its role prompt asks for (agents/roles/answers.md,
// "How to write what the person reads"): the result first, then `## Needs you`, `## Ready
// to start`, one `##` section per area and reference tables last. The UI
// shows each section as a heading and one line that opens to the rest, with
// Needs you open; any other answer stays plain Markdown.

import { type ListItem, listItems, plain } from "./items";

/** Sections whose name marks an answer as such a report. */
const MARKS = /^(needs you|ready to start)$/i;
const H2 = /^ {0,3}## +(.+?)(?:\s+#+)?\s*$/;
const FENCE = /^ {0,3}(```|~~~)/;
const READY = /^ready to start$/i;
const ITEM = /^ {0,3}(?:[-*+]|\d{1,3}[.)])[ \t]+\S/;
const ROW = /^ {0,3}\|/;

export interface Section {
  title: string;
  /** What the section says in one line: the agent's own first line, else a count. */
  line: string;
  /** The rest, as Markdown. */
  body: string;
  /** The whole section under its heading, as Markdown. */
  text: string;
  /** Needs you: it waits for the person, so it opens by itself and is the one warm thing. */
  needs: boolean;
}

export interface Report {
  /** Everything before the first section (a `## Summary` joins it): the result. */
  intro: string;
  sections: Section[];
}

/** `text` as a report, or null when it is not one. */
export function reportSections(text: string): Report | null {
  const lines = text.split(/\r?\n/);
  const heads: { at: number; title: string }[] = [];
  let fence: string | null = null;
  lines.forEach((line, at) => {
    const mark = FENCE.exec(line)?.[1];
    if (mark && (fence === null || mark === fence)) fence = fence === null ? mark : null;
    else if (fence === null) {
      const title = H2.exec(line)?.[1];
      if (title) heads.push({ at, title });
    }
  });
  if (!heads.some((h) => MARKS.test(h.title))) return null;
  const first = heads[0]?.at ?? lines.length;
  let intro = lines.slice(0, first).join("\n").trim();
  const sections: Section[] = [];
  heads.forEach((head, n) => {
    const body = lines
      .slice(head.at + 1, heads[n + 1]?.at ?? lines.length)
      .join("\n")
      .trim();
    if (/^summary$/i.test(head.title)) {
      intro = [intro, body].filter(Boolean).join("\n\n");
      return;
    }
    const needs = /^needs you$/i.test(head.title);
    sections.push({ title: head.title, ...lineOf(body, needs ? "question" : "item"), text: body, needs });
  });
  return { intro, sections };
}

/** A line that starts a block of its own: a heading, quote, table, fence or list item. */
const BLOCK = /^ {0,3}(#{1,6}[ \t]|>|\||```|~~~|[-*+][ \t]|\d{1,3}[.)][ \t])/;
/** The longest first paragraph that still reads as one line. */
const LINE_CHARS = 160;

/** The body's own first paragraph when it is short plain text, else a count of what it holds. */
function lineOf(body: string, noun: string): { line: string; body: string } {
  const lines = body.split("\n");
  let end = 0;
  while (end < lines.length && (lines[end] ?? "").trim() !== "" && !BLOCK.test(lines[end] ?? "")) end++;
  const first = lines
    .slice(0, end)
    .map((l) => l.trim())
    .join(" ");
  if (first !== "" && first.length <= LINE_CHARS) return { line: first, body: lines.slice(end).join("\n").trim() };
  const items = lines.filter((l) => ITEM.test(l)).length;
  // A table's rows, without its head and the line under it.
  const rows = Math.max(0, lines.filter((l) => ROW.test(l)).length - 2);
  const count =
    items > 0 ? `${items} ${noun}${items === 1 ? "" : "s"}` : rows > 0 ? `${rows} ${rows === 1 ? "row" : "rows"}` : "";
  return { line: count, body };
}

/**
 * The items under a report's `## Ready to start`, numbered as the section
 * shows them, one or more; none when `text` is no report or has no such
 * section. Bullets count as numbered in their order.
 */
export function readyItems(text: string): ListItem[] {
  const ready = reportSections(text)?.sections.find((s) => READY.test(s.title));
  if (!ready) return [];
  let n = 0;
  const numbered = ready.text.split("\n").map((line) => line.replace(/^[-*+][ \t]+(?=\S)/, () => `${++n}. `));
  return listItems(numbered.join("\n"), 1);
}

/**
 * The reply that answers a report's Needs you: each question quoted, with
 * room under it for the person's answer. Null when there is no such section.
 */
export function answerScaffold(text: string): string | null {
  const needs = reportSections(text)?.sections.find((s) => s.needs);
  if (!needs) return null;
  const lines = needs.text.split("\n");
  const asked = lines.flatMap((line) => {
    // Top-level items only: a sub-point is part of its question.
    const item = /^(?:[-*+]|\d{1,3}[.)])[ \t]+(\S.*)$/.exec(line)?.[1];
    return item ? [plain(item)] : [];
  });
  // Without a list the section is one question in prose.
  const questions = asked.length > 0 ? asked : [plain(lines.filter((l) => l.trim() && !/^ {0,3}#/.test(l)).join(" "))];
  // A blank line after each quote, or the answer would join it.
  return `${questions.map((q) => `> ${q}`).join("\n\n\n")}\n\n`;
}
