import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

it("talks with a group's Coordinator and shows where it handed each part", async () => {
  const core = new FakeAgentCore();
  core.projects.push({
    id: "p9",
    name: "backend",
    root: "/tgym/backend",
    parent: "tgym",
    last_opened_ms: null,
    trusted: false,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openOver("group:g1", "spark");
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector("section[aria-label='spark Coordinator'] h2")?.textContent).toBe("spark");
  const field = target.querySelector<HTMLTextAreaElement>("textarea[aria-label='Message to the spark Coordinator']");
  if (!field) throw new Error("no field");
  field.value = "What is going on?";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  const lines = [...target.querySelectorAll(".lines li")].map((li) => li.textContent?.trim());
  expect(lines).toEqual(["What is going on?", "Answer: What is going on?"]);
  core.say("group:g1", { kind: "handed_to", reply_to: 1, project: "p1", text: "Add the endpoint." });
  await settle();
  const handed = target.querySelector("[data-testid=over-handed]");
  expect(handed?.textContent).toContain("Add the endpoint.");
  // Home is over every project, open in the window or not: each is named, with its repository as the list names it.
  core.say("group:g1", { kind: "handed_to", reply_to: 1, project: "p9", text: "Add the page." });
  await settle();
  expect(target.querySelectorAll("[data-testid=over-handed]")[1]?.textContent).toContain("tgym / backend");
  // Opening a project's Coordinator leaves the group's.
  workspace.openCoordinator();
  await settle();
  expect(workspace.over).toBeNull();
  expect(target.querySelector("section[aria-label='spark Coordinator']")).toBeNull();
});

it("shows a skill Home drafted with its whole text and saves it on the person's press, once", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openOver("home", "Home");
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const text = "---\nname: teamspace\ndescription: Tasks in Teamspace\n---\nCall the API.\n";
  core.say("home", { kind: "skill", reply_to: 1, project: "p1", name: "teamspace", text });
  await settle();
  const card = target.querySelector("[data-testid=over-skill]");
  expect(card?.querySelector(".title")?.textContent).toBe("Skill teamspace for all your projects: Tasks in Teamspace");
  expect(card?.querySelector("code")?.textContent).toBe(text);
  target.querySelector<HTMLButtonElement>("[data-testid=over-skill-save]")?.click();
  await settle();
  expect(core.calls.filter((c) => c.method === "coordinator.apply_settings")).toEqual([
    { method: "coordinator.apply_settings", params: { project: "home", id: 1 } },
  ]);
  expect(target.querySelector("[data-testid=over-skill-save]")).toBeNull();
  expect(target.querySelector("[data-testid=over-skill-saved]")?.textContent).toBe("Saved");
});

it("answers at the effort picked under the box, with no model to pick, and stops an answer", async () => {
  const core = new FakeAgentCore();
  core.answers = "hold";
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openOver("home", "Home");
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=run-settings]")?.click();
  await settle();
  expect(target.querySelector("[role=radiogroup][aria-label=Model]")).toBeNull();
  target.querySelector<HTMLButtonElement>("[role=radiogroup][aria-label=Effort] [role=radio]:nth-child(4)")?.click();
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("textarea[aria-label='Message to the Home Coordinator']");
  if (!field) throw new Error("no field");
  field.value = "Where is each project?";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.calls.find((c) => c.method === "coordinator.send")?.params).toEqual({
    project: "home",
    text: "Where is each project?",
    levels: { fixed: { effort: "high" } },
  });
  target.querySelector<HTMLButtonElement>("button[aria-label=Stop]")?.click();
  await settle();
  expect(core.calls.some((c) => c.method === "coordinator.stop")).toBe(true);
});
