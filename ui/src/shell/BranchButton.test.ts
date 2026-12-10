import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { changed, FakeGitCore, repo } from "../git/fake-git";
import type { Project } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import BranchHarness from "./BranchHarness.svelte";
import { Workspace } from "./workspace.svelte";

let cleanup: (() => void) | null = null;
afterEach(() => {
  cleanup?.();
  cleanup = null;
  document.body.innerHTML = "";
});

const project = (id: string): Project => ({ id, name: id, root: `/work/${id}`, last_opened_ms: null, trusted: true });
const button = () => document.querySelector<HTMLButtonElement>("[data-testid=top-branch]");
/** What the capsule shows in a wide bar: the name and its long words. */
const shown = () =>
  `${button()?.querySelector(".name")?.textContent ?? ""}${button()?.querySelector(".long")?.textContent ?? ""}`;
const statusCalls = (core: FakeGitCore) => core.methods().filter((m) => m === "git.status").length;

function setup(core = new FakeGitCore()) {
  const workspace = new Workspace();
  workspace.project = project("p1");
  const app = mount(BranchHarness, { target: document.body, props: { ovra: { transport: core, workspace } } });
  cleanup = () => unmount(app);
  flushSync();
  return { core, workspace };
}

/** Waits until every `git.status` asked so far has answered, then renders. */
async function settled(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve));
  flushSync();
}

