// Copying from a conversation (task or Coordinator): what the person
// selected, or one whole message, as formatted text (HTML for apps that keep
// formatting, plain text for the rest) or as Markdown source.
//
// The page's own markup is not what goes out: labels only a screen reader
// hears ("Coordinator", "You: "), buttons (but a task line's title,
// `data-copy-text`) and glyphs stay behind, and so do
// the page's classes and colours (WebKit would copy the dark theme's text
// colour into a mail). File chips go out as the path the agent wrote.

/** What never leaves the page with a copy: hidden labels, controls, decoration. */
const SKIP =
  '.visually-hidden, [data-copy-skip], [data-find-skip], [aria-hidden="true"], button:not([data-copy-text]), input, svg';
/** Elements kept in copied HTML, with the attributes each keeps. Anything else gives its content only. */
const KEEP: Record<string, readonly string[]> = {
  p: [],
  br: [],
  hr: [],
  h1: [],
  h2: [],
  h3: [],
  h4: [],
  h5: [],
  h6: [],
  strong: [],
  b: [],
  em: [],
  i: [],
  del: [],
  code: [],
  pre: [],
  blockquote: [],
  ul: [],
  ol: ["start"],
  li: [],
  a: ["href"],
  table: [],
  thead: [],
  tbody: [],
  tr: [],
  th: ["align"],
  td: ["align"],
};
/** Elements that start a line of their own in text and Markdown. */
const BLOCK = new Set([
  "p",
  "div",
  "section",
  "article",
  "li",
  "ol",
  "ul",
  "pre",
  "blockquote",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "table",
  "tr",
  "hr",
  "details",
  "summary",
]);

/** What a copy puts on the clipboard: formatted (HTML with plain text beside it), or Markdown only. */
export type Copied = { html: string; text: string } | { markdown: string };

/** `node`'s content without what `SKIP` names: a copy to read from, the page untouched. */
export function copyable(node: Node): DocumentFragment {
  const doc = node.ownerDocument ?? document;
  const out = doc.createDocumentFragment();
  // A message's own list item gives its content: a lone item would paste as a list of one.
  if (node instanceof Element && node.localName === "li") out.append(...node.cloneNode(true).childNodes);
  else out.append(node.cloneNode(true));
  for (const el of out.querySelectorAll(SKIP)) el.remove();
  // A closed fold gives its line, not what it hides (a step's output, the steps of a burst).
  for (const fold of out.querySelectorAll("details:not([open])")) {
    for (const child of [...fold.childNodes])
      if (!(child instanceof Element && child.localName === "summary")) child.remove();
  }
  // A file chip is the path the agent wrote, not its short name.
  for (const chip of out.querySelectorAll("a.file, span.file")) {
    const code = doc.createElement("code");
    code.textContent = chip.getAttribute("title") ?? chip.textContent ?? "";
    chip.replaceWith(code);
  }
  // The page nests an agent's headings under its own (markdown.ts); a copy has its levels back.
  for (const heading of out.querySelectorAll("h4, h5, h6")) {
    const level = /\bmd-h(\d)\b/.exec(heading.className)?.[1];
    if (!level) continue;
    const back = doc.createElement(`h${level}`);
    back.append(...heading.childNodes);
    heading.replaceWith(back);
  }
  return out;
}

/** The selection's content in `root`, cleaned (`copyable`); null when nothing of `root` is selected. */
export function selectedIn(root: HTMLElement, selection: Selection | null): DocumentFragment | null {
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  if (!root.contains(range.commonAncestorContainer)) return null;
  const holder =
    range.commonAncestorContainer instanceof Element
      ? range.commonAncestorContainer
      : range.commonAncestorContainer.parentElement;
  // Words within one run of text, or within code (a block's line, an inline span), are only those
  // characters: wrapped in their element they would paste with its marks (`code` as backticks or
  // quotes in a Markdown-aware app, a heading as "##"), which the selection on screen does not show.
  const oneRun = range.startContainer === range.endContainer && range.startContainer.nodeType === Node.TEXT_NODE;
  if (oneRun || holder?.closest("pre, code")) {
    const plain = root.ownerDocument.createDocumentFragment();
    const words = root.ownerDocument.createElement("span");
    // Code and the person's own lines keep their line breaks and spaces; elsewhere a break in the source is a space.
    if (holder?.closest("pre, [data-copy-pre]")) words.dataset.copyPre = "";
    words.append(range.toString());
    plain.append(words);
    return plain;
  }
  const fragment = range.cloneContents();
  // A selection across a whole list item, heading or quote keeps that element, so it copies as one.
  const wrap = holder?.closest("h1, h2, h3, h4, h5, h6, blockquote, [data-copy-pre]");
  if (wrap && root.contains(wrap) && !wrap.contains(root)) {
    const outer = wrap.cloneNode(false);
    outer.appendChild(fragment);
    return copyable(outer);
  }
  return copyable(fragment);
}

