// Which items of an answer were handed to agents of their own, kept across
// reloads: an answer's Ready to start items start by themselves once, and a
// reload or a second look never starts them again (nor offers them as new).

const KEY = "ovra.items-started";
/** The most recent answers remembered; older ones fall off. */
const KEEP = 100;

/** What became of one answer's items. */
export type Started = {
  /** The answer the items came from, as a short fingerprint. */
  answer: string;
  /** The numbers started. */
  ns: number[];
  /** They started by themselves (Ready to start), not by a press. */
  auto: boolean;
  /** Undo stopped them: the card offers them again and nothing starts by itself. */
  undone: boolean;
};

/** A short fingerprint of `text`, so the store does not keep whole answers. */
function fingerprint(text: string): string {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return `${text.length}:${(h >>> 0).toString(36)}`;
}

function all(): Record<string, Started> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return value && typeof value === "object" ? (value as Record<string, Started>) : {};
  } catch {
    return {};
  }
}

/** What became of `session`'s answer `text`, or null when nothing was started from it. */
export function startedFrom(session: string, text: string): Started | null {
  const got = all()[session];
  return got && got.answer === fingerprint(text) ? got : null;
}

/** Remembers what became of `session`'s answer `text` (one answer per session: the latest). */
export function rememberStarted(session: string, text: string, what: Omit<Started, "answer">): Started {
  const record: Started = { answer: fingerprint(text), ...what };
  const kept = Object.entries(all()).filter(([id]) => id !== session);
  try {
    localStorage.setItem(KEY, JSON.stringify(Object.fromEntries([...kept.slice(-(KEEP - 1)), [session, record]])));
  } catch {
    // No storage (private window): it holds for this sitting only.
  }
  return record;
}
