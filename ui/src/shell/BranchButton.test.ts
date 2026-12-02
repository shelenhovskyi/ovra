import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FakeGitCore, repo } from "../git/fake-git";
import { registerCommand } from "../keys/commands";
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

  it("opens the Git panel's branch menu", async () => {
    const run = vi.fn();
    const off = registerCommand({ id: "git.switch_branch", title: "Git: switch branch…", run });
    try {
      setup();
      await vi.waitFor(() => expect(button()).not.toBeNull());
      button()?.click();
      expect(run).toHaveBeenCalledOnce();
    } finally {
      off();
    }
  });
});
