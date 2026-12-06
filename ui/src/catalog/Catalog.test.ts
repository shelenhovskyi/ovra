import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CatalogItem, CoreEvent, Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { closeContextMenu, contextMenu } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

const SKILL: CatalogItem = {
  kind: "skill",
  name: "release",
  description: "Cuts a release when asked.",
  path: ".claude/skills/release/SKILL.md",
  agents: ["claude"],
  loads: "when_trusted",
  fields: [{ name: "allowed-tools", value: "Bash" }],
  files: [".claude/skills/release/tag.sh"],
  problem: null,
};
const RULES: CatalogItem = {
  ...SKILL,
  kind: "rules",
  name: "AGENTS.md",
  description: "Shared rules.",
  path: "AGENTS.md",
  agents: ["claude", "codex"],
  loads: "agent",
  fields: [],
  files: [],
};
const HOOK: CatalogItem = {
  ...SKILL,
  kind: "hook",
  name: "PreToolUse",
  description: "./check.sh",
  path: ".claude/settings.json",
  fields: [{ name: "matcher", value: "Bash" }],
  files: [],
};

let cleanup: (() => void)[] = [];

afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

function setup(items: CatalogItem[], files: Record<string, string | null> = {}, mtimes: number[] = []) {
  const calls: Request[] = [];
  const listeners = new Set<(event: CoreEvent) => void>();
  let answer = items;
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      if (request.method === "catalog.list")
        return Promise.resolve({ type: "catalog.items", data: { items: answer, plugins: [] } });
      if (request.method === "fs.read_file" && request.params.path in files) {
        const found = files[request.params.path];
        if (found == null) return Promise.reject(new CoreError({ code: "not_found", message: "no such file" }));
        return Promise.resolve({
          type: "fs.file",
          data: {
            path: request.params.path,
            size: 1,
            mtime_ms: mtimes.shift() ?? 7,
            body: { kind: "text", text: found },
          },
        });
      }
      if (request.method === "fs.write_file") {
        if (request.params.expected_mtime_ms === 3)
          return Promise.reject(new CoreError({ code: "conflict", message: "changed" }));
        return Promise.resolve({ type: "fs.written", data: { mtime_ms: 8 } });
      }
      if (request.method === "fs.create") return Promise.resolve({ type: "ok" });
      if (request.method === "catalog.read_personal")
        return Promise.resolve({
          type: "catalog.file",
          data: {
            path: request.params.path,
            size: 1,
            mtime_ms: 5,
            body: { kind: "text", text: "# Mine\n\nBe brief." },
          },
        });
      if (request.method === "catalog.write_personal")
        return Promise.resolve({ type: "catalog.written", data: { mtime_ms: 6 } });
      if (request.method === "fs.read_file")
        return Promise.resolve({
          type: "fs.file",
          data: {
            path: request.params.path,
            size: 1,
            mtime_ms: 1,
            body: { kind: "text", text: "---\nname: release\n---\n# Release steps\n\nTag it." },
          },
        });
      return Promise.reject(new Error(`unexpected ${request.method}`));
    }) as Transport["call"],
    onEvent: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(() => {
    void unmount(app);
    target.remove();
  });
  return {
    target,
    calls,
    workspace,
    emit: (event: CoreEvent) => {
      for (const listener of listeners) listener(event);
    },
    answer: (next: CatalogItem[]) => {
      answer = next;
    },
  };
}

const text = (target: HTMLElement, id: string) => target.querySelector(`[data-testid=${id}]`)?.textContent?.trim();

it("lists items by kind and shows the first one's details and text", async () => {
  const { target } = setup([RULES, SKILL, HOOK]);
  await settle();
  const headings = [...target.querySelectorAll("nav h3")].map((h) => h.textContent?.replace(/\s+/g, " ").trim());
  expect(headings).toEqual(["Instructions 1", "Skills 1", "Hooks 1", "Plugins"]);
  expect(text(target, "catalog-detail")).toContain("Instructions file · Claude, Codex");
  expect(text(target, "catalog-text")).toContain("Release steps");
  expect(target.querySelector("[data-testid=catalog-loads]")).toBeNull();
});

it("shows a skill's fields, files and when Claude loads it, and opens its files", async () => {
  const { target, workspace } = setup([RULES, SKILL]);
  await settle();
  const skill = [...target.querySelectorAll<HTMLButtonElement>("nav button")].find(
    (b) => b.textContent?.trim() === "release",
  );
  skill?.click();
  await settle();
  const detail = text(target, "catalog-detail") ?? "";
  expect(detail).toContain("Tools it may use without asking");
  expect(detail).toContain(".claude/skills/release/tag.sh");
  expect(text(target, "catalog-loads")).toMatch(/only once you trust this project/);
  expect(text(target, "catalog-text")).not.toContain("name: release");
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-open]")?.click();
  flushSync();
  expect(workspace.openPath).toBe(".claude/skills/release/SKILL.md");
  expect(workspace.place.sheet?.kind).toBe("code");
});

