import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AgentSessions } from "../agents/sessions.svelte";
import { change, FakeReviewCore, review } from "../inbox/fake-review";
import { ReviewInbox } from "../inbox/reviews.svelte";
import { announced } from "../kit/announce.svelte";
import type { ReviewItem } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import { OpenReview } from "./open-review.svelte";
import { ReviewReads } from "./read.svelte";
import TestHost from "./TestHost.svelte";

// jsdom has no ResizeObserver, which a decided file's diff (`PatchView`) uses.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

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

async function setup(item: ReviewItem, host: { tab?: boolean; onshow?: () => void; sessions?: AgentSessions } = {}) {
  const core = new FakeReviewCore();
  core.items = [item];
  const inbox = new ReviewInbox(core);
  await inbox.show("p1");
  const task = new OpenReview(inbox, "s1", () => [], new ReviewReads());
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, review: task, workspace, ...host } });
  await settle();
  return { core, task, workspace };
}

const named = (name: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(name));
const text = (testid: string) => target.querySelector(`[data-testid=${testid}]`)?.textContent ?? "";
const press = (code: string, extra: KeyboardEventInit) =>
  window.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, ...extra }));

describe("a task's Review tab", () => {
  it("says once that a task changed no files: no decision bar under it", async () => {
    const core = new FakeReviewCore();
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const task = new OpenReview(inbox, "s1", () => [], new ReviewReads());
    app = mount(TestHost, { target, props: { transport: core, review: task, workspace: new Workspace() } });
    await settle();
    expect(text("review-tab")).toContain("No changes to review.");
    expect(target.querySelector("[data-testid=review-decision]")).toBeNull();
  });

  it("shows no decision bar while the agent still works on the changes, and Keep's key does nothing", async () => {
    const sessions = { taskUndecided: (id: string) => id === "s1" } as unknown as AgentSessions;
    const { core } = await setup(review("r1"), { tab: false, sessions });
    expect(target.querySelector("[data-testid=review-decision]")).toBeNull();
    press("KeyK", { metaKey: true, ctrlKey: true, shiftKey: true });
    await settle();
    expect(core.sent("review.approve")).toHaveLength(0);
  });

  it("plays the agent's recording frame by frame, at the pace it was recorded", async () => {
    const core = new FakeReviewCore();
    core.items = [review("r1")];
    const frames = [
      { ms: 0, jpeg: "AAAA" },
      { ms: 400, jpeg: "BBBB" },
      { ms: 1500, jpeg: "CCCC" },
    ];
    core.recordings.set("s1", [
      { id: 3, url: "http://localhost:5173/", title: "Shop", frames: 3, ms: 1600, shown: frames },
    ]);
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const task = new OpenReview(inbox, "s1", () => [], new ReviewReads());
    app = mount(TestHost, { target, props: { transport: core, review: task } });
    await settle();
    const line = named("Recording from the agent's browser, 2 s");
    expect(line?.getAttribute("aria-expanded")).toBe("false");
    const shown = () => target.querySelector("[data-testid=inbox-recording-frame]")?.getAttribute("src");
    vi.useFakeTimers();
    try {
      line?.click();
      for (let i = 0; i < 4; i++) {
        flushSync();
        await vi.advanceTimersByTimeAsync(0);
      }
      flushSync();
      expect(shown()).toBe("data:image/jpeg;base64,AAAA");
      vi.advanceTimersByTime(400);
      flushSync();
      expect(shown()).toBe("data:image/jpeg;base64,BBBB");
      // Reviews refresh while it plays: it goes on where it was.
      void inbox.recheck();
      for (let i = 0; i < 4; i++) {
        flushSync();
        await vi.advanceTimersByTimeAsync(0);
      }
      expect(shown()).toBe("data:image/jpeg;base64,BBBB");
      expect(core.sent("browser.recording")).toHaveLength(1);
      vi.advanceTimersByTime(1100);
      flushSync();
      expect(shown()).toBe("data:image/jpeg;base64,CCCC");
      // At the end it stops; Play starts it again from the first frame.
      named("Play")?.click();
      flushSync();
      expect(shown()).toBe("data:image/jpeg;base64,AAAA");
    } finally {
      vi.useRealTimers();
    }
  });

  it("draws a new plot and a new table from the task's copy instead of their diffs", async () => {
    const core = new FakeReviewCore();
    core.items = [
      review("r1", {
        mode: "isolated",
        files: [change("out/plot.png", { kind: "added" }), change("out/result.csv", { kind: "added" })],
      }),
    ];
    core.copyFiles.set("out/plot.png", {
      kind: "binary",
      mime: "image/png",
      base64: "iVBORw0KGgo=",
    });
    core.copyFiles.set("out/result.csv", { kind: "text", text: "x,y\n1,2\n" });
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const task = new OpenReview(inbox, "s1", () => [], new ReviewReads());
    app = mount(TestHost, { target, props: { transport: core, review: task } });
    await settle();
    press("ArrowDown", { key: "ArrowDown", altKey: true });
    await settle();
    expect(target.querySelector("[data-testid=copy-file] img")?.getAttribute("src")).toBe(
      "data:image/png;base64,iVBORw0KGgo=",
    );
    press("ArrowDown", { key: "ArrowDown", altKey: true });
    await settle();
    const cells = [...target.querySelectorAll("[data-testid=copy-file] tr")].map((r) => r.textContent);
    expect(cells).toEqual(["xy", "12"]);
    expect(core.sent("review.file").map((r) => r.params)).toEqual([
      { id: "r1", path: "out/plot.png" },
      { id: "r1", path: "out/result.csv" },
    ]);
  });

  it("counts a file that only moved as read, with no Mark as read", async () => {
    const moved = change("docs/plan.md", { kind: "renamed", from: "plan.md", additions: 0, deletions: 0 });
    await setup(review("r1", { mode: "isolated", files: [moved, change("README.md")] }));
    expect(named("Summary")?.textContent).toContain("1 of 2 read");
    const marks = new Map<string, boolean>();
    for (let i = 0; i < 2; i++) {
      press("ArrowDown", { key: "ArrowDown", altKey: true });
      await settle();
      const name = target.querySelector("[data-testid=review-file] h3")?.textContent ?? "";
      marks.set(name, target.querySelector("[data-testid=review-mark-read]") !== null);
    }
    expect(Object.fromEntries(marks)).toEqual({ "plan.md": false, "README.md": true });
  });

  it("shows a check that would run as the person whole, and runs the command seen on Run it", async () => {
    const command = "pnpm test --reporter dot && node scripts/check-everything-in-the-project.mjs";
    const { core } = await setup(review("r1", { check: { state: "asks", command } }));
    expect(text("check-asks")).toContain(command);
    named("Run it")?.click();
    await settle();
    expect(core.sent("review.run_check").map((c) => c.params)).toEqual([{ id: "r1", command }]);
  });

  it("opens on the summary, walks the files with Alt+Down, marks one read, keeps with the keys once and undoes", async () => {
    const { core, task, workspace } = await setup(
      review("r1", {
        mode: "isolated",
        summary: "Done: renamed the plan\nLeft: nothing",
        check: { state: "passed", command: "pnpm test" },
        files: [change("src/billing/plan.ts"), change("README.md")],
      }),
    );
    expect(text("review-summary")).toContain("Renamed the plan");
    expect(text("review-summary")).toContain("pnpm test");
    const rows = [...target.querySelectorAll("nav button.file")].map((b) => b.textContent?.replace(/\s+/g, " ").trim());
    expect(rows).toEqual(["plan.ts +1 −1 src/billing", "README.md +1 −1"]);

    press("ArrowDown", { key: "ArrowDown", altKey: true });
    await settle();
    expect(target.querySelector("[data-testid=review-file] h3")?.textContent).toBe("plan.ts");
    expect(text("review-file")).toContain("the readme");
    named("Mark as read")?.click();
    await settle();
    expect(target.querySelector("[data-testid=review-mark-read]")?.getAttribute("aria-pressed")).toBe("true");
    expect(named("Summary")?.textContent).toContain("1 of 2 read");

    expect(text("review-decision")).toContain("Keep adds these changes to your project. Nothing is pushed.");
    // Typing in a field, the key is the field's: nothing is kept.
    const field = document.body.appendChild(document.createElement("textarea"));
    field.focus();
    press("KeyK", { key: "K", ctrlKey: true, shiftKey: true });
    await settle();
    expect(core.sent("review.approve")).toHaveLength(0);
    field.remove();
    press("KeyK", { key: "K", ctrlKey: true, shiftKey: true });
    named("Keep changes")?.click();
    await settle();
    expect(core.sent("review.approve")).toHaveLength(1);
    expect(document.activeElement?.textContent).toBe("Kept. In your folder, not committed yet.");
    expect(task.file?.file.path).toBe("src/billing/plan.ts");

    // Commit… beside Undo opens the project's Git, where the kept files wait.
    target.querySelector<HTMLButtonElement>("[data-testid=review-commit]")?.click();
    expect(workspace.side).toMatchObject({ open: true, tab: "changes", scope: "project" });
    target.querySelector<HTMLButtonElement>("[data-testid=review-undo]")?.click();
    await settle();
    expect(core.sent("review.undo_keep")).toHaveLength(1);
    expect(target.querySelector("[data-testid=review-commit]")).toBeNull();
    expect(named("Keep changes")).toBeTruthy();
    // The gone Undo says what happened and leaves the focus on the decision bar, not the page.
    expect(announced.text).toBe("Undone. The changes wait for your decision again.");
    expect(document.activeElement?.closest("[data-testid=review-decision]")).toBeTruthy();
  });

  it("starts a new round after a Keep without the last round's Kept line", async () => {
    const { core } = await setup(review("r1", { mode: "isolated", files: [change("README.md")] }));
    named("Keep changes")?.click();
    await settle();
    expect(core.sent("review.approve")).toHaveLength(1);
    // The agent went on and made more changes: a fresh decision, not "Kept." above it.
    core.items.unshift(review("r2", { mode: "isolated", files: [change("NOTES.md")] }));
    core.emit({ type: "review.changed", data: { project: "p1", id: "r2" } });
    await settle();
    expect(text("review-decision")).not.toContain("Kept.");
    expect(named("Keep changes")).toBeTruthy();
  });

  it("keeps the result line when a second bar mounts on the same round", async () => {
    const { core, task } = await setup(review("r1", { mode: "isolated", files: [change("README.md")] }));
    task.said = "Kept spark-web. 1 repository waits.";
    const other = target.appendChild(document.createElement("div"));
    const second = mount(TestHost, { target: other, props: { transport: core, review: task, tab: false } });
    await settle();
    expect(task.said).toBe("Kept spark-web. 1 repository waits.");
    unmount(second);
  });

  it("shows a failed check's output under its row in the Summary, read once while the task changes", async () => {
    const failed = review("r1", { check: { state: "failed", command: "make test", detail: "exit code 2" } });
    const core = new FakeReviewCore();
    core.items = [failed];
    core.checkLogs.set("r1", ["test a ... FAILED"]);
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const task = new OpenReview(inbox, "s1", () => [], new ReviewReads());
    app = mount(TestHost, { target, props: { transport: core, review: task, workspace: new Workspace() } });
    await settle();
    const out = () => target.querySelector("[data-testid=review-summary] [data-testid=check-output] pre")?.textContent;
    expect(out()).toBe("test a ... FAILED");
    core.items = [{ ...failed, summary: "Tried again." }];
    await inbox.show("p1");
    await settle();
    expect(out()).toBe("test a ... FAILED");
    expect(core.sent("review.check_log")).toHaveLength(1);
  });

  it("makes fixing a failed check the main button, ticks protected files once seen, and discards a copy at once", async () => {
    const { core } = await setup(
      review("r1", {
        mode: "isolated",
        fingerprint: "f1",
        check: { state: "failed", command: "pnpm test", detail: "2 failed" },
        files: [change("README.md"), change(".claude/settings.json", { protected: true })],
      }),
    );
    const tick = () => target.querySelector<HTMLInputElement>("input[type=checkbox]");
    expect(tick()?.disabled).toBe(true);
    press("ArrowDown", { key: "ArrowDown", altKey: true });
    await settle();
    expect(tick()?.disabled).toBe(false);

    expect(named("Keep changes")).toBeUndefined();
    expect(named("Ask for changes")).toBeUndefined();
    expect(named("Ask the agent to fix it")?.classList.contains("primary")).toBe(true);
    named("Ask the agent to fix it")?.click();
    await settle();
    named("Ask the agent to fix it")?.click();
    await settle();
    expect(core.sent("review.comment")).toHaveLength(1);
    expect(text("review-decision")).toContain("Sent to the agent.");

    const more = () => target.querySelector<HTMLButtonElement>("[data-testid=review-more]");
    const discard = async () => {
      more()?.click();
      await settle();
      named("Discard")?.click();
      await settle();
    };
    // Discard acts at once: Undo brings the work back, so nothing asks first.
    await discard();
    expect(core.sent("review.reject")).toHaveLength(1);
    expect(text("review-decision")).toContain("Discarded.");
  });

  it("sends focus back to Ask for changes when its box closes unsent, by Esc or Cancel", async () => {
    await setup(review("r1", { mode: "isolated", files: [change("README.md")] }), { tab: false });
    for (const close of ["Escape", "Cancel"]) {
      named("Ask for changes")?.click();
      await settle();
      const box = target.querySelector<HTMLTextAreaElement>("textarea");
      expect(document.activeElement).toBe(box);
      if (close === "Escape") box?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
      else named("Cancel")?.click();
      await settle();
      expect(document.activeElement).toBe(named("Ask for changes"));
    }
  });

  it("shows a moved project as a banner on the summary and makes Bring in the main button while files clash", async () => {
    const { core } = await setup(
      review("r1", { mode: "isolated", behind: { files: 3, clashes: ["a.ts"] }, files: [change("a.ts")] }),
    );
    expect(text("review-summary")).toContain("Your project changed");
    expect(target.querySelector("[data-testid=inbox-update]")).toBeNull();
    expect(named("Keep anyway")).toBeTruthy();
    target.querySelector<HTMLButtonElement>("[data-testid=review-bring-in]")?.click();
    await settle();
    expect(core.sent("review.update")).toHaveLength(1);
    expect(target.querySelector("[data-testid=inbox-update-conflicts]")).toBeTruthy();
    expect(named("Keep changes")).toBeTruthy();
  });

  it("keeps a split task's only part with protected files by Keep and its tick, as on the part's own page", async () => {
    const core = new FakeReviewCore();
    core.items = [
      review("r2", {
        session: "s2",
        mode: "isolated",
        files: [change("a.md"), change(".github/workflows/main.yaml", { protected: true })],
      }),
    ];
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const reads = new ReviewReads();
    const task = new OpenReview(inbox, "lead", () => [], reads);
    task.parts = () => [{ session: "s2", name: "setup", working: false }];
    // The part's changes were on screen, its workflow file too.
    new OpenReview(inbox, "s2", () => [], reads).sawChanges();
    const item = task.open[0] as ReviewItem;
    for (const f of item.files) task.looksAt(item).saw(item, f, item.fingerprint);
    app = mount(TestHost, { target, props: { transport: core, review: task, workspace: new Workspace(), tab: false } });
    await settle();
    expect(target.querySelector("[data-testid=review-open-part]")).toBeNull();
    expect(text("review-decision")).not.toContain("keep each agent on its own");
    const tick = target.querySelector<HTMLInputElement>("input[type=checkbox]");
    expect(tick?.disabled).toBe(false);
    tick?.click();
    await settle();
    named("Keep changes")?.click();
    await settle();
    expect(core.sent("review.approve").map((c) => c.params)).toEqual([
      { id: "r2", commit: null, include_protected: true },
    ]);
  });

  it("puts the count on Show changes for a split task, with no line above that says it again", async () => {
    const core = new FakeReviewCore();
    core.items = [review("r2", { session: "s2", mode: "isolated", files: [change("a.md"), change("b.md")] })];
    const inbox = new ReviewInbox(core);
    await inbox.show("p1");
    const task = new OpenReview(inbox, "lead", () => [], new ReviewReads());
    task.parts = () => [{ session: "s2", name: "docs", working: false }];
    app = mount(TestHost, { target, props: { transport: core, review: task, workspace: new Workspace(), tab: false } });
    await settle();
    const show = target.querySelector("[data-testid=review-show-changes]");
    expect(show?.textContent?.replace(/\s+/g, " ").trim()).toBe("Show changes · 2");
    expect(text("review-decision")).not.toContain("files changed");
  });

  it("keeps a part of a split task whose files the project changed too without Bring in: the core merges", async () => {
    const { core } = await setup(
      review("r1", {
        mode: "isolated",
        behind: { files: 1, clashes: ["a.ts"], merges: true },
        files: [change("a.ts")],
      }),
    );
    expect(text("review-summary")).not.toContain("Your project changed");
    expect(target.querySelector("[data-testid=review-bring-in]")).toBeNull();
    expect(named("Keep anyway")).toBeUndefined();
    named("Keep changes")?.click();
    await settle();
    expect(core.sent("review.approve")).toHaveLength(1);
  });

  it("offers Keep at once with Show changes in More, and counts what was read of a big change", async () => {
    let asked = 0;
    const files = Array.from({ length: 12 }, (_, i) => change(`src/f${i}.ts`));
    const { core, task } = await setup(review("r1", { mode: "isolated", files }), {
      tab: false,
      onshow: () => {
        asked++;
        task.sawChanges();
      },
    });
    const buttons = () =>
      [...target.querySelectorAll(".decide > button, .decide .more > button")].map((b) => b.textContent?.trim());
    // Two answers in the row; Show changes and Discard wait in More.
    expect(buttons()).toEqual(["", "Ask for changes", "Keep changes"]);
    expect(text("review-decision")).toContain("12 files changed.");
    target.querySelector<HTMLButtonElement>("[data-testid=review-more]")?.click();
    await settle();
    named("Show changes")?.click();
    await settle();
    expect(asked).toBe(1);
    expect(buttons()).toEqual(["", "Ask for changes", "Keep changes"]);
    expect(text("review-decision")).toContain("0 of 12 read. Keep adds these changes");
    // The Keep key keeps, seen or not: Undo takes it back.
    press("KeyK", { key: "K", ctrlKey: true, shiftKey: true });
    await settle();
    expect(core.sent("review.approve")).toHaveLength(1);
  });

  it("says why Ovra left the changes for the person", async () => {
    await setup(
      review("r1", { mode: "isolated", files: [change("cart.js")], held: { kind: "clash", files: ["cart.js"] } }),
      { tab: false },
    );
    expect(text("review-decision")).toContain("Not kept automatically: cart.js changed in your project too.");
    expect(named("Keep changes")).toBeTruthy();
  });

  it("says in the bar that git's settings changed, while Keep needs no look at the changes", async () => {
    await setup(
      review("r1", {
        mode: "isolated",
        files: [change("a.ts")],
        git_changes: [{ path: ".git/hooks/pre-commit", kind: "added" }],
      }),
      { tab: false },
    );
    expect(text("review-decision")).toContain("Git hooks run programs when you commit or push");
  });
});

