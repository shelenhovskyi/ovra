// Reactions to messages (docs/specs/reactions.md): the quick ones offered
// first, the rest behind More, and folding a transcript's `reacted` entries
// into the reactions of the messages they count back to.
import type { AgentMessage, Reaction } from "../lib/protocol/agents";

/** Offered first, by name for a screen reader. */
export const QUICK: readonly (readonly [string, string])[] = [
  ["👍", "Thumbs up"],
  ["👀", "Looking"],
  ["✅", "Done"],
  ["❤️", "Heart"],
  ["😄", "Smile"],
  ["🤔", "Thinking"],
];

/** Behind More. */
export const MORE: readonly (readonly [string, string])[] = [
  ["🎉", "Party"],
  ["🙏", "Thanks"],
  ["👎", "Thumbs down"],
  ["🔥", "Fire"],
  ["💡", "Idea"],
  ["❓", "Question"],
  ["😅", "Phew"],
  ["🚀", "Rocket"],
  ["👌", "OK"],
  ["⚠️", "Warning"],
  ["🙌", "Hooray"],
  ["😮", "Surprised"],
  ["🐛", "Bug"],
  ["⏳", "Waiting"],
  ["✍️", "Writing"],
  ["🧪", "Test"],
];

/** An emoji's name, or the emoji itself. */
export function emojiName(emoji: string): string {
  return [...QUICK, ...MORE].find(([e]) => e === emoji)?.[1] ?? emoji;
}

/**
 * `message` numbered `seq` with its place in `list` (a transcript's messages without their `reacted` entries) and
 * `reactions` (by message number): a `reacted` one changes the reactions of the message it counts back to, the
 * same side and emoji having the last word; anything else joins `list`.
 */
export function take(
  message: AgentMessage,
  seq: number,
  list: AgentMessage[],
  numbers: WeakMap<AgentMessage, number>,
  reactions: Map<number, Reaction[]>,
): void {
  if (message.kind !== "reacted") {
    list.push(message);
    numbers.set(message, seq);
    return;
  }
  const target = seq - message.back;
  const now = (reactions.get(target) ?? []).filter((r) => !(r.by === message.by && r.emoji === message.emoji));
  if (!message.off) now.push({ emoji: message.emoji, by: message.by });
  if (now.length > 0) reactions.set(target, now);
  else reactions.delete(target);
}
