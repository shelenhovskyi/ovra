// An agent's report in the shape its role prompt asks for (agents/roles/answers.md,
// "How to write what the person reads"): the result first, then `## Needs you`, `## Ready
// to start`, one `##` section per area and reference tables last. The UI
// shows each section as a heading and one line that opens to the rest, with
// Needs you open; any other answer stays plain Markdown.

import type { AgentMessage } from "../lib/protocol";
import { type ListItem, listItems, plain } from "./items";
import { quotedAnswers, quotes } from "./quote";

/** Sections whose name marks an answer as such a report. */
/** A Needs you section that says nothing waits. */
const NOTHING = /^(?:nothing|no (?:decision|action|question)s?\b|none\b)/i;
const MARKS = /^(needs you|ready to start|status)$/i;
const STATUS = /^status$/i;
/** A `## Status` line, a list item or not: its words, after `done:`, `failed:` or `waiting:` when it says. */
const STATUS_LINE = /^ {0,3}(?:[-*+][ \t]+)?(?:(done|failed|waiting):[ \t]*)?(\S.*)$/i;
/** The longest line a chip holds: longer, the Status reads as prose. */
const STATUS_CHARS = 120;
/** A line no chip can hold: a heading, a table row, a fence, a quote. */
const NOT_CHIP = /^ {0,3}(#|\||```|~~~|>)/;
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

/** One line of `## Status`, shown as a chip: done, failed, waiting, or a plain line that says neither. */
export interface StatusItem {
  kind: "done" | "failed" | "waiting" | "note";
  text: string;
}

export interface Report {
  /** Everything before the first section (a `## Summary` joins it): the result. */
  intro: string;
  /** The `## Status` lines, as chips under the result's first paragraph; none without that section. */
  status: StatusItem[];
  sections: Section[];
}

/**
 * `text` as a report, or null when it is not one. `asks` are what the agent
 * asked the person on Ovra's own cards (its board questions, its settings
 * requests, the sites its browser waits to open): a Needs you item that says
 * one of them again is left out, and the section with it when none is left,
 * so one ask shows once, with its buttons (glossary, "Say each thing once").
 * With `anyHeads` two `##` sections of any name make a report too.
 */
export function reportSections(text: string, asks: readonly string[] = [], anyHeads = false): Report | null {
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
  // A status answer of the Coordinator's is a report by its `##` groups alone (`anyHeads`): two make it one.
  if (!heads.some((h) => MARKS.test(h.title)) && !(anyHeads && heads.length >= 2)) return null;
  const first = heads[0]?.at ?? lines.length;
  let intro = lines.slice(0, first).join("\n").trim();
  const sections: Section[] = [];
  const status: StatusItem[] = [];
  heads.forEach((head, n) => {
    const body = lines
      .slice(head.at + 1, heads[n + 1]?.at ?? lines.length)
      .join("\n")
      .trim();
    if (/^summary$/i.test(head.title)) {
      intro = [intro, body].filter(Boolean).join("\n\n");
      return;
    }
    if (STATUS.test(head.title)) {
      const items = statusItems(body);
      // Lines in another shape stay a section of their own, as the agent wrote them.
      if (items) {
        status.push(...items);
        return;
      }
    }
    const needs = /^needs you$/i.test(head.title);
    // "Nothing needs a decision. Two things to be aware…": no ask, so no Needs you; its words join the result.
    if (needs && NOTHING.test(body)) {
      intro = [intro, body].filter(Boolean).join("\n\n");
      return;
    }
    const kept = needs ? withoutAsked(body, asks) : body;
    if (kept === "") return;
    sections.push({ title: head.title, ...lineOf(kept, needs ? "question" : "item"), text: kept, needs });
  });
  return { intro, status, sections };
}

/**
 * The lines of a `## Status` body as chips: each line one, `done:`, `failed:`
 * and `waiting:` marking its kind (agents also write "- working: …" or plain
 * items; owner, 2026-12-06: a heavy "Status · 5 items" row each turn was
 * noise). Null for a body with a table, a quote or a heading, or a line too
 * long for a chip: that stays a section as the agent wrote it.
 */
function statusItems(body: string): StatusItem[] | null {
  const lines = body.split("\n").filter((l) => l.trim() !== "");
  if (lines.length === 0 || lines.some((l) => NOT_CHIP.test(l) || l.trim().length > STATUS_CHARS)) return null;
  return lines.map((line) => {
    const match = STATUS_LINE.exec(line);
    const kind = (match?.[1] ?? "note").toLowerCase() as StatusItem["kind"];
    return { kind, text: (match?.[2] ?? line).trim() };
  });
}

/**
 * The result split for a report with status chips: its first paragraph
 * says it in one line, the rest folds under Details.
 */
export function introParts(intro: string): { first: string; rest: string } {
  const at = intro.search(/\n[ \t]*\n/);
  if (at < 0) return { first: intro, rest: "" };
  return { first: intro.slice(0, at).trim(), rest: intro.slice(at).trim() };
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
  // Top-level items only: a sub-point (a decision's options) is part of its item.
  const indents = lines.filter((l) => ITEM.test(l)).map((l) => l.length - l.trimStart().length);
  const items = indents.filter((n) => n === Math.min(...indents)).length;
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
  const questions = needsQuestions(text);
  // A blank line after each quote, or the answer would join it.
  return questions ? `${questions.map((q) => `> ${q}`).join("\n\n\n")}\n\n` : null;
}

/** What an answer's Needs you asks, one plain line per question; null without a Needs you. */
export function needsQuestions(text: string): string[] | null {
  const needs = reportSections(text)?.sections.find((s) => s.needs);
  if (!needs) return null;
  const lines = needs.text.split("\n");
  const asked = lines.flatMap((line) => {
    // Top-level items only: a sub-point is part of its question.
    const item = /^(?:[-*+]|\d{1,3}[.)])[ \t]+(\S.*)$/.exec(line)?.[1];
    return item ? [plain(item.replace(TODO, ""))] : [];
  });
  // Without a list the section is one question in prose, without the lead's own count of what waits.
  if (asked.length > 0) return asked;
  return [plain(lines.filter((l) => l.trim() && !/^ {0,3}#/.test(l) && !STILL_WAITING.test(l)).join(" "))];
}

/**
 * Whether an answer has a Needs you: it asks there, new questions or only `Still waiting: N earlier.`
 * when the person asked what waits (agents/roles/answers.md). The questions that wait on the board are
 * drawn under it then, so what it says waits is right below it.
 */
export function asksAgain(text: string): boolean {
  return reportSections(text)?.sections.some((s) => s.needs) ?? false;
}

/**
 * The line a lead opens its Needs you with when earlier questions still wait (agents/roles/answers.md,
 * core board.rs `still_waiting`): it asks nothing, so it is never part of a question.
 */
const STILL_WAITING = /^\s*still waiting:/i;
/** A question mark in any script (core board.rs `asks`). */
const ASKS = /[?\uff1f\u061f]/;

/** One request under Needs you, as a card: a title line, the rest as details. */
export interface NeedsItem {
  /** Its number as the section shows it, from 1. */
  n: number;
  /** The first sentence, plain: the card's one line. */
  title: string;
  /** The rest of the item, as Markdown (more sentences, its sub-points). */
  details: string;
  /** The whole item, plain: what an answer quotes. */
  text: string;
  /** A step only the person's hands can do (`todo:`): Done and Do it for me, not a question. */
  todo: boolean;
  /** A decision's options (2 to 4 sub-items of a question), as buttons; none for an open question. */
  options: NeedsOption[];
  /** The person may pick several of the options (the item's first line ends in `(pick any)`). */
  several: boolean;
}

/** One option of a Needs you decision. */
interface NeedsOption {
  label: string;
  recommended: boolean;
}

/** The `todo:` mark that opens a step for the person (agents/roles/answers.md). */
const TODO = /^todo:[ \t]*/i;
/** The mark that ends the option the agent recommends. */
const RECOMMENDED = /[ \t]*\(recommended\)[.]?$/i;
/** The mark that ends a decision's first line when several options may be picked (core board.rs `PICK_ANY`). */
const PICK_ANY = /[ \t]*\(pick any\)[.]?$/i;
/** A list item's words, without its bullet or number. */
const LIST_ITEM = /^(?:[-*+]|\d{1,3}[.)])[ \t]+(\S.*)$/;

/**
 * The options under an item: its sub-items, when there are 2 to 4 of them
 * and its first line `head` asks a question, one ends in `(recommended)` or
 * several may be picked; otherwise they are details (core board.rs
 * `asked_item`, cases in `needs_you_cases.json`). `more` is what the item
 * holds under its first line, its indent taken off.
 */
function optionsOf(head: string, more: string[], several: boolean): { options: NeedsOption[]; rest: string[] } {
  const subs = more.flatMap((line) => {
    const words = LIST_ITEM.exec(line)?.[1];
    return words ? [plain(words)] : [];
  });
  const decision = several || ASKS.test(head) || subs.some((s) => RECOMMENDED.test(s));
  if (subs.length < 2 || subs.length > 4 || !decision) return { options: [], rest: more };
  const options = subs.map((s) => ({ label: s.replace(RECOMMENDED, ""), recommended: RECOMMENDED.test(s) }));
  return { options, rest: more.filter((line) => !LIST_ITEM.test(line)) };
}

/** The end of a first sentence: a stop, question or exclamation mark before a space. */
const SENTENCE = /^(.+?[.?!:])\s+(\S[\s\S]*)$/;
/** A title longer than this keeps going under the details. */
const TITLE_CHARS = 120;

/**
 * The top-level items of a Needs you section as cards, or none when it is
 * not a list and asks a question (one question in prose stays as the agent
 * wrote it; prose that asks nothing is one step). A `###`
 * label (who answers) does not stop the list; a line after an item that is
 * not indented joins it, as Markdown would.
 */
export function needsItems(body: string): NeedsItem[] {
  const items: { head: string; more: string[] }[] = [];
  for (const line of body.split("\n")) {
    const top = LIST_ITEM.exec(line)?.[1];
    if (top !== undefined) items.push({ head: top, more: [] });
    else if (/^ {0,3}#{1,6}[ \t]/.test(line) || line.trim() === "") items.at(-1)?.more.push("");
    // Words before the first item are the section's own line.
    else if (items.length > 0) items.at(-1)?.more.push(line.replace(/^ {2,4}/, ""));
  }
  // Prose that asks nothing is one step for the person, never a question without a way to answer it
  // (owner, 2026-12-10); core board.rs `needs_items` gives its board question Done and Do it for me.
  if (items.length === 0) {
    const prose = body
      .split("\n")
      .filter((l) => l.trim() && !STILL_WAITING.test(l) && !/^ {0,3}#{1,6}[ \t]/.test(l))
      .join("\n")
      .trim();
    if (prose && !ASKS.test(prose))
      items.push({ head: `todo: ${prose.split("\n")[0]}`, more: prose.split("\n").slice(1) });
  }
  return items.map((item, i) => {
    const todo = TODO.test(item.head);
    const marked = !todo && PICK_ANY.test(plain(item.head));
    const { options, rest } = todo ? { options: [], rest: item.more } : optionsOf(item.head, item.more, marked);
    // An option with the separator in it could not be told apart in the answer: one pick then (core `asked_item`).
    const several = marked && options.length > 0 && !options.some((o) => o.label.includes(";"));
    item.more = rest;
    const head = plain(item.head.replace(TODO, "")).replace(PICK_ANY, "");
    const split = SENTENCE.exec(head);
    // A lead-in that ends in a colon ("Still waiting:") says nothing alone: the card's title is the whole line then.
    const cut = split?.[1] ?? "";
    const title = split && cut.length <= TITLE_CHARS && !cut.endsWith(":") ? cut : head;
    const after = split && title !== head ? (split[2] ?? "") : "";
    const text = [head, plain(item.more.join(" "))].filter(Boolean).join(" ");
    // A line that is only a lead-in ("Still waiting:") takes the words under it into its title.
    if (head.endsWith(":")) return { n: i + 1, title: text, details: "", text, todo, options, several };
    const details = [after, item.more.join("\n").trim()].filter(Boolean).join("\n\n");
    return { n: i + 1, title, details, text, todo, options, several };
  });
}

/** Words too common to tell two asks apart, and the words every permission ask uses. */
const COMMON = new Set(
  "about after allow allowed http https approve adding again asked before could from have into just like list need needs once only page please should site that their them then there these this through want what when which will with would your".split(
    " ",
  ),
);

/** The words of `text` that tell what it is about, in any script: lower case, four letters or more, hosts kept whole. */
function askWords(text: string): Set<string> {
  const words = text
    .toLowerCase()
    // Letters of any script: a Ukrainian card and its ask must meet as English ones do.
    .split(/[^\p{L}\p{N}.-]+/u)
    .map((w) => w.replace(/^[.-]+|[.-]+$/g, ""));
  return new Set(words.filter((w) => w.length >= 4 && !COMMON.has(w)));
}

/** A host name in a set of words: it has a dot and ends in letters. */
const isHost = (word: string) => /^[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z]{2,}$/.test(word);

/**
 * Whether a Needs you item says `ask` again: it names a host the ask names,
 * or most of its words (two at least) are the ask's.
 */
function repeatsAsk(item: string, ask: string): boolean {
  const mine = askWords(item);
  const theirs = askWords(ask);
  const shared = [...mine].filter((w) => theirs.has(w));
  if (shared.some(isHost)) return true;
  return shared.length >= 2 && shared.length >= mine.size * 0.6;
}

/** A Needs you body without the list items that say one of `asks` again; "" when no item is left. */
function withoutAsked(body: string, asks: readonly string[]): string {
  if (asks.length === 0) return body;
  const items = needsItems(body);
  if (items.length === 0) return asks.some((ask) => repeatsAsk(plain(body), ask)) ? "" : body;
  const gone = new Set(items.filter((item) => asks.some((ask) => repeatsAsk(item.text, ask))).map((item) => item.n));
  if (gone.size === 0) return body;
  if (gone.size === items.length) return "";
  // Each top-level item with the lines under it; words before the first stay.
  let n = 0;
  const kept: string[] = [];
  for (const line of body.split("\n")) {
    if (/^(?:[-*+]|\d{1,3}[.)])[ \t]+\S/.test(line)) n++;
    if (!gone.has(n)) kept.push(line);
  }
  return kept.join("\n").trim();
}

/**
 * Whether an answer opens with its result as a paragraph and goes on past
 * it (at least two more blocks, or a heading), so the result stands a step
 * above the rest (owner picked "quiet accent", 2026-12-08). Read from the
 * text, not the rendered blocks, so a report looks the same while it
 * streams as plain text and once it is drawn as sections.
 */
export function leadsWithResult(text: string): boolean {
  const blocks = text
    .replace(/^ {0,3}(`{3,}|~{3,})[^\n]*\n[\s\S]*?(?:^ {0,3}\1[^\n]*$|(?![\s\S]))/gm, "```")
    .trim()
    .split(/\n[ \t]*\n/);
  if (blocks.length < 2 || /^\s*(?:[#>|]|```|~~~|[-*+][ \t]|\d{1,3}[.)][ \t])/.test(blocks[0] ?? "")) return false;
  return blocks.length >= 3 || /^ {0,3}#{1,6}\s/m.test(blocks.slice(1).join("\n"));
}

/**
 * The person's messages in `messages` that only carry answers given on a report's Needs you cards
 * (each card's quote with its answer under it, `NeedsCards`), every one a press or a short line to a
 * card of the agent's answer just before: that card shows the answer already, so the message shows nothing more
 * (owner, 2026-12-08). The agent still gets it whole.
 */
export function cardAnswersOnly(messages: readonly AgentMessage[]): Set<AgentMessage> {
  const out = new Set<AgentMessage>();
  let items: NeedsItem[] = [];
  for (const m of messages) {
    if (m.kind === "assistant_text" && !m.parent) {
      const needs = reportSections(m.text)?.sections.find((s) => s.needs);
      items = needs ? needsItems(needs.text) : [];
      continue;
    }
    if (m.kind !== "user_text" || m.from !== "person" || items.length === 0) continue;
    if (!m.text.trimStart().startsWith("> ")) continue;
    const pairs = quotedAnswers(m.text);
    // A press or a short answer only: longer words of the person's stay their message, the chip cuts them.
    const short = (answer: string) => answer !== "" && !answer.includes("\n") && answer.length <= 80;
    if (pairs.length > 0 && pairs.every((p) => short(p.answer) && items.some((item) => quotes(p.quote, item.text))))
      out.add(m);
  }
  return out;
}
