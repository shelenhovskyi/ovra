// Reply to an earlier passage (owner, 2026-12-04, variant B): the person
// picks a message, one list item of it or selected words, and the reply
// goes to the agent with that passage first as a Markdown quote. The agent
// reads exactly what is answered; the sent bubble shows the quote, and a
// press on it finds the passage again in the conversation. A passage the
// agent may no longer have (its context was compacted or started over below
// it) goes fuller, so the agent can read it again; the bubble stays short.

import { scrollBehavior } from "../kit/motion";

/** A quote longer than this is cut: enough for the agent to know the passage, not a copy of it. */
export const QUOTE_MAX = 200;

/** `text` on one line, cut to `QUOTE_MAX` with an ellipsis. */
export function clipQuote(text: string): string {
  const line = text.replace(/\s+/g, " ").trim();
  return line.length > QUOTE_MAX ? `${line.slice(0, QUOTE_MAX - 1).trimEnd()}…` : line;
}

/**
 * A passage the agent may no longer have is cut to this: about 300–500 tokens, the passage itself
 * for nearly every list item, selection or message, without making each reply a copy of the talk.
 */
export const FULLER_MAX = 1500;

/** `text` with its lines kept (blank runs as one), cut to `FULLER_MAX` with an ellipsis. */
export function fullerQuote(text: string): string {
  const lines = text
    .replace(/\r/g, "")
    .split("\n")
    .map((line) => line.trimEnd())
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  return lines.length > FULLER_MAX ? `${lines.slice(0, FULLER_MAX - 1).trimEnd()}…` : lines;
}

/**
 * What the agent gets: the quote as a Markdown quote, a blank line, then the reply. With `fuller`
 * (the passage, for an agent that may no longer have it) the quote is that passage, line by line.
 */
export function withQuote(quote: string | null, body: string, fuller: string | null = null): string {
  const passage = fuller ? fullerQuote(fuller) : "";
  if (passage)
    return `${passage
      .split("\n")
      .map((line) => (line ? `> ${line}` : ">"))
      .join("\n")}\n\n${body}`;
  return quote ? `> ${clipQuote(quote)}\n\n${body}` : body;
}

/**
 * A sent message split back into its quote and the reply; `quote` is null when it starts with none.
 * `quote` is the short line a bubble shows; `full` is all the quote said, several lines for a fuller one.
 */
export function splitQuote(text: string): { quote: string | null; full: string | null; rest: string } {
  const found = /^(> [^\n]+(?:\n>(?: [^\n]*)?)*)\n\n([\s\S]*\S[\s\S]*)$/.exec(text);
  if (!found) return { quote: null, full: null, rest: text };
  const full = (found[1] ?? "")
    .split("\n")
    .map((line) => line.replace(/^> ?/, ""))
    .join("\n");
  return { quote: clipQuote(full), full, rest: found[2] ?? "" };
}

/**
 * Whether the agent may no longer have the passage `quote` of `root`: a line that says its context
 * was compacted or started over (`data-forgets`) comes after the passage. False when it is not found.
 */
export function outOfContext(root: ParentNode, quote: string): boolean {
  const at = findQuoted(root, clipQuote(quote));
  if (!at) return false;
  return [...root.querySelectorAll("[data-forgets]")].some(
    (line) => at.compareDocumentPosition(line) & Node.DOCUMENT_POSITION_FOLLOWING,
  );
}

/** Words to compare by: spaces collapsed. */
function plain(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

/** What an agent's text says, for matching, without the reply buttons in it. */
function said(el: Element): string {
  const copy = el.cloneNode(true) as Element;
  for (const skip of copy.querySelectorAll("[data-find-skip]")) skip.remove();
  return plain(copy.textContent ?? "");
}

/**
 * The passage `quote` came from: the smallest block of an agent's text in
 * `root` that holds it, the latest one before `before` when there are several.
 */
export function findQuoted(root: ParentNode, quote: string, before?: Node): HTMLElement | null {
  const wanted = plain(quote.endsWith("…") ? quote.slice(0, -1) : quote);
  if (!wanted) return null;
  const texts = [...root.querySelectorAll<HTMLElement>('[data-testid="agent-text"]')].filter(
    (el) => !before || el.compareDocumentPosition(before) & Node.DOCUMENT_POSITION_FOLLOWING,
  );
  for (const text of texts.reverse()) {
    if (!said(text).includes(wanted)) continue;
    const blocks = [...text.querySelectorAll<HTMLElement>("li, p, td, pre, blockquote, h1, h2, h3, h4, h5, h6")];
    const block =
      blocks.find((b) => said(b).includes(wanted) && !b.querySelector("li, p")) ??
      blocks.find((b) => said(b).includes(wanted));
    return block ?? text;
  }
  return null;
}

/** Shows `el`: opens a folded section around it, scrolls it to the middle and marks it a moment. */
export function showQuoted(el: HTMLElement): void {
  for (let at: HTMLElement | null = el; at; at = at.parentElement)
    if (at.hidden && at.hasAttribute("data-find-reveal")) at.dispatchEvent(new CustomEvent("findreveal"));
  // The folded section opens on its next render.
  requestAnimationFrame(() => {
    el.scrollIntoView({ block: "center", behavior: scrollBehavior() });
    el.classList.remove("quoted-flash");
    void el.offsetWidth;
    el.classList.add("quoted-flash");
    el.addEventListener("animationend", () => el.classList.remove("quoted-flash"), { once: true });
  });
}

/** One quoted passage and the words that answer it. */
export type QuotedAnswer = { quote: string; answer: string };

/**
 * Every `> passage` of a sent message with the words under it, in order:
 * the answers to several Needs you cards go as one message of such pairs.
 * Empty when the message quotes nothing.
 */
export function quotedAnswers(text: string): QuotedAnswer[] {
  const out: QuotedAnswer[] = [];
  let current: QuotedAnswer | null = null;
  // The line before was a quote's: a next `>` line goes on with it (a fuller quote has several).
  let quoting = false;
  for (const line of text.split("\n")) {
    const quote = /^> (.+)$/.exec(line)?.[1];
    const more: RegExpExecArray | null = quoting && current ? /^>(?: (.*))?$/.exec(line) : null;
    if (more && current) current.quote += `\n${more[1] ?? ""}`;
    else if (quote !== undefined) {
      if (current) out.push(current);
      current = { quote: quote.trim(), answer: "" };
    } else if (current) current.answer += `${line}\n`;
    quoting = quote !== undefined || more !== null;
  }
  if (current) out.push(current);
  return out.map((pair) => ({ quote: pair.quote.trim(), answer: pair.answer.trim() }));
}

/** The pairs as one message: each passage quoted, its answer under it. */
export function withQuotes(pairs: QuotedAnswer[]): string {
  return pairs.map((pair) => withQuote(pair.quote, pair.answer)).join("\n\n");
}

/** Whether `quote` (perhaps cut with an ellipsis) quotes `passage`. */
export function quotes(quote: string, passage: string): boolean {
  const wanted = plain(quote.endsWith("…") ? quote.slice(0, -1) : quote);
  return wanted !== "" && plain(passage).startsWith(wanted);
}