it("moves with arrow keys, names hook events in words and filters", async () => {
  const { target } = setup([RULES, SKILL, HOOK]);
  await settle();
  const first = target.querySelector<HTMLButtonElement>("nav button");
  first?.focus();
  first?.dispatchEvent(new KeyboardEvent("keydown", { code: "End", bubbles: true }));
  await settle();
  expect(document.activeElement?.textContent?.trim()).toBe("Before a tool runs");
  expect(text(target, "catalog-detail")).toContain("./check.sh");
  const filter = target.querySelector<HTMLInputElement>("[data-testid=catalog-filter]");
  if (filter) {
    filter.value = "release";
    filter.dispatchEvent(new Event("input"));
  }
  await settle();
  expect([...target.querySelectorAll("nav button")].map((b) => b.textContent?.trim())).toEqual(["release"]);
});

it("explains what goes here when there is nothing, and reads again when an agent file changes", async () => {
  const { target, calls, emit, answer } = setup([]);
  await settle();
  expect(text(target, "catalog-empty")).toMatch(/AGENTS\.md, CLAUDE\.md and \.claude\/skills/);
  emit({ type: "fs.changed", data: { project: "p1", paths: ["src/main.rs"] } });
  await settle();
  expect(calls.filter((c) => c.method === "catalog.list")).toHaveLength(1);
  answer([SKILL]);
  emit({ type: "fs.changed", data: { project: "p1", paths: [".claude/skills/release/SKILL.md"] } });
  await settle();
  expect(calls.filter((c) => c.method === "catalog.list")).toHaveLength(2);
  expect(target.querySelector("nav button")?.textContent?.trim()).toBe("release");
});

it("opens Teach the project from the empty state and from the list, and Cancel closes it", async () => {
  const { target } = setup([]);
  await settle();
  const action = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=catalog-empty] button")].find(
    (b) => b.textContent?.trim() === "Teach the project",
  );
  action?.click();
  await settle();
  expect(target.querySelector("[data-testid=catalog-teach]")).not.toBeNull();
  [...target.querySelectorAll<HTMLButtonElement>("[data-testid=catalog-teach] button")]
    .find((b) => b.textContent?.trim() === "Cancel")
    ?.click();
  flushSync();
  expect(target.querySelector("[data-testid=catalog-empty]")).not.toBeNull();
});

it("shows Teach the project in place of the detail", async () => {
  const { target } = setup([RULES]);
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-teach-open]")?.click();
  await settle();
  expect(target.querySelector("[data-testid=catalog-detail]")).toBeNull();
  expect(target.querySelector("[data-testid=catalog-teach]")).not.toBeNull();
  expect(target.querySelector("[data-testid=catalog-teach-open]")).toBeNull();
});

function choose(label: string): void {
  const item = contextMenu.open?.entries.find((e) => e !== "separator" && e.label === label);
  if (item && item !== "separator") void item.run();
  closeContextMenu(false);
}

const button = (target: HTMLElement, label: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label);

