import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { ReviewWarning } from "../lib/protocol";
import { OpenReview } from "../review/open-review.svelte";
import { ReviewReads } from "../review/read.svelte";
import TestHost from "../review/TestHost.svelte";
import { change, FakeReviewCore, review } from "./fake-review";
import { hunkAdding, keyPlaces, keysHeadline } from "./keys";
import { ReviewInbox } from "./reviews.svelte";

const key = (path: string, line: number, looks: string): ReviewWarning => ({ kind: "key", path, line, text: looks });

describe("key places", () => {
  it("says one place, or how many", () => {
    const one = keyPlaces([{ id: "r1", warnings: [key("src/config.ts", 12, "an AWS key")] }]);
    expect(keysHeadline(one)).toBe("config.ts:12 looks like an AWS key");
    const three = keyPlaces([
      { id: "r1", warnings: [key("a.ts", 1, "a GitHub token"), { kind: "test_skipped", path: "b.ts", line: 2 }] },
      { id: "r2", warnings: [key("c.ts", 3, "a private key"), key("d.ts", 4, "a password or secret")] },
    ]);
    expect(keysHeadline(three)).toBe("3 places look like keys");
    expect(keysHeadline([])).toBeNull();
  });

  it("finds the hunk that added a line", () => {
    const patch = "@@ -1,2 +1,2 @@\n a\n-b\n+c\n@@ -10,0 +11,2 @@\n+d\n+e\n";
    expect(hunkAdding(patch, 12)?.new_start).toBe(11);
    expect(hunkAdding(patch, 1)).toBeNull();
  });
});

describe("KeyLine in the decision bar", () => {
  let app: Record<string, unknown> | null = null;
  let target: HTMLElement;
  beforeEach(() => {
    target = document.createElement("div");
    document.body.append(target);
  });
  afterEach(() => {
    if (app) unmount(app);
    app = null;
    target.remove();
  });

  async function settle() {
    for (let i = 0; i < 4; i++) {
      flushSync();
      await Promise.resolve();
    }
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
  }

  const button = (name: RegExp) =>
    [...target.querySelectorAll<HTMLButtonElement>("[data-testid=key-line] button, button")].find((b) =>
      name.test(b.textContent ?? ""),
    );

  it("removes the line's hunk with Undo, or remembers that it is fine; Keep stays", async () => {
    const core = new FakeReviewCore();
    core.items = [review("r1", { files: [change("config.ts", { kind: "modified" })], fingerprint: "f1" })];
    core.warnings.set("r1", [key("config.ts", 12, "an AWS key")]);
    core.patches.set("config.ts", "@@ -11,0 +12,1 @@\n+const id = 1;\n");
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const task = new OpenReview(inbox, "s1", () => [], new ReviewReads());
    app = mount(TestHost, { target, props: { transport: core, review: task, tab: false } });
    await settle();

    expect(target.querySelector("[data-testid=key-line]")?.textContent).toContain("config.ts:12 looks like an AWS key");
    expect(button(/^Keep/)).toBeDefined();
    button(/Remove from change/)?.click();
    await settle();
    const discard = core.calls.find((c) => c.method === "review.discard_hunk");
    expect(discard?.params).toMatchObject({ id: "r1", path: "config.ts", hunk: { new_start: 12, new_lines: 1 } });
    target.querySelector<HTMLButtonElement>("[data-testid=key-undo]")?.click();
    await settle();
    expect(core.calls.some((c) => c.method === "review.undo_discard")).toBe(true);

    button(/It's fine/)?.click();
    await settle();
    expect(core.calls.find((c) => c.method === "review.key_fine")?.params).toEqual({
      id: "r1",
      path: "config.ts",
      line: 12,
    });
  });
});
