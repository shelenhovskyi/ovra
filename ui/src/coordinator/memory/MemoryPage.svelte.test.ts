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

it("with a plan, opens on its line: the goal, the stops with now ringed, a stop's tasks and what was not taken", async () => {
  const core = new FakeAgentCore();
  core.plans.set("p1", {
    on: true,
    goal: "Ship the beta",
    done_means: "Ten people use it",
    stops: [
      { title: "Sign in", state: "done" },
      {
        title: "Billing",
        state: "now",
        tasks: [{ task: "t3", title: "Add the plans page" }],
        not_taken: [{ what: "Invoices by mail", why: "Nobody asked" }],
      },
      { title: "Launch", state: "next" },
    ],
  });
  // Two tasks wait, the first with two requests: two tasks, as the top bar's Needs you counts them.
  const [one, two] = [core.addSession("p1", "One"), core.addSession("p1", "Two")];
  for (const [id, session] of [
    ["q1", one.id],
    ["q2", one.id],
    ["q3", two.id],
  ] as const)
    core.ask({ id, session, project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items.find((i) => i.label === "Plan and memory")?.run();
  await settle();
  expect(target.querySelector("[data-testid=centre] h2")?.textContent?.trim()).toBe("Plan");
  expect(target.querySelector("[data-testid=plan-hands]")?.textContent).toContain("2 tasks wait for you.");
  const view = target.querySelector("[data-testid=plan-view]");
  expect(view?.textContent).toContain("Ship the beta");
  expect(view?.textContent).toContain("Done means: Ten people use it");
  const stops = [...target.querySelectorAll("[data-testid=plan-stop]")];
  expect(stops.map((s) => s.querySelector(".title")?.textContent)).toEqual(["Sign in", "Billing", "Launch"]);
  expect(stops[1]?.getAttribute("aria-current")).toBe("step");
  const detail = () => target.querySelector("[data-testid=plan-detail]")?.textContent ?? "";
  expect(detail()).toContain("Add the plans page");
  expect(detail()).toContain("Not taken: Invoices by mail. Nobody asked");
  (stops[2] as HTMLButtonElement).click();
  flushSync();
  expect(detail()).toContain("No tasks here yet.");
  // Memory is the other half.
  target.querySelectorAll<HTMLButtonElement>("[data-testid=memory-views] [role=radio]")[1]?.click();
  flushSync();
  expect(target.querySelector("[data-testid=plan-view]")).toBeNull();
  expect(target.textContent).toContain("Nothing yet.");
});

it("with an empty plan, offers to plan it with the Coordinator in one press", async () => {
  const core = new FakeAgentCore();
  core.plans.set("p1", { on: true });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items.find((i) => i.label === "Plan and memory")?.run();
  await settle();
  expect(target.querySelector("[data-testid=plan-empty]")?.textContent).toContain("No plan yet.");
  byText("Plan it with the Coordinator")?.click();
  await settle();
  expect(memoryPage.open).toBe(false);
  expect(target.textContent).toContain("Let's plan this project");
});

it("groups notes by subject, those without one first, and names each one's subject", async () => {
  const { core } = await show();
  core.notes.set("p1", [
    { id: 1, kind: "fact", text: "deploy on Fridays never", at_ms: 0, line: 1, subject: "deploys" },
    { id: 2, kind: "lesson", text: "slides mean a deck", at_ms: 0, line: 2 },
    { id: 3, kind: "fact", text: "staging first", at_ms: 0, line: 3, subject: "deploys" },
  ]);
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items.find((i) => i.label === "What it remembers")?.run();
  await settle();
  expect(notes()).toEqual(["slides mean a deck", "staging first", "deploy on Fridays never"]);
  const meta = [...target.querySelectorAll("[data-testid=memory-note] .from")].map((m) => m.textContent ?? "");
  expect(meta[0]).toContain("Lesson");
  expect(meta[1]).toContain("Fact · deploys ·");
});
