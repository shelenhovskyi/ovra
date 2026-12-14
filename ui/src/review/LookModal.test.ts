import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { change, FakeReviewCore, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import type { Request, ResponseFor, ReviewItem } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import LookTestHost from "./LookTestHost.svelte";
import { lookQueue } from "./look-queue.svelte";

HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.open = false;
};
// jsdom has no ResizeObserver, which a file's diff (`PatchView`) uses.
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
  for (let i = 0; i < 6; i++) {
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  flushSync();
}

async function setup(items: ReviewItem[]) {
  const core = new FakeReviewCore();
  core.items = items;
  await reviewInbox(core).show("p1");
  const workspace = new Workspace();
  app = mount(LookTestHost, { target, props: { transport: core, workspace } });
  await settle();
  return { core, workspace, queue: lookQueue(core) };
}

const look = () => target.querySelector<HTMLDialogElement>("[data-testid=look]");
const words = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";
const button = (name: string) =>
  [...(look()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => words(b) === name);

it("shows the work's before and after, what was done and checked; the diff is the Changes tab's", async () => {
  const { core, queue } = await setup([
    review("r1", {
      summary: "- Each horse's page shows 12 weeks\n- A dashed line marks the goal",
      files: [change("a.ts")],
    }),
  ]);
  core.shots.set("s1", [
    { id: 1, url: "http://localhost/", title: "Horses", png: "AAAA" },
    { id: 2, url: "http://localhost/luna", title: "Luna", png: "BBBB" },
  ]);
  queue.look("s1");
  await settle();
  expect(look()?.open).toBe(true);
  expect([...(look()?.querySelectorAll("[data-testid=look-summary] li") ?? [])].map(words)).toEqual([
    "Each horse's page shows 12 weeks",
    "A dashed line marks the goal",
  ]);
  expect([...(look()?.querySelectorAll("img") ?? [])].map((i) => i.alt)).toEqual(["Before: Horses", "After: Luna"]);
  expect(look()?.querySelector("[role=tab][aria-selected=true]")?.textContent).toBe("Summary");

  button("Changes1")?.click();
  await settle();
  expect(look()?.querySelector("[data-testid=look-summary]")).toBeNull();
  expect(words(look()?.querySelector("[role=tabpanel]"))).toContain("a.ts");
});

it("says how the work was checked in the agent's words first, the commands folded under it", async () => {
  const { queue } = await setup([
    review("r1", {
      summary:
        "Done: Έκδοση: Flutter 3.50.2.\nChecked: Τα τεστ ίδια όπως πριν.\nLeft: Μετάβαση material χωριστά. Δεν ελέγχθηκε το iOS.",
      files: [change("a.ts")],
      check: { state: "passed", command: "fvm flutter test 2>&1 | tail -3" },
    }),
  ]);
  queue.look("s1");
  await settle();
  const checked = look()?.querySelector("[data-testid=look-checked]");
  expect(words(checked?.querySelector(".said"))).toBe("Τα τεστ ίδια όπως πριν.");
  const folded = checked?.querySelector<HTMLDetailsElement>("details.ran");
  expect(folded?.open).toBe(false);
  expect(words(folded?.querySelector("summary"))).toBe("1 check ran and passed");
  expect(words(checked?.querySelector(".checks li .what > span"))).toBe("Project check · flutter test");
  expect(checked?.querySelector("pre")?.textContent).toBe("fvm flutter test 2>&1 | tail -3");
  expect(look()?.querySelector(".done strong")?.textContent).toBe("Έκδοση:");
  expect([...(look()?.querySelectorAll("[data-testid=look-left] li") ?? [])].map(words)).toEqual([
    "Μετάβαση material χωριστά.",
    "Δεν ελέγχθηκε το iOS.",
  ]);
});

it("shows why a failed check failed: the failing lines and the end, the whole log and Copy one press away", async () => {
  const { core, queue } = await setup([
    review("r1", { files: [change("a.ts")], check: { state: "failed", command: "make test", detail: "exit code 2" } }),
  ]);
  const filler = Array.from({ length: 30 }, (_, i) => `ok ${i}`);
  core.checkLogs.set("r1", ["test a::b ... \u001b[31mFAILED\u001b[0m", ...filler, "make: *** [test] Error 2"]);
  queue.look("s1");
  await settle();
  const checked = look()?.querySelector("[data-testid=look-checked]");
  expect(checked?.querySelector<HTMLDetailsElement>("details.ran")?.open).toBe(true);
  const out = () => checked?.querySelector("[data-testid=check-output] pre")?.textContent?.split("\n") ?? [];
  expect(out()).toEqual(["test a::b ... FAILED", "…", ...filler.slice(-19), "make: *** [test] Error 2"]);
  const shown = (name: string) =>
    [...(checked?.querySelectorAll<HTMLButtonElement>("[data-testid=check-output] button") ?? [])].find(
      (b) => b.textContent === name,
    );
  shown("Show all")?.click();
  await settle();
  expect(out()).toHaveLength(32);
  const writeText = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  shown("Copy")?.click();
  await settle();
  expect(writeText).toHaveBeenCalledWith(["test a::b ... FAILED", ...filler, "make: *** [test] Error 2"].join("\n"));
});

it("keeps the work and goes on to the next task; after the last the window closes", async () => {
  const core = new FakeAgentCore();
  const one = core.addSession("p1", "Weight chart", { state: "idle" });
  const two = core.addSession("p1", "Faster start", { state: "idle" });
  core.reviews = [
    review("r1", { session: one.id, files: [change("a.ts")], ready_ms: Date.now() }),
    review("r2", { session: two.id, files: [change("b.ts")], ready_ms: Date.now() }),
  ];
  await agentSessions(core).show("p1");
  await reviewInbox(core).show("p1");
  app = mount(LookTestHost, { target, props: { transport: core, workspace: new Workspace() } });
  const queue = lookQueue(core);
  await settle();
  expect(queue.list.map((e) => e.lead)).toEqual([one.id, two.id]);
  queue.lookAll();
  await settle();
  expect(words(look()?.querySelector("[data-testid=look-count]"))).toBe("1 of 2");
  expect(words(look()?.querySelector("h2"))).toBe("Weight chart");
  const keep = () =>
    [...(look()?.querySelectorAll<HTMLButtonElement>("[data-testid=look-footer] button") ?? [])].find((b) =>
      words(b).startsWith("Keep"),
    );
  keep()?.click();
  await settle();
  expect(core.calls.filter((c) => c.method === "review.approve").map((c) => c.params)).toMatchObject([{ id: "r1" }]);
  expect(words(look()?.querySelector("h2"))).toBe("Faster start");
  expect(words(look()?.querySelector("[data-testid=look-count]"))).toBe("2 of 2");
  keep()?.click();
  await settle();
  expect(queue.looking).toBeNull();
});

/** The agents' fake whose Keep answers only when the test lets it, as a Keep that still copies and commits. */
class SlowKeepCore extends FakeAgentCore {
  #held: (() => void)[] = [];
  override async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    if (request.method === "review.approve") await new Promise<void>((go) => this.#held.push(go));
    return super.call(request);
  }
  /** Lets every held Keep answer. */
  release(): void {
    for (const go of this.#held.splice(0)) go();
  }
}

it("a Keep that ends after the person went on to another task leaves that task on screen", async () => {
  const core = new SlowKeepCore();
  const one = core.addSession("p1", "Weight chart", { state: "idle" });
  const two = core.addSession("p1", "Faster start", { state: "idle" });
  core.reviews = [
    review("r1", { session: one.id, files: [change("a.ts")], ready_ms: Date.now() }),
    review("r2", { session: two.id, files: [change("b.ts")], ready_ms: Date.now() }),
  ];
  await agentSessions(core).show("p1");
  await reviewInbox(core).show("p1");
  app = mount(LookTestHost, { target, props: { transport: core, workspace: new Workspace() } });
  const queue = lookQueue(core);
  await settle();
  queue.look(one.id);
  await settle();
  button("Keep changes")?.click();
  await settle();
  // The person closes the window while the Keep runs and opens the other task.
  queue.close();
  await settle();
  queue.look(two.id);
  await settle();
  core.release();
  await settle();
  expect(core.calls.filter((c) => c.method === "review.approve").map((c) => c.params)).toMatchObject([{ id: "r1" }]);
  expect(queue.current).toBe(two.id);
  expect(words(look()?.querySelector("h2"))).toBe("Faster start");
});

it("opens a task of another open project in its project, so its summary and Keep show", async () => {
  const core = new FakeAgentCore();
  core.projects.push({ id: "p2", name: "flutter", root: "/flutter", last_opened_ms: null, trusted: false });
  const task = core.addSession("p2", "Prototype", { state: "idle" });
  core.reviews = [
    review("r1", {
      project: "p2",
      session: task.id,
      summary: "- The prototype page opens",
      files: [change("a.ts")],
      ready_ms: Date.now(),
    }),
  ];
  await agentSessions(core).show("p2");
  const workspace = new Workspace();
  workspace.project = core.projects[0] ?? null;
  app = mount(LookTestHost, { target, props: { transport: core, workspace } });
  await settle();
  lookQueue(core).look(task.id);
  await settle();
  expect(workspace.project?.id).toBe("p2");
  expect(words(look()?.querySelector("[data-testid=look-summary] li"))).toBe("The prototype page opens");
  expect(words(look()?.querySelector("[data-testid=look-footer]"))).toContain("Keep");
});

it("Ask for changes closes the window and opens the task, its reply box first", async () => {
  const { workspace, queue } = await setup([review("r1", { files: [change("a.ts")] })]);
  queue.look("s1");
  await settle();
  button("Ask for changes")?.click();
  await settle();
  expect(queue.looking).toBeNull();
  expect(workspace.selected).toBe("s1");
});

it("says a task Ovra kept on its own was kept, with Undo, and leaves the list once seen", async () => {
  const { queue } = await setup([
    review("r1", {
      state: "approved",
      auto_kept: true,
      can_undo_keep: true,
      ready_ms: Date.now(),
      files: [change("a.ts")],
    }),
  ]);
  queue.look("s1");
  await settle();
  const footer = look()?.querySelector("[data-testid=look-footer]");
  expect(words(footer)).toBe("Kept on its own. Undo Done");
  button("Done")?.click();
  await settle();
  expect(queue.looking).toBeNull();
});
