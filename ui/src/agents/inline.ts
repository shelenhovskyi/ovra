// Files in the sentence (variant A, owner 2026-12-04): a dropped, pasted or
// @-picked item goes into the message's text where the caret is, as its
// short name after one em space (`MARK`). The box draws each such name as a
// pill with the item's picture or icon on the em space, and the sent
// message shows the same pill. The em space is what tells a pill from the
// same words typed by hand; the agent reads it as a space.

import type { ContextItem } from "../lib/protocol";

/** Starts a pill's name in the text and holds the room for its picture. */
export const MARK = " ";

/**
 * Keeps a pill on one line in the box (owner, 2026-12-08: names broke after
 * their icon): a word joiner after the MARK, and no-break spaces inside the
 * name. The joiner stays in the box only (`trimText` drops it); the
 * no-break spaces are sent, so the sent message keeps whole names too.
 */
const JOIN = "\u2060";

/** `label` as the box writes it: one unbreakable run after its MARK. */
export function pillText(label: string): string {
  return `${MARK}${JOIN}${label.replaceAll(" ", "\u00a0")}`;
}

/**
 * `text` without the white space around it, but a pill at its very start
 * keeps its MARK: `trim()` takes the em space too, and the first pill would
 * be sent as plain words.
 */
export function trimText(text: string): string {
  return text
    .replaceAll(JOIN, "")
    .replace(/^[^\S\u2003]+/, "")
    .trimEnd();
}

/** A pill's name after its MARK: as the box writes it, as it is sent (no joiner), or as older text has it. */
function formsOf(label: string): string[] {
  const run = pillText(label).slice(MARK.length);
  return [run, run.slice(JOIN.length), label];
}

/** Every way `label`'s pill may stand in a text, from its MARK on. */
export function pillForms(label: string): string[] {
  return formsOf(label).map((form) => MARK + form);
}

/** A pill in the text: where it starts (at its MARK) and ends, and its name. */
export type Token = { start: number; end: number; label: string };

/** "Screenshot 2026-12-04 at 10.33.36.png" as "Screenshot 10.33"; other names as they are. */
export function shortLabel(name: string): string {
  const shot =
    /^(Screenshot|Screen Shot|Screen Recording)\s.*?(\d{1,2})[.:](\d{2})[.:]\d{2}(?:\s?[AP]M)?(?:\s.*?)?(?:-\d+)?\.\w+$/i.exec(
      name,
    );
  return shot ? `${shot[1]} ${shot[2]}.${shot[3]}` : name;
}

/** `label`, or `label 2`, `label 3`... when another pill has it already. */
export function freeLabel(label: string, taken: readonly string[]): string {
  if (!taken.includes(label)) return label;
  let n = 2;
  while (taken.includes(`${label} ${n}`)) n += 1;
  return `${label} ${n}`;
}

/** The pills of `labels` in `text`, in order; the longest name wins where two start alike. */
export function tokensIn(text: string, labels: readonly string[]): Token[] {
  const sorted = [...new Set(labels)].filter(Boolean).sort((a, b) => b.length - a.length);
  const found: Token[] = [];
  for (let at = text.indexOf(MARK); at >= 0; at = text.indexOf(MARK, at + 1)) {
    const hit = sorted
      .map((label) => ({ label, form: formsOf(label).find((f) => text.startsWith(f, at + MARK.length)) }))
      .find((h) => h.form !== undefined);
    if (hit?.form !== undefined) {
      found.push({ start: at, end: at + MARK.length + hit.form.length, label: hit.label });
      at += hit.form.length;
    }
  }
  return found;
}

/**
 * The pills of a text whose items are not known (the Coordinator
 * conversation keeps only the words): a screenshot's short name, or the
 * name up to the next space.
 */
