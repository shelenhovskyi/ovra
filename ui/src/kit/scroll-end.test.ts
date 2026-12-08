import { afterEach, describe, expect, it } from "vitest";
import { scrollEnd } from "./scroll-end";

/** A box `height` tall whose content is `content` tall, plus the room while it is on. */
function box(height: number, content: () => number): HTMLElement {
  const node = document.createElement("div");
  const room = (): number =>
    ["var(--scroll-end-pop)", "16px"].includes(node.style.getPropertyValue("--end-room")) ? 16 : 0;
  Object.defineProperty(node, "clientHeight", { get: () => height });
  Object.defineProperty(node, "scrollHeight", { get: () => Math.max(height, content() + room()) });
  // jsdom does not resolve var(): the room is 16 px, as --scroll-end-pop.
  node.style.setProperty("--scroll-end-pop", "16px");
  document.body.append(node);
  return node;
}

/** The mutation observer runs in a microtask. */
const settle = (): Promise<void> => new Promise((r) => setTimeout(r));

afterEach(() => {
  document.body.replaceChildren();
});

describe("scrollEnd", () => {
  it("gives a long menu its room and a short one none", () => {
    expect(box(100, () => 300).style.getPropertyValue("--end-room")).toBe("");
    const long = box(100, () => 300);
    scrollEnd(long);
    expect(long.style.getPropertyValue("--end-room")).toBe("var(--scroll-end-pop)");
    const short = box(100, () => 80);
    scrollEnd(short);
    expect(short.style.getPropertyValue("--end-room")).toBe("");
  });

  it("drops the room when the content shrinks, not held on by the room itself", async () => {
    let content = 300;
    const node = box(100, () => content);
    const stop = scrollEnd(node);
    // jsdom computes the inline custom property as written: the room is read as 16 px.
    node.style.setProperty("--end-room", "16px");
    content = 95;
    node.append(document.createElement("i"));
    await settle();
    expect(node.style.getPropertyValue("--end-room")).toBe("0px");
    stop();
  });
});
