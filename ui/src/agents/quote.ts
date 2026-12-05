// Reply to an earlier passage (owner, 2026-12-04, variant B): the person
// picks a message, one list item of it or selected words, and the reply
// goes to the agent with that passage first as a Markdown quote. The agent
// reads exactly what is answered; the sent bubble shows the quote, and a
// press on it finds the passage again in the conversation.

import { scrollBehavior } from "../kit/motion";

/** A quote longer than this is cut: enough for the agent to know the passage, not a copy of it. */
export const QUOTE_MAX = 200;

/** `text` on one line, cut to `QUOTE_MAX` with an ellipsis. */
export function clipQuote(text: string): string {
  const line = text.replace(/\s+/g, " ").trim();
  return line.length > QUOTE_MAX ? `${line.slice(0, QUOTE_MAX - 1).trimEnd()}…` : line;
}

/** What the agent gets: the quote as a Markdown quote, a blank line, then the reply. */
export function withQuote(quote: string | null, body: string): string {
  return quote ? `> ${clipQuote(quote)}\n\n${body}` : body;
}

/** A sent message split back into its quote and the reply; `quote` is null when it starts with none. */
export function splitQuote(text: string): { quote: string | null; rest: string } {
  const found = /^> ([^\n]+)\n\n([\s\S]*\S[\s\S]*)$/.exec(text);
  return found ? { quote: found[1] ?? "", rest: found[2] ?? "" } : { quote: null, rest: text };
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
  for (const line of text.split("\n")) {
    const quote = /^> (.+)$/.exec(line)?.[1];
    if (quote !== undefined) {
      if (current) out.push(current);
      current = { quote: quote.trim(), answer: "" };
    } else if (current) current.answer += `${line}\n`;
  }
  if (current) out.push(current);
  return out.map((pair) => ({ quote: pair.quote, answer: pair.answer.trim() }));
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
