// Reactions to messages (docs/specs/reactions.md): the quick ones offered
// first, the rest behind More, and folding a transcript's `reacted` entries
// into the reactions of the messages they count back to, and its `edited`
// ones into the words of the person's messages (docs/specs/edit-message.md).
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

/** The person's messages shown with words they edited since sending them. */
export const editedMessages = new WeakSet<AgentMessage>();

/**
 * `message` numbered `seq` with its place in `list` (a transcript's messages without their `reacted` and `edited`
 * entries) and `reactions` (by message number): a `reacted` one changes the reactions of the message it counts back
 * to, the same side and emoji having the last word; an `edited` one puts new words in the message it counts back to;
 * anything else joins `list`.
 */
export function take(
  message: AgentMessage,
  seq: number,
  list: AgentMessage[],
  numbers: WeakMap<AgentMessage, number>,
  reactions: Map<number, Reaction[]>,
): void {
  if (message.kind === "edited") {
    const target = seq - message.back;
    const at = list.findIndex((m) => numbers.get(m) === target);
    const old = list[at];
    if (old?.kind !== "user_text") return;
    const now: AgentMessage = { ...old, text: message.text };
    numbers.set(now, target);
    editedMessages.add(now);
    list[at] = now;
    return;
  }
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