/** Clean HTML of `node`: only plain formatting tags, no classes, styles or ids. */
export function htmlOf(node: Node): string {
  const doc = node.ownerDocument ?? document;
  const box = doc.createElement("div");
  box.append(node.cloneNode(true));
  // The person's own lines keep their line breaks, as their bubble shows them.
  for (const kept of box.querySelectorAll("[data-copy-pre]")) {
    const lines = (kept.textContent ?? "").split("\n");
    kept.replaceChildren(...lines.flatMap((line, n) => (n === 0 ? [line] : [doc.createElement("br"), line])));
  }
  strip(box);
  // Svelte's markers and any other comments stay on the page.
  const walker = doc.createTreeWalker(box, NodeFilter.SHOW_COMMENT);
  const comments: Node[] = [];
  while (walker.nextNode()) comments.push(walker.currentNode);
  for (const comment of comments) comment.parentNode?.removeChild(comment);
  return box.innerHTML.trim();
}

function strip(parent: Element): void {
  for (const child of [...parent.children]) {
    strip(child);
    const keep = KEEP[child.localName];
    if (!keep) {
      // A frame or a span gives its content; a block-level one keeps its line as a paragraph.
      if (
        BLOCK.has(child.localName) &&
        !child.querySelector("p, ul, ol, pre, table, blockquote, h1, h2, h3, h4, h5, h6")
      ) {
        const p = child.ownerDocument.createElement("p");
        p.append(...child.childNodes);
        child.replaceWith(p);
      } else child.replaceWith(...child.childNodes);
      continue;
    }
    for (const attr of [...child.attributes]) {
      if (!keep.includes(attr.name)) child.removeAttribute(attr.name);
    }
  }
}

/** `node` as plain text: blocks on lines of their own, list items marked, no Markdown marks. */
export function textOf(node: Node): string {
  return tidy(walk(node, false, ""));
}

/** `node` as Markdown: what the agent would have written for it. */
export function markdownOf(node: Node): string {
  return tidy(walk(node, true, ""));
}

/** Blank lines at most one in a row, no space at line ends, none at either end. */
function tidy(text: string): string {
  return text
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .replace(/^\n+|\s+$/g, "");
}

