import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { mainView } from "../shell/main-view.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { change, FakeReviewCore, review } from "./fake-review";
import TestHost from "./TestHost.svelte";

// jsdom has no ResizeObserver, which the diff's `bind:clientHeight` uses.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  mainView.close(false);
  if (app) unmount(app);
  app = null;
});

async function settle() {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await Promise.resolve();
  }
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

const $ = (selector: string) => target.querySelector<HTMLElement>(selector);
const files = () => [...target.querySelectorAll<HTMLElement>("[data-file]")].map((f) => f.dataset.file);
const scope = (name: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("[data-testid=step-scope] button")].find(
    (b) => b.textContent === name,
  );

it("shows only the last step's files and diffs when asked, and all changes again", async () => {
  const core = new FakeReviewCore();
  core.items = [
    review("r1", {
      mode: "isolated",
      last_step: true,
      files: [change("a.ts"), change("b.ts"), change("c.ts", { kind: "added", additions: 9, deletions: 0 })],
    }),
    review("r2", { session: "s2" }),
  ];
  core.lastSteps.set("r1", [change("c.ts", { additions: 2, deletions: 0 })]);
  core.stepPatches.set("c.ts", "--- a/c.ts\n+++ b/c.ts\n@@ -1 +1,2 @@\n one\n+the last step\n");
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  mainView.show("reviews");
  await settle();

  expect(scope("All changes")?.getAttribute("aria-pressed")).toBe("true");
  expect(files()).toHaveLength(3);
  scope("Last step")?.click();
  await settle();
  expect(files()).toEqual(["c.ts"]);
  expect($("[data-file='c.ts']")?.textContent).toContain("+2");
  expect($("[data-testid=inbox-diff]")?.textContent).toContain("the last step");
  expect(core.sent("review.diff").at(-1)?.params).toEqual({ id: "r1", path: "c.ts", last_step: true });

  // An item with one turn has nothing to choose: all its changes show.
  ($("[data-item=r2]") as HTMLButtonElement | null)?.click();
  await settle();
  expect($("[data-testid=step-scope]")).toBeNull();
  expect(files()).toEqual(["README.md"]);

  ($("[data-item=r1]") as HTMLButtonElement | null)?.click();
  await settle();
  scope("All changes")?.click();
  await settle();
  expect(files()).toHaveLength(3);
  expect(core.sent("review.last_step")).toHaveLength(1);
});
