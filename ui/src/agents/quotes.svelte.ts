// Someone else's words in a message (owner picked C, 2026-12-08): a long
// paste from another app goes into the sentence as one pill, "Tetiana Buian ·
// 3 lines", like a file (inline.ts). The words wait here, by box, until the
// message goes; the agent gets them inside <quote from="…">…</quote>, so it
// reads them as passed on, not as the person's own instructions. The sent
// message shows the pill again, and a press opens the words.

import { freeLabel, pillForms } from "./inline";

/** A quote in a box: its pill's name, who said it (null when unknown) and the words. */
export type Quote = { label: string; from: string | null; text: string };

/** A paste this long is a quote, not typing. */
const MIN_LINES = 3;
const MIN_CHARS = 300;

/** True when pasted `text` goes in as a quote pill. */
export function isQuoteSized(text: string): boolean {
  const body = text.trim();
  return body.split("\n").length >= MIN_LINES || body.length >= MIN_CHARS;
}

/**
 * Who wrote a pasted message, from a chat app's header line: Slack's
 * "Tetiana Buian  [2:07 PM]", Teams' "Tetiana Buian 2:07 PM", Telegram's
 * "Tetiana Buian, [08.12.2026 14:07]". Null when the first line is no header.
 */
export function quoteAuthor(text: string): string | null {
  const first = text.trim().split("\n", 1)[0]?.trim() ?? "";
  const header =
    /^(\p{L}[\p{L}\p{M}'’.\- ]{0,58}?)[,\s]+\[?(?:\d{1,2}[./]\d{1,2}[./]\d{2,4},?\s*)?\d{1,2}:\d{2}(?::\d{2})?(?:\s?[AaPp]\.?[Mm]\.?)?\]?$/u.exec(
      first,
    );
  return header?.[1]?.trim() || null;
}

/** The pill's name: "Tetiana Buian · 3 lines", or "Pasted text · 3 lines". */
export function quoteLabel(quote: { from: string | null; text: string }, taken: readonly string[]): string {
  const lines = quote.text.trim().split("\n").length;
  return freeLabel(`${quote.from ?? "Pasted text"} · ${lines} ${lines === 1 ? "line" : "lines"}`, taken);
}

/** A quote as the agent reads it. */
export function quoteBlock(quote: { from: string | null; text: string }): string {
  const from = quote.from ? ` from="${quote.from.replaceAll('"', "'")}"` : "";
  return `<quote${from}>\n${quote.text.trim()}\n</quote>`;
}

const BLOCK = /<quote(?: from="([^"]*)")?>\n([\s\S]*?)\n<\/quote>/g;

/** A sent text as words and quotes, in order. */
export function quoteParts(text: string): ({ text: string } | { quote: Omit<Quote, "label"> })[] {
  const parts: ({ text: string } | { quote: Omit<Quote, "label"> })[] = [];
  let at = 0;
  for (const m of text.matchAll(BLOCK)) {
    if (m.index > at) parts.push({ text: text.slice(at, m.index) });
    parts.push({ quote: { from: m[1] || null, text: m[2] ?? "" } });
    at = m.index + m[0].length;
  }
  if (at < text.length) parts.push({ text: text.slice(at) });
  return parts;
}

function load<T>(key: string): Record<string, T[]> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? "{}");
    return typeof value === "object" && value !== null ? (value as Record<string, T[]>) : {};
  } catch {
    return {};
  }
}

/** What waits in each box beside its words, kept across a restart with the box's draft. */
class Boxed<T> {
  #key: string;
  #by: Record<string, T[]>;

  constructor(key: string) {
    this.#key = key;
    this.#by = $state(load<T>(key));
  }

  of(target: string): T[] {
    return this.#by[target] ?? [];
  }

  set(target: string, items: T[]): void {
    if (items.length === 0) delete this.#by[target];
    else this.#by[target] = items;
    try {
      localStorage.setItem(this.#key, JSON.stringify(this.#by));
    } catch {
      // Private mode or full: they last as long as the window.
    }
  }
}

class Quotes extends Boxed<Quote> {
  /**
   * `text` as the agent gets it: each quote pill (its MARK, joiner and name,
   * as `pillText` wrote it) becomes its quote block on lines of its own.
   */
  expand(target: string, text: string): string {
    let out = text;
    for (const quote of this.of(target)) {
      const found = pillForms(quote.label).find((form) => out.includes(form));
      if (!found) continue;
      const at = out.indexOf(found);
      const before = out.slice(0, at).replace(/[ \t]+$/, "");
      const after = out.slice(at + found.length).replace(/^[ \t]+/, "");
      out = `${before}${before && !before.endsWith("\n") ? "\n" : ""}${quoteBlock(quote)}${after && !after.startsWith("\n") ? "\n" : ""}${after}`;
    }
    return out;
  }
}

export const quotes = new Quotes("ovra.quotes");

/**
 * Four or more files that came in at once (one drop or paste) stand in the
 * sentence as one pill, "6 files" (owner, 2026-12-08); the files stay the
 * box's chips, sent as usual. `keys` are the chips' keys.
 */
export type FileGroup = { label: string; keys: string[] };

/** From this many files at once, one pill. */
export const GROUP_MIN = 4;

/** "6 files", "1 file". */
export function groupLabel(count: number, taken: readonly string[]): string {
  return freeLabel(`${count} ${count === 1 ? "file" : "files"}`, taken);
}

/** True for a name `groupLabel` gives, as a sent message's pill is told apart. */
export function isGroupLabel(label: string): boolean {
  return /^\d+ files?( \d+)?$/.test(label);
}

export const fileGroups = new Boxed<FileGroup>("ovra.file-groups");