describe("a big change", () => {
  it("counts as shown once a file's diff was on screen, not only its summary", async () => {
    const files = Array.from({ length: 12 }, (_, i) => change(`src/f${i}.ts`));
    const { task } = await setup(review("r1", { mode: "isolated", files }));
    expect(task.file).toBeNull();
    expect(task.shown).toBe(false);
    task.show(task.list.files[0]?.key ?? null);
    await settle();
    expect(task.shown).toBe(true);
  });
});

describe("a small change in a narrow side", () => {
  /** Runs `test` in a side 400 px wide: jsdom lays nothing out, so its width is told here. */
  async function narrow(test: () => Promise<void>): Promise<void> {
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", {
      configurable: true,
      get(this: HTMLElement) {
        return this.classList.contains("frame") ? 400 : 0;
      },
    });
    const observed = globalThis.ResizeObserver;
    globalThis.ResizeObserver = class {
      constructor(private readonly seen: ResizeObserverCallback) {}
      observe(): void {
        this.seen([], this as unknown as ResizeObserver);
      }
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
    try {
      await test();
    } finally {
      if (width) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
      globalThis.ResizeObserver = observed;
    }
  }

  it("reads as one stream: the summary, every file's diff with its own Mark as read, folded groups as a line", () =>
    narrow(async () => {
      const files = [change("src/plan.ts"), change("README.md"), change("dist/app.min.js")];
      const { task } = await setup(review("r1", { mode: "isolated", summary: "Done: renamed the plan", files }));
      expect(target.querySelector("[data-testid=review-tab]")?.classList.contains("stream")).toBe(true);
      expect(target.querySelector("[data-testid=review-summary]")).not.toBeNull();
      const shown = () => [...target.querySelectorAll("[data-testid=review-file] h3")].map((h) => h.textContent);
      expect(shown()).toEqual(["plan.ts", "README.md"]);
      expect(target.querySelector("[aria-label='Next file']")).toBeNull();
      // Each file is marked read on its own.
      target.querySelectorAll<HTMLButtonElement>("[data-testid=review-mark-read]")[1]?.click();
      flushSync();
      expect([...task.read]).toEqual([task.list.files.find((f) => f.name === "README.md")?.key]);
      // The generated file stays folded until opened.
      named("Generated files")?.click();
      await settle();
      expect(shown()).toEqual(["plan.ts", "README.md", "app.min.js"]);
      expect(task.shown).toBe(true);
    }));

  it("counts a protected file as seen only once its diff came into view", () =>
    narrow(async () => {
      const views: IntersectionObserverCallback[] = [];
      const intersecting = globalThis.IntersectionObserver;
      globalThis.IntersectionObserver = class {
        constructor(seen: IntersectionObserverCallback) {
          views.push(seen);
        }
        observe() {}
        disconnect() {}
      } as unknown as typeof IntersectionObserver;
      try {
        const item = review("r1", { files: [change(".envrc", { protected: true })] });
        const { task } = await setup(item);
        expect(task.looksAt(item).unseen(item)).toHaveLength(1);
        for (const seen of views)
          seen([{ isIntersecting: true } as IntersectionObserverEntry], {} as IntersectionObserver);
        flushSync();
        expect(task.looksAt(item).unseen(item)).toHaveLength(0);
      } finally {
        globalThis.IntersectionObserver = intersecting;
      }
    }));
});