/** Text of `node`; `md` adds Markdown marks; `indent` goes before each line of a nested block. */
function walk(node: Node, md: boolean, indent: string): string {
  if (node.nodeType === Node.TEXT_NODE) {
    // Line breaks in the source are spaces on screen (white-space: pre-wrap bubbles keep theirs).
    const value = node.textContent ?? "";
    const pre = node.parentElement?.closest("pre, [data-copy-pre]");
    return pre ? value : value.replace(/\s+/g, " ");
  }
  const inner = () => [...node.childNodes].map((c) => walk(c, md, indent)).join("");
  if (node instanceof DocumentFragment) return inner();
  if (!(node instanceof Element)) return "";
  const name = node.localName;
  switch (name) {
    case "br":
      return `\n${indent}`;
    case "hr":
      return md ? "\n\n---\n\n" : "\n\n";
    case "strong":
    case "b":
      return md ? mark("**", inner()) : inner();
    case "em":
    case "i":
      return md ? mark("_", inner()) : inner();
    case "del":
      return md ? mark("~~", inner()) : inner();
    case "code":
      if (node.parentElement?.localName === "pre") return node.textContent ?? "";
      return md ? codeSpan(node.textContent ?? "") : (node.textContent ?? "");
    case "a": {
      const href = node.getAttribute("href") ?? "";
      const text = inner();
      if (!md || !href || href === text.trim()) return text;
      return `[${text}](${href})`;
    }
    case "pre": {
      const code = (node.textContent ?? "").replace(/\n$/, "");
      if (!md) return `\n\n${code}\n\n`;
      const lang = /language-([\w+#.-]+)/.exec(node.querySelector("code")?.className ?? "")?.[1] ?? "";
      const fence = "`".repeat(Math.max(3, longestRun(code, "`") + 1));
      return `\n\n${fence}${lang}\n${code}\n${fence}\n\n`;
    }
    case "h1":
    case "h2":
    case "h3":
    case "h4":
    case "h5":
    case "h6":
      return `\n\n${md ? `${"#".repeat(Number(name[1]))} ` : ""}${inner().trim()}\n\n`;
    case "blockquote": {
      const body = tidy(inner());
      return `\n\n${body
        .split("\n")
        .map((line) => (line ? `> ${line}` : ">"))
        .join("\n")}\n\n`;
    }
    case "ul":
    case "ol": {
      const start = Number(node.getAttribute("start") ?? "1") || 1;
      const items = [...node.children].filter((c) => c.localName === "li");
      const lines = items.map((li, n) => {
        const bullet = name === "ol" ? `${start + n}. ` : md ? "- " : "• ";
        const pad = " ".repeat(bullet.length);
        let body = tidy([...li.childNodes].map((c) => walk(c, md, "")).join(""));
        // A tight item (no paragraphs of its own) keeps its nested list right under it.
        if (!li.querySelector(":scope > p")) body = body.replace(/\n\n+/g, "\n");
        return `${bullet}${body.replace(/\n/g, `\n${pad}`)}`;
      });
      return `\n\n${lines.join("\n")}\n\n`;
    }
    case "table":
      return `\n\n${table(node, md)}\n\n`;
    default:
      if (BLOCK.has(name)) return `\n\n${inner().trim()}\n\n`;
      return inner();
  }
}

/** `**text**` with the spaces at its ends kept outside, as Markdown wants. */
function mark(marker: string, text: string): string {
  const match = /^(\s*)(.*?)(\s*)$/s.exec(text);
  if (!match?.[2]) return text;
  return `${match[1]}${marker}${match[2]}${marker}${match[3]}`;
}

function codeSpan(text: string): string {
  const ticks = "`".repeat(longestRun(text, "`") + 1);
  const pad = text.startsWith("`") || text.endsWith("`") ? " " : "";
  return `${ticks}${pad}${text}${pad}${ticks}`;
}

function longestRun(text: string, char: string): number {
  let best = 0;
  let run = 0;
  for (const c of text) {
    run = c === char ? run + 1 : 0;
    best = Math.max(best, run);
  }
  return best;
}

function table(node: Element, md: boolean): string {
  const rows = [...node.querySelectorAll("tr")].map((tr) =>
    [...tr.children].map((cell) => walk(cell, md, "").replace(/\s+/g, " ").trim().replace(/\|/g, "\\|")),
  );
  if (rows.length === 0) return "";
  if (!md) return rows.map((r) => r.join("\t")).join("\n");
  const width = Math.max(...rows.map((r) => r.length));
  const line = (r: string[]) => `| ${Array.from({ length: width }, (_, i) => r[i] ?? "").join(" | ")} |`;
  const [head, ...rest] = rows;
  return [line(head ?? []), `|${" --- |".repeat(width)}`, ...rest.map(line)].join("\n");
}

/** Puts `what` on the clipboard: HTML and plain text together, or Markdown as plain text. */
export async function writeClipboard(what: Copied): Promise<void> {
  const board = navigator.clipboard;
  if (!board) throw new Error("No clipboard here");
  if ("markdown" in what) return board.writeText(what.markdown);
  if (typeof ClipboardItem !== "undefined" && typeof board.write === "function") {
    try {
      await board.write([
        new ClipboardItem({
          "text/html": new Blob([what.html], { type: "text/html" }),
          "text/plain": new Blob([what.text], { type: "text/plain" }),
        }),
      ]);
      return;
    } catch {
      // A browser that writes no HTML still takes the words.
    }
  }
  return board.writeText(what.text);
}

/** The formatted copy of `node`'s cleaned content: HTML and the plain text beside it. */
export function formatted(fragment: Node): { html: string; text: string } {
  return { html: htmlOf(fragment), text: textOf(fragment) };
}

/**
 * Mod+C and the system's Copy inside `root`: the selection goes out cleaned,
 * as HTML and plain text. Text fields and the editor keep their own copy.
 */
export function cleanCopies(root: HTMLElement): () => void {
  const oncopy = (event: ClipboardEvent) => {
    if (!event.clipboardData) return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest("input, textarea, [contenteditable]:not([contenteditable=false])")) return;
    const picked = selectedIn(root, root.ownerDocument.getSelection());
    if (!picked) return;
    const { html, text } = formatted(picked);
    if (!text) return;
    event.clipboardData.setData("text/html", html);
    event.clipboardData.setData("text/plain", text);
    event.preventDefault();
  };
  root.addEventListener("copy", oncopy);
  return () => root.removeEventListener("copy", oncopy);
}
