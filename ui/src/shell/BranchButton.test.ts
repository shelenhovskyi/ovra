import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { agentSessions } from "../agents/sessions.svelte";
import { changed, FakeGitCore, repo } from "../git/fake-git";
import type { Project, ReviewItem } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { closeContextMenu, contextMenu } from "../menu/context-menu.svelte";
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
  it("counts what is not done yet beside the branch, zeros left out, and each opens its place", async () => {
    const core = new FakeGitCore();
    core.status = repo({
      upstream: "origin/main",
      ahead: 4,
      files: [changed("a.ts"), changed("b.ts"), changed("c.ts")],
    });
    const { workspace } = setup(core);
    const count = (id: string) => document.querySelector<HTMLButtonElement>(`[data-testid=top-${id}]`);
    await vi.waitFor(() => expect(count("changes")?.textContent).toBe("3"));
    expect(count("changes")?.dataset.tip).toBe("3 changes not committed");
    expect(count("ahead")?.textContent).toBe("4 to upload");
    expect(count("ahead")?.dataset.tip).toBe("4 commits only on this computer");
    expect(count("behind")).toBeNull();
    expect(count("copies")).toBeNull();
    count("changes")?.click();
    expect(workspace.sidebar).toBe("git");
    expect(workspace.place.sheet).toEqual({ kind: "code" });

    // A task with changes in its own copy: one press opens it.
    const item = (session: string, files: number) =>
      ({
        id: `r-${session}`,
        project: "p1",
        session,
        mode: "isolated",
        state: "open",
        files: Array.from({ length: files }, (_, i) => ({ path: `f${i}`, by: "agent" })),
        not_copied: [],
      }) as unknown as ReviewItem;
    agentSessions(core).reviews.set("s1", item("s1", 5));
    flushSync();
    expect(count("copies")?.textContent).toBe("1");
    expect(count("copies")?.dataset.tip).toBe("1 task has changes in its own copy");
    count("copies")?.click();
    expect(workspace.selected).toBe("s1");
    // Two tasks: a menu of them; a task's parts count as their task.
    const sessions = agentSessions(core);
    sessions.roles.set("w1", { kind: "worker", coordinator: "lead" } as never);
    sessions.roles.set("w2", { kind: "worker", coordinator: "lead" } as never);
    sessions.reviews.set("w1", item("w1", 2));
    sessions.reviews.set("w2", item("w2", 1));
    flushSync();
    expect(count("copies")?.textContent).toBe("2");
    count("copies")?.click();
    const labels = (contextMenu.open?.entries ?? []).flatMap((e) => (e && e !== "separator" ? [e.label] : []));
    closeContextMenu(false);
    expect(labels.map((l) => l.split(" · ")[1])).toEqual(["5 files", "3 files"]);
    for (const id of ["s1", "w1", "w2"]) sessions.reviews.delete(id);

    // Nothing left: no counts.
    core.status = repo({ upstream: "origin/main" });
    core.changedFiles();
    await vi.waitFor(() => expect(count("changes")).toBeNull());
    expect(count("ahead")).toBeNull();
  });

  it("shows what goes out on a press of N to upload, and uploads it with one more", async () => {
    const core = new FakeGitCore();
    core.status = repo({ upstream: "origin/main", ahead: 7 });
    core.commits = Array.from({ length: 7 }, (_, i) => ({
      id: `c${i}`,
      author: "Ada",
      time: 0,
      summary: `Change ${i}`,
    }));
    setup(core);
    const ahead = () => document.querySelector<HTMLButtonElement>("[data-testid=top-ahead]");
    await vi.waitFor(() => expect(ahead()).not.toBeNull());
    ahead()?.click();
    const box = () => document.querySelector<HTMLElement>("[data-testid=top-sync]");
    await vi.waitFor(() => expect(box()?.querySelectorAll("li")).toHaveLength(6));
    expect(box()?.querySelector(".head")?.textContent).toBe("7 commits to upload to origin/main");
    expect(box()?.querySelector(".more")?.textContent).toBe("and 2 more");
    expect(core.calls.find((c) => c.method === "git.log")?.params).toEqual({ project: "p1", limit: 5 });
    // Opening sends nothing: only Upload does.
    expect(core.methods()).not.toContain("git.push");

    box()?.querySelector<HTMLButtonElement>("[data-testid=top-upload]")?.click();
    await vi.waitFor(() => expect(ahead()).toBeNull());
    expect(core.methods()).toContain("git.push");
    expect(box()).toBeNull();
  });

  it("gets new commits at once, and leads to Git when both sides have new ones", async () => {
    const core = new FakeGitCore();
    core.status = repo({ upstream: "origin/main", behind: 2 });
    setup(core);
    const behind = () => document.querySelector<HTMLButtonElement>("[data-testid=top-behind]");
    const box = () => document.querySelector<HTMLElement>("[data-testid=top-sync]");
    await vi.waitFor(() => expect(behind()?.textContent).toBe("2 to get"));
    expect(behind()?.dataset.tip).toBe("Get 2 new commits from origin/main");
    behind()?.click();
    await vi.waitFor(() => expect(behind()).toBeNull());
    expect(core.methods()).toContain("git.pull");
    expect(box()).toBeNull();

    // Both sides moved: a fast-forward cannot get them, nor can an upload go.
    core.status = repo({ upstream: "origin/main", ahead: 1, behind: 2 });
    core.changedFiles();
    await vi.waitFor(() => expect(behind()).not.toBeNull());
    const pulls = core.methods().filter((m) => m === "git.pull").length;
    behind()?.click();
    await vi.waitFor(() =>
      expect(box()?.querySelector("[data-testid=top-sync-diverged]")?.textContent?.trim()).toBe(
        "origin/main has 2 new commits too. Combine the two in Git first.",
      ),
    );
    expect(core.methods().filter((m) => m === "git.pull")).toHaveLength(pulls);
    expect(box()?.querySelector("[data-testid=top-upload]")).toBeNull();
    expect(box()?.querySelector(".buttons")?.textContent?.trim()).toBe("Open Git");
  });

  it("says why an upload was refused, with a way to Git", async () => {
    const core = new FakeGitCore();
    core.status = repo({ upstream: "origin/main", ahead: 1 });
    core.failNext.set("git.push", new CoreError({ code: "conflict", message: "rejected" }));
    setup(core);
    const box = () => document.querySelector<HTMLElement>("[data-testid=top-sync]");
    await vi.waitFor(() => expect(document.querySelector("[data-testid=top-ahead]")).not.toBeNull());
    document.querySelector<HTMLButtonElement>("[data-testid=top-ahead]")?.click();
    await vi.waitFor(() => expect(box()?.querySelector("[data-testid=top-upload]")).not.toBeNull());
    box()?.querySelector<HTMLButtonElement>("[data-testid=top-upload]")?.click();
    await vi.waitFor(() =>
      expect(box()?.querySelector("[data-testid=top-sync-error]")?.textContent).toBe(
        "Could not upload. origin/main has commits this branch lacks. Get them first.",
      ),
    );
    expect(box()?.querySelector(".buttons")?.textContent).toContain("Open Git");
  });

  it("shows why a get failed where it was pressed", async () => {
    const core = new FakeGitCore();
    core.status = repo({ upstream: "origin/main", behind: 1 });
    core.failNext.set("git.pull", new CoreError({ code: "unavailable", message: "Could not reach the remote" }));
    setup(core);
    const behind = () => document.querySelector<HTMLButtonElement>("[data-testid=top-behind]");
    await vi.waitFor(() => expect(behind()).not.toBeNull());
    behind()?.click();
    await vi.waitFor(() =>
      expect(document.querySelector("[data-testid=top-sync-error]")?.textContent).toBe(
        "Could not get the commits. Could not reach the remote.",
      ),
    );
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
