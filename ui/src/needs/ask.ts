/**
 * A question on the board as a card shows it (docs/specs/readable-chat.md):
 * its title on the line and the text under it, or, with no title, its first
 * sentence on the line and the rest under it.
 */
export function askLines(body: { text: string; title?: string }): { title: string; more: string } {
  if (body.title) return { title: body.title, more: body.text.trim() };
  const split = /^(.{1,160}?[.?!])\s+(\S[\s\S]*)$/.exec(body.text.trim());
  return split ? { title: split[1] ?? "", more: split[2] ?? "" } : { title: body.text.trim(), more: "" };
}