describe("BranchButton", () => {
  it("says what waits beside the branch in words, zeros left out, and a press lists it", async () => {
    const core = new FakeGitCore();
    core.status = repo({
      upstream: "origin/main",
      ahead: 4,
      files: [changed("a.ts"), changed("b.ts"), changed("c.ts")],
    });
    const { workspace } = setup(core);
    const state = () => document.querySelector("[data-testid=top-state]")?.textContent;
    await vi.waitFor(() => expect(state()).toBe(" · 3 changed · 4 to push"));
    expect(button()?.querySelector(".short")?.textContent).toBe(" · 2 to do");
    expect(button()?.getAttribute("aria-label")).toBe("Branch main, 3 files changed, 4 commits to push");

    button()?.click();
    flushSync();
    const box = () => document.querySelector<HTMLElement>("[data-testid=top-sync]");
    const rows = () => [...(box()?.querySelectorAll(".row > p, .what > p") ?? [])].map((p) => p.textContent?.trim());
    expect(rows()).toEqual(["3 files changed, not committed", "4 commits not pushed to origin/main"]);
    box()?.querySelector<HTMLButtonElement>("[data-testid=top-commit]")?.click();
    flushSync();
    expect(workspace.sidebar).toBe("git");
    expect(workspace.place.sheet).toEqual({ kind: "code" });

    // Nothing left: no words, and a press opens the branch menu.
    core.status = repo({ upstream: "origin/main" });
    core.changedFiles();
    await vi.waitFor(() => expect(state()).toBeUndefined());
    button()?.click();
    flushSync();
    expect(box()).toBeNull();
    expect(document.querySelector("#top-branch-menu")).not.toBeNull();
  });

  it("shows what goes out before a push, and pushes it with one more press", async () => {
    const core = new FakeGitCore();
    core.status = repo({ upstream: "origin/main", ahead: 7 });
    core.commits = Array.from({ length: 7 }, (_, i) => ({
      id: `c${i}`,
      author: "Ada",
      time: 0,
      summary: `Change ${i}`,
    }));
    setup(core);
    await vi.waitFor(() => expect(button()?.textContent).toContain("7 to push"));
    button()?.click();
    const box = () => document.querySelector<HTMLElement>("[data-testid=top-sync]");
    await vi.waitFor(() => expect(box()?.querySelectorAll("li")).toHaveLength(6));
    expect(box()?.querySelector(".more")?.textContent).toBe("and 2 more");
    expect(core.calls.find((c) => c.method === "git.log")?.params).toEqual({ project: "p1", limit: 5 });
    // Opening sends nothing: only Push does.
    expect(core.methods()).not.toContain("git.push");

    box()?.querySelector<HTMLButtonElement>("[data-testid=top-push]")?.click();
    await vi.waitFor(() => expect(box()).toBeNull());
    expect(core.methods()).toContain("git.push");
    expect(shown()).toBe("main");
  });

  it("pulls new commits, and leads to Git when both sides have new ones", async () => {
    const core = new FakeGitCore();
    core.status = repo({ upstream: "origin/main", behind: 2 });
    setup(core);
    const box = () => document.querySelector<HTMLElement>("[data-testid=top-sync]");
    await vi.waitFor(() => expect(shown()).toBe("main · 2 to pull"));
    button()?.click();
    flushSync();
    expect(box()?.querySelector(".row > p")?.textContent?.trim()).toBe("2 new commits on origin/main");
    box()?.querySelector<HTMLButtonElement>("[data-testid=top-pull]")?.click();
    await vi.waitFor(() => expect(box()).toBeNull());
    expect(core.methods()).toContain("git.pull");

    // Both sides moved: a fast-forward cannot get them, nor can a push go.
    core.status = repo({ upstream: "origin/main", ahead: 1, behind: 2 });
    core.changedFiles();
    await vi.waitFor(() => expect(shown()).toBe("main · 1 to push · 2 to pull"));
    button()?.click();
    flushSync();
    expect(box()?.querySelector("[data-testid=top-sync-diverged]")?.textContent?.replace(/\s+/g, " ").trim()).toBe(
      "1 commit to push, and origin/main has 2 new commits too. Combine the two in Git first.",
    );
    expect(box()?.querySelector("[data-testid=top-push]")).toBeNull();
    expect(box()?.querySelector("[data-testid=top-pull]")).toBeNull();
  });

  it("says why a push was refused, with a way to Git", async () => {
    const core = new FakeGitCore();
    core.status = repo({ upstream: "origin/main", ahead: 1 });
    core.failNext.set("git.push", new CoreError({ code: "conflict", message: "rejected" }));
    setup(core);
    const box = () => document.querySelector<HTMLElement>("[data-testid=top-sync]");
    await vi.waitFor(() => expect(button()?.textContent).toContain("1 to push"));
    button()?.click();
    flushSync();
    box()?.querySelector<HTMLButtonElement>("[data-testid=top-push]")?.click();
    await vi.waitFor(() =>
      expect(box()?.querySelector("[data-testid=top-sync-error]")?.textContent).toBe(
        "Could not push. origin/main has commits this branch lacks. Pull them first.",
      ),
    );
    expect(box()?.textContent).toContain("Open Git");
    expect(core.methods()).toContain("git.fetch");
  });

  it("switches branch from the list", async () => {
    const core = new FakeGitCore();
    core.status = repo({ files: [changed("a.ts")] });
    setup(core);
    await vi.waitFor(() => expect(shown()).toBe("main · 1 changed"));
    button()?.click();
    flushSync();
    document.querySelector<HTMLButtonElement>("[data-testid=top-switch]")?.click();
    flushSync();
    expect(document.querySelector("[data-testid=top-sync]")).toBeNull();
    expect(document.querySelector("#top-branch-menu")).not.toBeNull();
  });

  it("shows the project's branch and follows a switch made anywhere", async () => {
    const { core } = setup();
    await vi.waitFor(() => expect(button()?.textContent).toBe("main"));
    expect(button()?.getAttribute("aria-label")).toBe("Branch main, switch branch");

    core.status = repo({ branch: "feature/login" });
    core.changedFiles();
    await vi.waitFor(() => expect(button()?.textContent).toBe("feature/login"));
  });

  it("keeps the newest answer when an older one comes after it", async () => {
    const core = new FakeGitCore();
    let release = () => {};
    core.holdNext.set("git.status", (go) => {
      release = go;
    });
    setup(core);
    core.status = repo({ branch: "newer" });
    core.changedFiles();
    await vi.waitFor(() => expect(button()?.textContent).toBe("newer"));

    core.status = repo({ branch: "older" });
    release();
    await settled();
    expect(button()?.textContent).toBe("newer");
  });

  it("follows another project and drops the first one's answers and events", async () => {
    const core = new FakeGitCore();
    let release = () => {};
    core.holdNext.set("git.status", (go) => {
      release = go;
    });
    const { workspace } = setup(core);
    core.status = repo({ branch: "second" });
    workspace.project = project("p2");
    flushSync();
    await vi.waitFor(() => expect(button()?.textContent).toBe("second"));

    core.status = repo({ branch: "first" });
    release();
    core.changedFiles(); // For p1, no longer shown.
    await settled();
    expect(button()?.textContent).toBe("second");
    expect(statusCalls(core)).toBe(2);
  });

  it("reads nothing again for a new object of the same project", async () => {
    const { core, workspace } = setup();
    await vi.waitFor(() => expect(button()).not.toBeNull());
    workspace.project = { ...project("p1"), trusted: false };
    flushSync();
    await settled();
    expect(button()?.textContent).toBe("main");
    expect(statusCalls(core)).toBe(1);
  });

  it("shows nothing outside git, on a detached HEAD or when git fails", async () => {
    for (const make of [
      (core: FakeGitCore) => {
        core.status = null;
      },
      (core: FakeGitCore) => {
        core.status = repo({ branch: null });
      },
      (core: FakeGitCore) => {
        core.failNext.set("git.status", new CoreError({ code: "internal", message: "git is gone" }));
      },
    ]) {
      const core = new FakeGitCore();
      make(core);
      setup(core);
      await vi.waitFor(() => expect(statusCalls(core)).toBe(1));
      await settled();
      expect(button()).toBeNull();
      cleanup?.();
      cleanup = null;
    }
  });

  it("opens the branch menu under itself, with task copies folded at the bottom", async () => {
    const core = new FakeGitCore();
    core.branches.unshift(
      { name: "ovra/t31/plan", current: false, upstream: null, commit: null },
      { name: "ovra/t31/read", current: false, upstream: null, commit: null },
    );
    core.branches.push({ name: "topic", current: false, upstream: null, commit: null });
    setup(core);
    await vi.waitFor(() => expect(button()).not.toBeNull());
    button()?.click();
    flushSync();
    const menu = () => document.querySelector<HTMLElement>("#top-branch-menu");
    const rows = () =>
      [...(menu()?.querySelectorAll("li button") ?? [])].map((b) => b.textContent?.replace(/\s+/g, " ").trim());
    await vi.waitFor(() => expect(rows()).toEqual(["main (current)", "topic", "Task copies 2"]));
    expect(button()?.getAttribute("aria-expanded")).toBe("true");
    expect(menu()?.style.position).toBe("fixed");
    expect(document.activeElement?.textContent?.trim()).toBe("main (current)");

    menu()?.querySelector<HTMLButtonElement>("[data-testid=git-branch-copies]")?.click();
    flushSync();
    expect(rows()).toEqual(["main (current)", "topic", "Task copies 2", "ovra/t31/plan", "ovra/t31/read"]);

    [...(menu()?.querySelectorAll<HTMLButtonElement>("li button") ?? [])][1]?.click();
    await vi.waitFor(() => expect(menu()).toBeNull());
    expect(core.calls.find((c) => c.method === "git.switch")?.params).toEqual({ project: "p1", branch: "topic" });
    await vi.waitFor(() => expect(button()?.textContent).toBe("topic"));
    expect(document.activeElement).toBe(button());
  });

  it("finds task copies by name and closes on a press outside", async () => {
    const core = new FakeGitCore();
    core.branches.push({ name: "ovra/t31/plan", current: false, upstream: null, commit: null });
    setup(core);
    await vi.waitFor(() => expect(button()).not.toBeNull());
    button()?.click();
    flushSync();
    const filter = () => document.querySelector<HTMLInputElement>("#top-branch-menu [data-filter]");
    await vi.waitFor(() => expect(filter()).not.toBeNull());
    const input = filter();
    if (!input) throw new Error("no filter");
    input.value = "plan";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(document.querySelector("#top-branch-menu [data-testid=git-branch-copies]")).toBeNull();
    expect(document.querySelector("#top-branch-menu li button")?.textContent?.trim()).toBe("ovra/t31/plan");

    document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    flushSync();
    expect(document.querySelector("#top-branch-menu")).toBeNull();
    expect(core.methods()).not.toContain("git.switch");
  });
});
