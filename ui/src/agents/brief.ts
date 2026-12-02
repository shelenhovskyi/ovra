// A long message the agent was sent (a Coordinator's task brief, a pasted
// spec) folds to its first sentence until the person opens it, so the
// conversation starts with what was asked, not a wall of text.

/** A message longer than this many characters or lines folds. */
const LONG_CHARS = 360;
const LONG_LINES = 6;
/** A first sentence longer than this is cut at a word. */
const TITLE_CHARS = 120;

export interface Brief {
  /** The first sentence, the message's heading. */
  title: string;
  /** The rest of the message, hidden until the person opens it. */
  rest: string;
}

/** The folded form of `text`, or null when it is short enough to show whole. */
export function briefOf(text: string): Brief | null {
  const trimmed = text.trim();
  if (trimmed.length <= LONG_CHARS && trimmed.split("\n").length <= LONG_LINES) return null;
  const end = /[.!?](?=\s)|\n/.exec(trimmed);
  const sentence = end ? end.index + (end[0] === "\n" ? 0 : 1) : trimmed.length;
  if (sentence <= TITLE_CHARS) {
    return { title: trimmed.slice(0, sentence).trim(), rest: trimmed.slice(sentence).trim() };
  }
  // No short first sentence: cut at a word; the rest goes on from there.
  const space = trimmed.lastIndexOf(" ", TITLE_CHARS);
  const cut = space > 0 ? space : TITLE_CHARS;
  return { title: `${trimmed.slice(0, cut).trim()}…`, rest: trimmed.slice(cut).trim() };
}