export function guessTokens(text: string): Token[] {
  const found: Token[] = [];
  for (const m of text.matchAll(
    /\u2003\u2060?((?:Screenshot|Screen Shot|Screen Recording)[ \u00a0]\d{1,2}\.\d{2}(?:[ \u00a0]\d+(?=\s|$))?|(?:[^\s\u2003\u2060]|\u00a0)+)/g,
  )) {
    const label = (m[1] ?? "").replaceAll("\u00a0", " ");
    found.push({ start: m.index, end: m.index + m[0].length, label });
  }
  return found;
}

/** `text` as plain runs and pills, for drawing it; `labels` names the pills, or `tokens` are they. */
export function partsOf(text: string, labels: readonly string[] | Token[]): ({ text: string } | { token: Token })[] {
  const parts: ({ text: string } | { token: Token })[] = [];
  let at = 0;
  const found = labels.every((l) => typeof l === "string") ? tokensIn(text, labels as string[]) : (labels as Token[]);
  for (const token of found) {
    if (token.start > at) parts.push({ text: text.slice(at, token.start) });
    parts.push({ token });
    at = token.end;
  }
  if (at < text.length) parts.push({ text: text.slice(at) });
  return parts;
}

/**
 * Puts `label`'s pill at `caret`, a space on either side where a word would
 * touch it and two between it and another of the pills `tokens`, so pills
 * side by side stand apart; the new text and caret.
 */
export function insertToken(
  text: string,
  caret: number,
  label: string,
  tokens: readonly Token[] = [],
): { text: string; caret: number } {
  const before = text.slice(0, caret);
  const after = text.slice(caret);
  const pillBefore = tokens.some((t) => t.end === caret || (t.end === caret - 1 && before.endsWith(" ")));
  const lead = pillBefore ? (before.endsWith(" ") ? " " : "  ") : before === "" || /\s$/.test(before) ? "" : " ";
  const rest = after.startsWith(" ") ? after.slice(1) : after;
  const trail = rest.startsWith(MARK) ? "  " : " ";
  const pill = `${lead}${pillText(label)}${trail}`;
  return { text: before + pill + rest, caret: caret + lead.length + pillText(label).length + 1 };
}

/** The pill a Backspace at `caret` (or a Delete, `forward`) takes out whole: one it ends at or is inside. */
export function tokenAt(tokens: readonly Token[], caret: number, forward: boolean): Token | undefined {
  return tokens.find((t) => (forward ? caret >= t.start && caret < t.end : caret > t.start && caret <= t.end));
}

/** `text` without `token`, and a doubled space it leaves closed up; the new text and caret. */
export function removeToken(text: string, token: Token): { text: string; caret: number } {
  let end = token.end;
  if (text[end] === " " && (token.start === 0 || text[token.start - 1] === " ")) end += 1;
  return { text: text.slice(0, token.start) + text.slice(end), caret: token.start };
}

/** What the core's context note names ("Image: `a.png`", "File: `b.rs`"), as the paths and kinds. */
export function notedItems(note: string): { path: string; image: boolean }[] {
  const items: { path: string; image: boolean }[] = [];
  for (const line of note.split("\n")) {
    const found = /^(Image|File|Folder): `([^`]+)`/.exec(line);
    if (found?.[2]) items.push({ path: found[2], image: found[1] === "Image" });
  }
  return items;
}

/** The files a sent message carried, as the core's context note names them; none without any. */
export function noteOf(context: readonly ContextItem[] | undefined): string | undefined {
  const lines = (context ?? []).flatMap((item) => {
    if (item.kind === "image") return [`Image: \`${item.path}\``];
    if (item.kind === "file") return [`File: \`${item.path}\``];
    if (item.kind === "folder") return [`Folder: \`${item.path.replace(/\/+$/, "")}/\``];
    return [];
  });
  return lines.length ? lines.join("\n") : undefined;
}

/** A path's last part, without a folder's slash. */
export function baseOf(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  return trimmed.slice(trimmed.lastIndexOf("/") + 1);
}
