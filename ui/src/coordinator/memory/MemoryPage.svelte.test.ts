import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../../agents/fake-core";
import { closeContextMenu, contextMenu, type MenuItem } from "../../menu/context-menu.svelte";
import { Workspace } from "../../shell/workspace.svelte";
import TestHost from "../TestHost.svelte";
import { memoryPage } from "./notes.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  memoryPage.open = false;
});

async function settle() {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

async function show(): Promise<{ core: FakeAgentCore; workspace: Workspace }> {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  return { core, workspace };
}

function send(text: string): void {
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no box");
  field.value = text;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
}

const byText = (text: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === text);
const remembered = () => target.querySelector("[data-testid=coordinator-remembered]");
const notes = () => [...target.querySelectorAll("[data-testid=memory-note] .text")].map((n) => n.textContent);

it("says in the conversation what it remembered, with Forget and Undo there", async () => {
  const { core } = await show();
  send("Remember pick designs from variants");
  await settle();
  expect(remembered()?.textContent).toContain("Remembered: “pick designs from variants”");
  remembered()?.querySelector("button")?.click();
  await settle();
  expect(core.notes.get("p1")).toEqual([]);
  expect(remembered()?.textContent).toContain("Forgot");
  byText("Undo")?.click();
  await settle();
  expect(core.notes.get("p1")?.map((n) => n.text)).toEqual(["pick designs from variants"]);
  expect(remembered()?.querySelector("button")?.textContent).toBe("Forget");
});

it("lists the notes newest first from More, edits, forgets with Undo and makes a rule in AGENTS.md", async () => {
  const { core, workspace } = await show();
  core.remember("p1", "the client is Brightway", 1);
  core.remember("p1", "ask before the database");
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items.find((i) => i.label === "What it remembers")?.run();
  await settle();
  expect(target.querySelector("#coordinator-dock")).toBeNull();
  expect(notes()).toEqual(["ask before the database", "the client is Brightway"]);
  // Only a note from the person's line links to it.
  expect(target.querySelectorAll("[data-testid=memory-note] .link")).toHaveLength(1);

  byText("Edit")?.click();
  flushSync();
  const field = target.querySelector<HTMLInputElement>("[data-testid=memory-note] input");
  if (!field) throw new Error("no field");
  field.value = "always ask before the database";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("coordinator.note_edit")[0]?.params).toEqual({
    project: "p1",
    id: 2,
    text: "always ask before the database",
  });
  expect(notes()[0]).toBe("always ask before the database");

  target.querySelector<HTMLButtonElement>("[data-testid=memory-forget]")?.click();
  await settle();
  expect(notes()).toEqual(["the client is Brightway"]);
  target.querySelector<HTMLButtonElement>("[data-testid=memory-undo]")?.click();
  await settle();
  expect(notes()).toEqual(["always ask before the database", "the client is Brightway"]);

  [...target.querySelectorAll<HTMLButtonElement>("button")]
    .filter((b) => b.textContent === "Make it a rule")[1]
    ?.click();
  await settle();
  expect(core.sent("fs.write_file")[0]?.params).toMatchObject({ path: "AGENTS.md" });
  expect(String(core.sent("fs.write_file")[0]?.params.text)).toContain("the client is Brightway");
  expect(notes()).toEqual(["always ask before the database"]);

  // "you said" goes back to the line it came from.
  core.remember("p1", "from a line", 1);
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=memory-note] .link")?.click();
  await settle();
  expect(memoryPage.open).toBe(false);
  expect(workspace.selected).toBe("coordinator");
});
