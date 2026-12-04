import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { change, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import type { Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { taskItems } from "../review/model";
import { Workspace } from "../shell/workspace.svelte";
import { baseName, changedRepos, changeWord, shownFile } from "./changes";
import TaskCodeHost from "./TaskCodeHost.svelte";

it("lists a task's repositories main first, its files by path, and keeps the chosen file while it is changed", () => {
  const web = review("r2", {
    project: "web",
    session: "t",
    files: [change("b.ts"), change("a.ts")],
    task_repos: ["api", "web"],
  });
  const api = review("r1", {
    project: "api",
    session: "t",
    files: [change("z/x.rs", { kind: "added" })],
    task_repos: ["api", "web"],
  });
  const repos = changedRepos(taskItems("t", [web, api]));
  expect(repos.map((r) => r.project)).toEqual(["api", "web"]);
  expect(repos[1]?.files.map((f) => f.path)).toEqual(["a.ts", "b.ts"]);
  expect(shownFile(repos[1], "b.ts")?.path).toBe("b.ts");
  expect(shownFile(repos[1], "gone.ts")?.path).toBe("a.ts");
  expect(shownFile(undefined, "a.ts")).toBeNull();
  expect(changeWord(change("a", { additions: 3, deletions: 0 }))).toBe("+3 −0");
  expect(changeWord(change("a", { kind: "added" }))).toBe("New");
  expect(baseName("crates/core/src/lib.rs")).toBe("lib.rs");
});

// jsdom has no ResizeObserver, which the diff's `bind:clientHeight` uses.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
});

it("shows one changed file's diff at a time, read-only, and leads to the review and the whole project", async () => {
  const calls: Request[] = [];
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      if (request.method === "review.diff") {
        const { path } = request.params;
        if (path === "broken.ts") return Promise.reject(new CoreError({ code: "not_found", message: "gone" }));
        return Promise.resolve({
          type: "review.diff",
          data: { path, patch: `--- a/${path}\n+++ b/${path}\n@@ -1 +1 @@ fn main\n-old line\n+new line\n` },
        });
      }
      return Promise.reject(new CoreError({ code: "not_found", message: request.method }));
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  reviewInbox(transport).items = [
    review("r1", { mode: "isolated", files: [change("src/b.ts"), change("broken.ts")] }),
    review("other", { session: "s2", files: [change("nope.ts")] }),
  ];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openSheet({ kind: "task", session: "s1", tab: "code" });
  const target = document.createElement("div");
  document.body.replaceChildren(target);
  app = mount(TaskCodeHost, { target, props: { transport, workspace, session: "s1" } });
  const settle = async () => {
    for (let i = 0; i < 6; i++) {
      flushSync();
      await Promise.resolve();
    }
  };
  await settle();
  const $ = (selector: string) => target.querySelector<HTMLElement>(selector);
  const rows = () => [...target.querySelectorAll<HTMLButtonElement>(".row")];

  // Only this task's files, by path; one repository needs no tabs.
  expect(rows().map((r) => r.title)).toEqual(["broken.ts", "src/b.ts"]);
  expect($("[role=tablist]")).toBeNull();
  expect($("h3")?.textContent?.replace(/\s+/g, " ").trim()).toBe("2 changed files in the task's copy");
  // The first is shown, but nothing was clicked: a narrow place shows the list alone.
  expect($(".task-code")?.hasAttribute("data-opened")).toBe(false);
  // Its load failed, and says so.
  expect($("[role=alert]")?.textContent).toBe("Could not show the changes of broken.ts. gone");

  rows()[1]?.click();
  await settle();
  expect(rows()[1]?.getAttribute("aria-current")).toBe("true");
  // A clicked file takes the list's place in a narrow place, under one heading of its own.
  expect($(".task-code")?.hasAttribute("data-opened")).toBe(true);
  expect($(".file")?.getAttribute("aria-label")).toBe("Changes in src/b.ts");
  expect($(".title .name")?.textContent).toBe("b.ts");
  expect($(".folder")?.textContent).toBe("src");
  expect($(".file-head .word")?.textContent).toBe("+1 −1");
  // The diff says where it starts in words, not "@@", and has no second summary.
  expect($(".diff")?.textContent).toContain("new line");
  expect($(".diff .place")?.textContent).toBe("Line 1 · fn main");
  expect($(".diff")?.textContent).not.toContain("@@");
  expect($("[data-testid=patch-summary]")).toBeNull();
  // Read-only: no git, no discard, no comment controls in the tab.
  const own = [...target.querySelectorAll("button")].filter((b) => !b.closest(".diff"));
  expect(own.map((b) => b.getAttribute("aria-label") || b.title || b.textContent?.trim())).toEqual([
    "broken.ts",
    "src/b.ts",
    "Back to the list",
    "Previous file: broken.ts",
    "Next file",
    "Opens the project as it is on your disk. Closing it brings you back here.",
    "Open review",
  ]);
  expect(own.find((b) => b.getAttribute("aria-label") === "Next file")?.disabled).toBe(true);

  // Esc goes back to the list.
  $(".file")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  await settle();
  expect($(".task-code")?.hasAttribute("data-opened")).toBe(false);
  // The previous-file button opens the file before it.
  rows()[1]?.click();
  await settle();
  own.find((b) => b.getAttribute("aria-label") === "Previous file: broken.ts")?.click();
  await settle();
  expect(rows()[0]?.getAttribute("aria-current")).toBe("true");
  expect($(".task-code")?.hasAttribute("data-opened")).toBe(true);

  // The whole project opens over the task, and Close comes back to it.
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Open the whole project")?.click();
  expect(workspace.place.sheet).toEqual({ kind: "code" });
  workspace.closeSheet();
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Open review")?.click();
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "review" });
  expect(calls.filter((c) => c.method === "review.diff").map((c) => c.params)).toEqual([
    { id: "r1", path: "broken.ts" },
    { id: "r1", path: "src/b.ts" },
    // Back shows the first file beside the list in a wide place.
    { id: "r1", path: "broken.ts" },
    { id: "r1", path: "src/b.ts" },
    { id: "r1", path: "broken.ts" },
  ]);
});

it("says a task in the person's folder changed the folder, not a copy", async () => {
  const transport: Transport = {
    call: (() => Promise.reject(new CoreError({ code: "not_found", message: "x" }))) as Transport["call"],
    onEvent: () => () => {},
  };
  reviewInbox(transport).items = [review("r1", { mode: "direct", files: [change("a.ts")] })];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const target = document.createElement("div");
  document.body.replaceChildren(target);
  app = mount(TaskCodeHost, { target, props: { transport, workspace, session: "s1" } });
  flushSync();
  expect(target.querySelector("h3")?.textContent?.replace(/\s+/g, " ").trim()).toBe("1 changed file in your folder");
  // The heading says it once: nothing to keep, so no Open review.
  expect(target.querySelector(".foot")?.textContent?.trim()).toBe("Open the whole project");
});
