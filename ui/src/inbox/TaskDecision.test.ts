import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { change, FakeReviewCore, review } from "./fake-review";
import { ReviewInbox } from "./reviews.svelte";
import TaskDecision from "./TaskDecision.svelte";
import { decidesInTask } from "./task-decision";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.replaceChildren();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  flushSync();
}

async function setup(item = review("r1", { files: [change("a.md"), change("b.md")] })) {
  const core = new FakeReviewCore();
  core.items = [item];
  const inbox = new ReviewInbox(core);
  await inbox.show("p1");
  const opened: string[] = [];
  app = mount(TaskDecision, {
    target,
    props: { inbox, item: inbox.items[0] ?? item, onreviews: () => opened.push("reviews") },
  });
  await settle();
  return { core, inbox, opened };
}

const keep = () => target.querySelector<HTMLButtonElement>("[data-testid=task-keep]");
const buttonNamed = (name: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === name);

describe("decidesInTask", () => {
  it("takes plain reviews only; the rest go to Reviews", () => {
    const plain = review("r1");
    expect(decidesInTask(plain, [plain])).toBe(true);
    const odd = [
      review("r2", { files: [change("CLAUDE.md", { protected: true })] }),
      review("r3", { files: [change("a.md", { by: "outside" })] }),
      review("r4", { git_changes: [{ path: "hooks/pre-commit", kind: "added" }] }),
      review("r5", { behind: { files: 2, clashes: ["a.md"] } }),
      review("r6", { state: "approved" }),
      review("r7", { files: [] }),
      review("r8", { files: Array.from({ length: 9 }, (_, n) => change(`f${n}.md`)) }),
      review("r9", { files: [change("a.md", { blocked: true })] }),
      review("r10", { files: [change("a.md", { by: "both" })] }),
      review("r11", { git_unchecked: true }),
      review("r12", { task_repos: ["p1", "p2"] }),
      review("r13", { pull_request: { number: 1, url: "https://example.invalid/1", state: "open" } as never }),
      review("r14", { behind: { files: 1, clashes: [] } }),
      review("r15", { check: { state: "failed", command: "npm test" } }),
      review("r16", { check: { state: "passed", command: "npm test", stale: true } }),
      review("r17", { files: [change("a.md", { kind: "deleted" })] }),
      review("r18", { files: [change("b.md", { kind: "renamed", from: "a.md" })] }),
      review("r19", { files: [change("package.json")] }),
    ];
    // Another agent changed the same file.
    const mine = review("r20", { mode: "isolated", files: [change("a.md")] });
    const theirs = review("r21", { mode: "isolated", session: "s2", files: [change("a.md")] });
    expect(decidesInTask(mine, [mine, theirs])).toBe(false);
    const passed = review("r22", { check: { state: "passed", command: "npm test" } });
    expect(decidesInTask(passed, [passed])).toBe(true);
    for (const item of odd) expect(decidesInTask(item, [item]), item.id).toBe(false);
  });
});

describe("TaskDecision", () => {
  it("keeps only once every file's diff was on screen", async () => {
    const { core } = await setup();
    // The first file opens at once; the second waits for a press.
    expect(target.querySelectorAll("[data-testid=mini-diff]")).toHaveLength(1);
    expect(keep()?.getAttribute("aria-disabled")).toBe("true");
    keep()?.click();
    await settle();
    expect(core.calls.some((c) => c.method === "review.approve")).toBe(false);
    const second = target.querySelectorAll<HTMLDetailsElement>("[data-testid=task-decision-file]")[1];
    if (second) {
      second.open = true;
      second.dispatchEvent(new Event("toggle"));
    }
    await settle();
    expect(keep()?.getAttribute("aria-disabled")).toBe("false");
    keep()?.click();
    await settle();
    expect(core.calls.filter((c) => c.method === "review.approve")).toHaveLength(1);
  });

  it("sends the decision to Reviews when a closer look finds something", async () => {
    const core = new FakeReviewCore();
    const item = review("r1");
    core.items = [item];
    core.warnings.set("r1", [{ kind: "test_deleted", path: "a.test.ts", line: null, text: "" } as never]);
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const opened: string[] = [];
    app = mount(TaskDecision, { target, props: { inbox, item, onreviews: () => opened.push("reviews") } });
    await settle();
    expect(target.querySelector("[data-testid=task-decision-closer]")).not.toBeNull();
    expect(keep()).toBeNull();
    buttonNamed("Review")?.click();
    expect(opened).toEqual(["reviews"]);
  });

  it("keeps Keep waiting while a diff was read from another version of the files", async () => {
    const core = new FakeReviewCore();
    const item = review("r1", { mode: "isolated", fingerprint: "v2" });
    core.items = [item];
    core.diffFingerprint = "v1";
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    app = mount(TaskDecision, { target, props: { inbox, item, onreviews: () => {} } });
    await settle();
    expect(keep()?.getAttribute("aria-disabled")).toBe("true");
  });

  it("asks before it discards a separate copy, starting on Cancel, and sends a request for changes", async () => {
    const { core, opened } = await setup(review("r1", { mode: "isolated" }));
    expect(target.querySelector(".what")?.textContent).not.toContain("in your folder");
    buttonNamed("Discard…")?.click();
    await settle();
    expect(document.activeElement?.textContent?.trim()).toBe("Cancel");
    expect(core.calls.some((c) => c.method === "review.reject")).toBe(false);
    buttonNamed("Discard the changes")?.click();
    await settle();
    expect(core.calls.filter((c) => c.method === "review.reject")).toHaveLength(1);

    buttonNamed("Ask for changes")?.click();
    await settle();
    const box = target.querySelector<HTMLTextAreaElement>("#task-ask");
    if (box) {
      box.value = "Use the other name";
      box.dispatchEvent(new Event("input"));
    }
    target.querySelector("form")?.dispatchEvent(new Event("submit", { cancelable: true }));
    await settle();
    expect(core.calls.find((c) => c.method === "review.comment")?.params).toMatchObject({
      id: "r1",
      text: "Use the other name",
    });
    buttonNamed("Open in Reviews")?.click();
    expect(opened).toEqual(["reviews"]);
  });

  it("undoes a task in this folder in one press, since the task can put the changes back", async () => {
    const { core } = await setup(review("r1"));
    expect(target.querySelector(".what span")?.textContent).toBe("1 file · +1 −1 · in your folder");
    expect(buttonNamed("Discard…")).toBeUndefined();
    buttonNamed("Undo these changes")?.click();
    await settle();
    expect(core.calls.filter((c) => c.method === "review.reject").map((c) => c.params)).toEqual([{ id: "r1" }]);
  });
});
