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

/**
 * `more` split for a card that must say why it asks at a glance: its first
 * sentence, always shown under the title, and the rest, folded.
 */
export function whyAndRest(more: string): { why: string; rest: string } {
  const split = /^(.{1,200}?[.?!])\s+(\S[\s\S]*)$/.exec(more.trim());
  return split ? { why: split[1] ?? "", rest: split[2] ?? "" } : { why: more.trim(), rest: "" };
}
