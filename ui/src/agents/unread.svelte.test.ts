import { describe, expect, it } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { repliesWords, UnreadReplies } from "./unread.svelte";

function memory(): Storage {
  const items = new Map<string, string>();
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => void items.set(key, value),
    removeItem: (key) => void items.delete(key),
    clear: () => items.clear(),
    key: () => null,
    get length() {
      return items.size;
    },
  };
}

const said = (session: string, seq: number, message: AgentMessage) =>
  ({ type: "agents.message", data: { session, seq, message } }) as const;
const end: AgentMessage = { kind: "turn_end", usage: { input_tokens: 0, output_tokens: 0 } } as AgentMessage;
const text: AgentMessage = { kind: "assistant_text", text: "Done." };

describe("replies the person has not seen", () => {
  it("counts a reply to an open conversation while the window is behind another app", () => {
    const unread = new UnreadReplies(null, memory());
    unread.read("s1", 2);
    const hide = unread.show("s1");
    unread.looking = false;
    unread.apply(said("s1", 3, text));
    unread.apply(said("s1", 4, end));
    expect([unread.replies("s1"), unread.seen("s1")]).toEqual([1, 2]);
    unread.looking = true;
    unread.apply(said("s1", 5, end));
    expect([unread.replies("s1"), unread.seen("s1")]).toEqual([0, 5]);
    hide();
  });

  it("counts turns that end off screen, and forgets them once the conversation shows", () => {
    const storage = memory();
    const unread = new UnreadReplies(null, storage);
    unread.read("s1", 2);
    unread.apply(said("s1", 3, text));
    unread.apply(said("s1", 4, end));
    // A turn that says nothing is no reply.
    unread.apply(said("s1", 5, end));
    unread.apply(said("s1", 5, text));
    unread.apply(said("s1", 6, end));
    expect([unread.replies("s1"), unread.seen("s1")]).toEqual([2, 2]);
    // A restart keeps them.
    expect(new UnreadReplies(null, storage).replies("s1")).toBe(2);
    const hide = unread.show("s1");
    unread.read("s1", 6);
    unread.apply(said("s1", 7, end));
    expect([unread.replies("s1"), unread.seen("s1")]).toEqual([0, 7]);
    hide();
    unread.apply(said("s1", 8, text));
    unread.apply(said("s1", 8, end));
    expect(unread.replies("s1")).toBe(1);
    // A session never seen before: news from the first message that came off screen.
    unread.apply(said("s2", 5, text));
    unread.apply(said("s2", 6, end));
    expect([unread.replies("s2"), unread.seen("s2")]).toEqual([1, 4]);
    // The person's own message, sent from elsewhere, is not news.
    unread.apply(said("s3", 2, { kind: "user_text", text: "Go on", from: "person" }));
    unread.apply(said("s3", 3, text));
    unread.apply(said("s3", 4, end));
    expect(unread.seen("s3")).toBe(2);
    // So is the person's answer the board delivers to a lead, and the quiet turn after it.
    unread.read("s4", 3);
    const answer =
      'New on your task\'s board.\n<board-entry id="b1" author="person" kind="answer" to="lead">\nWebsite only\n</board-entry>';
    unread.apply(said("s4", 4, { kind: "user_text", text: answer, from: "ovra" }));
    unread.apply(said("s4", 5, end));
    expect([unread.replies("s4"), unread.seen("s4")]).toEqual([0, 4]);
    expect([repliesWords(0), repliesWords(1), repliesWords(3)]).toEqual(["", "1 new reply", "3 new replies"]);
  });
});
