import type { SessionInfo } from "../lib/protocol/agents";

/**
 * A part's name for the person: the title its coordinator gave it (or the person's, or the agent's own), else its
 * id, which agents, the board and the branch use.
 */
export function partTitle(id: string, info: Pick<SessionInfo, "title" | "named"> | undefined): string {
  return info?.named && info.title.trim() ? info.title : id;
}

/** Characters that hide or fake text where a person reads it, as the core drops them (`untrusted::hides_text`). */
const HIDES_TEXT =
  // biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what it removes
  /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g;

/**
 * The title a `spawn_agent` call asks for, as the core names the part with it: hidden characters dropped, the first
 * line, at most 80 characters. Undefined when nothing is left, and the part goes by its id.
 */
export function spawnedTitle(raw: string | null | undefined): string | undefined {
  const line = (raw ?? "")
    .replace(HIDES_TEXT, "")
    .split("\n")
    .find((l) => l.trim() !== "")
    ?.replaceAll("\u2003", "")
    .trim();
  if (!line) return undefined;
  const chars = [...line];
  return chars.length > 80 ? `${chars.slice(0, 80).join("")}…` : line;
}
