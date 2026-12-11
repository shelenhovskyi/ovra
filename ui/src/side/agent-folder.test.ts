import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { DirEntry, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import AgentFiles from "./AgentFiles.svelte";
import AgentGit from "./AgentGit.svelte";
import { folderAgent, patchText, treeRows } from "./agent-folder";

// jsdom has no ResizeObserver, which `bind:clientHeight` uses; a 0 px viewport still renders the overscan rows.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const s = (id: string, mode: SessionInfo["mode"]) => ({ id, mode }) as SessionInfo;

it("shows the folder of the agent looked at, only one of its own, and the project once the person chose it", () => {
  const lead = s("lead", "direct");
  const parts = [s("a", "isolated"), s("b", "isolated"), s("c", "direct")];
  // A lead in the project folder: the project, until an agent with a copy is picked.
  expect(folderAgent(lead, parts, null, new Set())).toBeNull();
  expect(folderAgent(lead, parts, "b", new Set())).toBe("b");
  expect(folderAgent(lead, parts, "c", new Set())).toBeNull();
  // A task in its own copy shows it by itself; the person's "Project" wins.
  const solo = s("solo", "isolated");
  expect(folderAgent(solo, [], null, new Set())).toBe("solo");
  expect(folderAgent(solo, [], null, new Set(["solo"]))).toBeNull();
  expect(folderAgent(null, parts, "a", new Set())).toBeNull();
});

const entry = (name: string, kind: DirEntry["kind"] = "file"): DirEntry => ({
  name,
  kind,
  ignored: false,
  git: null,
});

it("lays out a tree from the listings read, open folders' children under them", () => {
  const listings = new Map([
    ["", [entry(".git"), entry("src", "dir"), entry("docs", "dir"), entry("a.md")]],
    ["src", [entry("lib", "dir"), entry("main.rs")]],
    ["src/lib", [entry("x.rs")]],
  ]);
  const rows = treeRows(listings, new Set(["src", "src/lib"]));
  expect(rows.map((r) => `${"  ".repeat(r.depth)}${r.path}`)).toEqual([
    "src",
    "  src/lib",
    "    src/lib/x.rs",
    "  src/main.rs",
    "docs",
    "a.md",
  ]);
  // A closed folder hides what was read under it.
  expect(treeRows(listings, new Set(["src/lib"])).map((r) => r.path)).toEqual(["src", "docs", "a.md"]);
});

it("turns a diff into patch text", () => {
  const diff = {
    path: "a.rs",
    from: null,
    binary: false,
    truncated: false,
    hunks: [
      {
        old_start: 1,
        old_lines: 1,
        new_start: 1,
        new_lines: 1,
        header: "fn a()",
        lines: ["-old", "+new"],
      },
    ],
  };
  expect(patchText(diff)).toBe("--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,1 @@ fn a()\n-old\n+new\n");
  expect(patchText({ ...diff, binary: true })).toContain("Binary files");
});

/** A core holding one agent's folder: every call must name that agent. */
function core(calls: { method: string; params: Record<string, unknown> }[]): Transport {
  const answers: Record<string, (p: Record<string, unknown>) => unknown> = {
    "fs.list_dir": (p) => ({
      type: "fs.dir",
      data: {
        path: p.path,
        entries: p.path === "" ? [entry("src", "dir"), entry("only-here.rs")] : [entry("lib.rs")],
      },
    }),
    "fs.read_file": (p) => ({
      type: "fs.file",
      data: {
        path: p.path,
        size: 6,
        mtime_ms: 0,
        body: { kind: "text", text: "worker" },
      },
    }),
    "git.status": () => ({
      type: "git.status",
      data: {
        branch: "ovra/t1/w",
        head: "h",
        upstream: null,
        ahead: 0,
        behind: 0,
        operation: null,
        truncated: 0,
        files: [
          {
            path: "only-here.rs",
            from: null,
            staged: null,
            unstaged: "untracked",
          },
        ],
      },
    }),
    "git.log": () => ({
      type: "git.log",
      data: {
        commits: [{ id: "c1", author: "w", time: 0, summary: "Add tests" }],
      },
    }),
    "git.diff": (p) => ({
      type: "git.diff",
      data: {
        path: p.path,
        from: null,
        binary: false,
        truncated: false,
        hunks: [
          {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: 1,
            header: "",
            lines: ["+worker"],
          },
        ],
      },
    }),
  };
  return {
    call: (async (request: { method: string; params: Record<string, unknown> }) => {
      calls.push(request);
      const answer = answers[request.method];
      if (!answer) throw new Error(`unexpected ${request.method}`);
      return answer(request.params);
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
}

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

it("lists an agent's folder, opens a folder in place and a file in the tree's place, all read in that agent's folder", async () => {
  const calls: { method: string; params: Record<string, unknown> }[] = [];
  const target = document.body.appendChild(document.createElement("div"));
  app = mount(AgentFiles, {
    target,
    props: { transport: core(calls), project: "p1", session: "w" },
  });
  await settle();
  const rows = () => [...target.querySelectorAll<HTMLButtonElement>(".row")];
  expect(rows().map((r) => r.title)).toEqual(["src", "only-here.rs"]);
  rows()[0]?.click();
  await settle();
  expect(rows().map((r) => r.title)).toEqual(["src", "src/lib.rs", "only-here.rs"]);
  rows()[2]?.click();
  await settle();
  expect(target.querySelector("[data-testid=agent-file-text]")?.textContent).toContain("worker");
  target.querySelector<HTMLButtonElement>(".back")?.click();
  await settle();
  expect(rows()).toHaveLength(3);
  // Nothing is asked of the project's own folder.
  expect(calls.every((c) => c.params.session === "w")).toBe(true);
});

it("shows git where an agent works: its branch, what it has not committed with the diff, its commits", async () => {
  const calls: { method: string; params: Record<string, unknown> }[] = [];
  const target = document.body.appendChild(document.createElement("div"));
  app = mount(AgentGit, {
    target,
    props: { transport: core(calls), project: "p1", session: "w" },
  });
  await settle();
  expect(target.querySelector("[data-testid=agent-branch]")?.textContent).toContain("ovra/t1/w");
  expect(target.querySelector("[data-testid=agent-commits]")?.textContent).toContain("Add tests");
  target.querySelector<HTMLButtonElement>(".row")?.click();
  await settle();
  expect(target.textContent).toContain("worker");
  expect(calls.map((c) => c.method)).toContain("git.diff");
  expect(calls.every((c) => c.params.session === "w")).toBe(true);
});
