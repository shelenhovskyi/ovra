// Markdown in what an agent says, as HTML the transcript can show. The text
// comes from the agent, so it is untrusted: micromark escapes raw HTML and
// drops unsafe URLs, and on top of that only an allowlist of tags and
// attributes survives. Images are never fetched: each becomes its alt text.

import { micromark } from "micromark";
import { gfm, gfmHtml } from "micromark-extension-gfm";
import { HIDDEN_WORD, maskSecretsIn } from "../kit/secrets";
import { frameCodeBlocks } from "../viewers/code-copy";

const TAGS = new Set([
  "p",
  "br",
  "hr",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "strong",
  "em",
  "del",
  "code",
  "pre",
  "blockquote",
  "ul",
  "ol",
  "li",
  "a",
  "table",
  "thead",
  "tbody",
  "tr",
  "th",
  "td",
  "input",
]);
const ATTRS: Record<string, readonly string[]> = {
  a: ["href"],
  code: ["class"],
  ol: ["start"],
  th: ["align"],
  td: ["align"],
  input: ["type", "checked", "disabled"],
};

const FENCE = /^ {0,3}(```|~~~)/;
const NUMBERED = /^ {0,3}(\d{1,3})([.)])[ \t]+\S/;
/** A line that starts a block of its own, so the line after it is no paragraph's next line. */
const BLOCK = /^ {0,3}(#|>|\||[-*+][ \t]|\d{1,9}[.)]([ \t]|$))/;

/**
 * Agents often start a numbered list right under a line of text, or in its
 * middle ("Next: 1. Fix the race\n2. Fix the test"). Markdown lets only a
 * list that starts at 1 break into a paragraph, so "2." and on would run
 * into the text as one block. This puts such a list on lines of its own,
 * its first item too, and leaves code blocks alone.
 */
export function tidyLists(text: string): string {
  const out: string[] = [];
  /** The lines of the paragraph being read, by their index in `out`; null outside one. */
  let para: number[] | null = null;
  /** A list item came since the last blank line: lines under it belong to it. */
  let inList = false;
  let fence: string | null = null;
  for (const line of text.split(/\r?\n/)) {
    const mark = FENCE.exec(line)?.[1];
    if (fence !== null || mark) {
      if (fence === null) fence = mark ?? null;
      else if (mark === fence) fence = null;
      para = null;
      inList = false;
      out.push(line);
      continue;
    }
    const numbered = NUMBERED.exec(line);
    if (numbered && numbered[1] !== "1" && para !== null) {
      // The item before it may sit inside the paragraph: it moves to a line of its own.
      const before = new RegExp(`(^|\\s)${Number(numbered[1]) - 1}\\${numbered[2]}[ \\t]+(?=\\S)`, "g");
      const at = [...para].reverse().find((i) => (out[i] ?? "").search(before) >= 0);
      if (at === undefined) out.push("");
      else {
        const text = out[at] ?? "";
        const found = [...text.matchAll(before)].at(-1);
        const cut = (found?.index ?? 0) + (found?.[1]?.length ?? 0);
        const head = text.slice(0, cut).trimEnd();
        out.splice(at, 1, ...(head ? [head, ""] : []), text.slice(cut));
      }
    }
    if (!line.trim()) {
      para = null;
      inList = false;
    } else if (BLOCK.test(line)) {
      para = null;
      inList = /^ {0,3}([-*+]|\d{1,9}[.)])/.test(line);
    } else if (!inList) {
      if (para === null) para = [];
      para.push(out.length);
    }
    out.push(line);
  }
  return out.join("\n");
}

/** Renders an agent's Markdown `text` to sanitized HTML. */
export function renderChat(text: string): string {
  const html = micromark(tidyLists(text), {
    extensions: [gfm()],
    htmlExtensions: [gfmHtml()],
  });
  const doc = new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");
  // Each pass looks only where micromark wrote its tag: most texts are plain
  // paragraphs, and every lookup walks the whole text (half of what drawing a
  // task's answers took).
  if (html.includes("<img")) {
    for (const img of doc.body.querySelectorAll("img")) {
      const alt = img.getAttribute("alt") ?? "";
      img.replaceWith(alt ? `[${alt}]` : "");
    }
  }
  clean(doc.body);
  if (/<h[1-6]/.test(html)) nestHeadings(doc.body);
  if (html.includes("<code")) fileChips(doc.body);
  if (html.includes("<a ")) ticketChips(doc.body);
  if (html.includes("<table")) frameTables(doc.body);
  if (html.includes("<pre")) frameCodeBlocks(doc.body);
  // Keys and access codes show as dots until pressed (kit/secrets.ts).
  maskSecretsIn(doc.body);
  return doc.body.innerHTML;
}

/** How many characters (text and HTML) the kept renders hold at most: about 4 MB. */
const KEPT_CHARS = 2_000_000;
/** Finished texts as rendered, the least recently used first. */
const kept = new Map<string, string>();
let keptChars = 0;

/**
 * `renderChat` for a finished text, kept: going back to a task shows its
 * answers without parsing them again (Markdown was a third of the time
 * a task took to open). Texts that still stream are not kept.
 */
export function renderChatKept(text: string): string {
  const hit = kept.get(text);
  if (hit !== undefined) {
    kept.delete(text);
    kept.set(text, hit);
    return hit;
  }
  const html = renderChat(text);
  kept.set(text, html);
  keptChars += text.length + html.length;
  for (const [old, done] of kept) {
    if (keptChars <= KEPT_CHARS) break;
    kept.delete(old);
    keptChars -= old.length + done.length;
  }
  return html;
}

/**
 * The agent's headings sit under the task's own (an h3), so they never
 * join the page outline at the app's levels: `#` becomes an h4, `##` an h5,
 * the rest h6. A class keeps how big each one looks.
 */
function nestHeadings(body: HTMLElement): void {
  for (const old of body.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    const level = Number(old.localName.slice(1));
    const heading = old.ownerDocument.createElement(`h${Math.min(level + 3, 6)}`);
    heading.className = `md-h${level}`;
    heading.append(...old.childNodes);
    old.replaceWith(heading);
  }
}

/**
 * Each table sits in a frame of its own that scrolls a wide or long one,
 * so the table itself stays a table and fills the frame's width: its
 * header and stripes reach the frame's edge.
 */
function frameTables(body: HTMLElement): void {
  for (const table of body.querySelectorAll("table")) {
    const frame = table.ownerDocument.createElement("div");
    frame.className = "md-table";
    table.replaceWith(frame);
    frame.append(table);
  }
}

/** File types a bare name such as `RecordModel.swift:179` is taken as a file for. */
const FILE_TYPES =
  "swift|kt|kts|java|ts|tsx|js|jsx|mjs|cjs|svelte|vue|rs|go|py|rb|php|c|h|cc|cpp|hpp|m|mm|cs|md|mdx|json|jsonc|toml|yaml|yml|css|scss|html|sql|sh|txt|xml|plist|gradle|lock|wit";
/**
 * A code span that is only a path: a file of a known type (`a/b.ts`,
 * `b.ts:12`, `b.ts:28-44`, `spec.md:137,145`, `/abs/b.ts`) or a folder (`a/b/`,
 * `a/b/*`). No spaces, no scheme, no braces.
 */
const FILE_PATH = new RegExp(
  `^(?!\\w+:)((?:~?/)?(?:[\\w.@+-]+/)*[\\w.@+-]+\\.(?:${FILE_TYPES}))((?::\\d+(?:[-–]\\d+)?(?:,\\d+)*)?)$|^((?:~?/)?(?:[\\w.@+-]+/)+)\\*?$`,
);

/** File types too often part of a name (`Node.js`, `self.m`) to link a bare name without a line. */
const AMBIGUOUS = /\.(js|m|h|c)$/;

/**
 * Code spans that name a file become links that show its name and line
 * (`RecordModel.swift:179`), the whole path on hover, so a long path no
 * longer wraps across lines. A press follows it like any link (`onlink`).
 * A folder shows the same way but is no link: the editor opens files.
 * Built from the span's text, after `clean`, so nothing of the agent's
 * markup gets in.
 */
function fileChips(body: HTMLElement): void {
  for (const code of body.querySelectorAll("code")) {
    // Code in a block or inside a link stays: a link in a link would follow the inner one.
    if (code.closest("pre, a")) continue;
    const text = code.textContent ?? "";
    const match = FILE_PATH.exec(text);
    if (!match) continue;
    const folder = match[3];
    const path = folder ?? match[1] ?? "";
    const line = folder ? "" : (match[2] ?? "");
    if (!folder && !line && !path.includes("/") && AMBIGUOUS.test(path)) continue;
    const name = folder ? `${folder.split("/").at(-2) ?? folder}/` : (path.split("/").at(-1) ?? path);
    const doc = code.ownerDocument;
    const chip = doc.createElement(folder ? "span" : "a");
    chip.className = "file";
    // The first line only: an editor opens one place.
    if (!folder) chip.setAttribute("href", `${path}${/^:\d+/.exec(line)?.[0] ?? ""}`);
    chip.setAttribute("title", text);
    chip.append(name);
    if (line) {
      const at = doc.createElement("span");
      at.className = "line";
      at.append(line);
      chip.append(at);
    }
    code.replaceWith(chip);
  }
}

/** A link's words that are only a ticket's number: `63850`, `#63850`, `IOS-412`. */
const TICKET = /^#?(?:[A-Z][A-Z0-9]*-)?\d{2,7}$/;

/**
 * A web link whose words are only a ticket's number becomes a small chip, so
 * a row of them reads as tickets, not as a sentence of numbers (owner picked
 * "folded report", 2026-12-09).
 */
function ticketChips(body: HTMLElement): void {
  for (const link of body.querySelectorAll("a[href]")) {
    if (/^https?:\/\//i.test(link.getAttribute("href") ?? "") && TICKET.test((link.textContent ?? "").trim()))
      link.className = "ticket";
  }
}

/** The words of an agent's Markdown `text`, without its marks: what a screen reader says. */
export function plainChat(text: string): string {
  const doc = new DOMParser().parseFromString(`<body>${renderChat(text)}</body>`, "text/html");
  // A hidden key or access code (kit/secrets.ts) stays hidden in words read out or quoted.
  for (const secret of doc.body.querySelectorAll(".secret")) secret.replaceWith(HIDDEN_WORD);
  // Blocks and cells end with a space, so their words never run together.
  for (const block of doc.body.querySelectorAll("p, li, h1, h2, h3, h4, h5, h6, pre, blockquote, th, td")) {
    block.append(" ");
  }
  return (doc.body.textContent ?? "").replace(/\s+/g, " ").trim();
}

function clean(parent: Element): void {
  for (const node of [...parent.childNodes]) {
    if (node.nodeType === Node.TEXT_NODE) continue;
    if (!(node instanceof Element) || !TAGS.has(node.localName)) {
      // Unknown elements keep their text, never their markup; comments go.
      node.replaceWith(node instanceof Element ? (node.textContent ?? "") : "");
      continue;
    }
    const allowed = ATTRS[node.localName] ?? [];
    for (const attr of [...node.attributes]) {
      if (!allowed.includes(attr.name)) node.removeAttribute(attr.name);
    }
    if (node.localName === "input") {
      if (node.getAttribute("type") !== "checkbox") {
        node.remove();
        continue;
      }
      node.setAttribute("disabled", "");
    }
    if (node.localName === "code" && !/^language-[\w+#.-]+$/.test(node.getAttribute("class") ?? "")) {
      node.removeAttribute("class");
    }
    if (node.localName === "a") {
      // Only links Ovra would follow keep a target: web pages and plain paths,
      // not mailto:, irc: and the like, which a middle click could hand the OS.
      const href = node.getAttribute("href") ?? "";
      const web = /^https?:\/\//i.test(href);
      const path = !/^[a-z][a-z0-9+.-]*:|^\/\//i.test(href);
      // Shown on hover, so the person sees where a link really goes.
      if (href && (web || path)) node.setAttribute("title", href);
      else node.removeAttribute("href");
    }
    clean(node);
  }
}