function type(target: HTMLElement, id: string, value: string): void {
  const field = target.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[data-testid=${id}]`);
  if (!field) throw new Error(`no ${id}`);
  field.value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

it("edits a file in place and saves it only if it did not change on disk", async () => {
  const { target, calls } = setup([RULES], { "AGENTS.md": "# Rules\n" });
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-edit-open]")?.click();
  await settle();
  type(target, "catalog-edit-text", "# Rules\n\n- Use fakes.\n");
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-edit-save]")?.click();
  await settle();
  expect(calls.find((c) => c.method === "fs.write_file")?.params).toEqual({
    project: "p1",
    path: "AGENTS.md",
    text: "# Rules\n\n- Use fakes.\n",
    expected_mtime_ms: 7,
  });
  expect(target.querySelector("[data-testid=catalog-edit]")).toBeNull();
});

it("keeps typed text while another item is looked at", async () => {
  const { target } = setup([RULES, SKILL], { "AGENTS.md": "old" });
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-edit-open]")?.click();
  await settle();
  type(target, "catalog-edit-text", "typed");
  button(target, "release")?.click();
  await settle();
  button(target, "AGENTS.md")?.click();
  await settle();
  expect(target.querySelector<HTMLTextAreaElement>("[data-testid=catalog-edit-text]")?.value).toBe("typed");
});

it("saves a kept draft against the file it was typed over, so a change on disk is not written over", async () => {
  // Shown at time 1, edited from 3, read again at 9 after it changed on disk.
  const { target, calls } = setup([RULES, SKILL], { "AGENTS.md": "old" }, [1, 3, 9]);
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-edit-open]")?.click();
  await settle();
  type(target, "catalog-edit-text", "typed");
  button(target, "release")?.click();
  await settle();
  button(target, "AGENTS.md")?.click();
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-edit-save]")?.click();
  await settle();
  expect(calls.find((c) => c.method === "fs.write_file")?.params).toMatchObject({ expected_mtime_ms: 3 });
  expect(text(target, "catalog-edit")).toContain("The file changed on disk");
});

it("makes a new skill from a template without overwriting, then opens it for editing", async () => {
  const { target, calls, answer } = setup([RULES]);
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-new-open]")?.click();
  flushSync();
  choose("Skill");
  await settle();
  type(target, "new-name", "Release Notes");
  target.querySelector<HTMLButtonElement>("[data-testid=new-create]")?.click();
  await settle();
  expect(text(target, "catalog-new")).toContain("Use lowercase letters");
  expect(calls.some((c) => c.method === "fs.create")).toBe(false);
  type(target, "new-name", "release-notes");
  type(target, "new-description", "Writes release notes when asked.");
  answer([RULES, { ...SKILL, name: "release-notes", path: ".claude/skills/release-notes/SKILL.md" }]);
  target.querySelector<HTMLButtonElement>("[data-testid=new-create]")?.click();
  await settle();
  const path = ".claude/skills/release-notes/SKILL.md";
  expect(calls.find((c) => c.method === "fs.create")?.params).toEqual({ project: "p1", path, dir: false });
  const write = calls.find((c) => c.method === "fs.write_file");
  expect(write?.params).toMatchObject({ path, expected_mtime_ms: 1 });
  expect(JSON.stringify(write?.params)).toContain("description: Writes release notes when asked.");
  expect(text(target, "catalog-detail")).toContain("release-notes");
  expect(target.querySelector("[data-testid=catalog-edit]")).not.toBeNull();
});

it("adds a hook to the project's settings after saying what it will run", async () => {
  const { target, calls } = setup([RULES], { ".claude/settings.json": '{"permissions": {"allow": ["Bash(ls)"]}}' });
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-new-open]")?.click();
  flushSync();
  choose("Hook");
  await settle();
  expect(text(target, "new-risk")).toMatch(/on its own, without asking, every time the agent edits a file/);
  type(target, "new-command", "just fmt");
  target.querySelector<HTMLButtonElement>("[data-testid=new-create]")?.click();
  await settle();
  const write = calls.find((c) => c.method === "fs.write_file");
  expect(write?.params).toMatchObject({ path: ".claude/settings.json", expected_mtime_ms: 7 });
  const saved = JSON.parse(write?.method === "fs.write_file" ? write.params.text : "{}");
  expect(saved).toEqual({
    permissions: { allow: ["Bash(ls)"] },
    hooks: { PostToolUse: [{ matcher: "Edit|MultiEdit|Write", hooks: [{ type: "command", command: "just fmt" }] }] },
  });
});

it("shows and makes the account's own files under Personal, never the project's", async () => {
  const MINE: CatalogItem = { ...RULES, name: "CLAUDE.md", path: "CLAUDE.md", agents: ["claude"], loads: "always" };
  const { target, calls, answer } = setup([RULES]);
  await settle();
  answer([MINE]);
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-scope-personal]")?.click();
  await settle();
  expect(calls.filter((c) => c.method === "catalog.list").at(-1)?.params).toEqual({ project: "p1", personal: true });
  expect(text(target, "catalog-text")).toContain("Be brief.");
  expect(target.querySelector("[data-testid=catalog-open]")).toBeNull();
  expect(target.querySelector("[data-testid=catalog-teach-open]")).toBeNull();
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-new-open]")?.click();
  flushSync();
  expect(contextMenu.open?.entries.map((e) => (e === "separator" ? e : e.label))).not.toContain("Tool server");
  choose("Command");
  await settle();
  type(target, "new-name", "standup");
  target.querySelector<HTMLButtonElement>("[data-testid=new-create]")?.click();
  await settle();
  expect(calls.find((c) => c.method === "catalog.write_personal")?.params).toMatchObject({
    project: "p1",
    path: "commands/standup.md",
    create: true,
  });
  expect(calls.some((c) => c.method === "fs.write_file" || c.method === "fs.create")).toBe(false);
});

it("shows the person's own server under Personal with its switch, never an Edit of Claude's state file", async () => {
  const SERVER: CatalogItem = {
    ...RULES,
    kind: "mcp_server",
    name: "github",
    description: "gh-mcp",
    path: ".claude.json",
    agents: ["claude"],
    loads: "always",
    server: { on: true, changed: false, blocked: null, host: null, tools: [] },
  };
  const { target, answer } = setup([RULES]);
  await settle();
  answer([SERVER]);
  target.querySelector<HTMLButtonElement>("[data-testid=catalog-scope-personal]")?.click();
  await settle();
  expect(target.querySelector("[data-testid=server-switch]")).not.toBeNull();
  expect(target.querySelector("[data-testid=catalog-edit-open]")).toBeNull();
});
