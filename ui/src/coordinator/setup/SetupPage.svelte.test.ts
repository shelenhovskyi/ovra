import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../../agents/fake-core";
import { listCommands } from "../../keys/commands";
import type { Request } from "../../lib/protocol";
import { CoreError } from "../../lib/transport";
import { closeContextMenu, contextMenu, type MenuItem } from "../../menu/context-menu.svelte";
import { Workspace } from "../../shell/workspace.svelte";
import TestHost from "../TestHost.svelte";
import { setupPage } from "./team.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  setupPage.open = false;
});

async function settle() {
  for (let i = 0; i < 4; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

async function show(core = new FakeAgentCore()): Promise<{ core: FakeAgentCore; workspace: Workspace }> {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  return { core, workspace };
}

const page = () => target.querySelector("[data-testid=setup-page]");
const byText = (text: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === text);
const chips = (id: string) =>
  [...target.querySelectorAll<HTMLButtonElement>(`[data-testid=${id}] [role=radio]`)].map((b) =>
    b.getAttribute("aria-checked") === "true" ? `[${b.textContent}]` : b.textContent,
  );
/** A choice menu's button: what it reads. */
const menu = (id: string) => target.querySelector(`[data-testid=${id}]`)?.textContent?.trim();
/** Opens a choice menu and picks `name` in it; returns what it offered. */
async function pick(id: string, name: string): Promise<string[]> {
  target.querySelector<HTMLButtonElement>(`[data-testid=${id}]`)?.click();
  flushSync();
  const items = [...document.querySelectorAll<HTMLButtonElement>("[role=menuitemradio]")];
  const names = items.map((i) => i.querySelector(".text > span")?.textContent ?? "");
  items[names.indexOf(name)]?.click();
  await settle();
  return names;
}
function choose(select: HTMLSelectElement | null, value: string): void {
  if (!select) throw new Error("no select");
  select.value = value;
  select.dispatchEvent(new Event("change", { bubbles: true }));
}
function fill(field: HTMLInputElement | HTMLTextAreaElement | null | undefined, text: string): void {
  if (!field) throw new Error("no field");
  field.value = text;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new Event("change", { bubbles: true }));
}

it("opens from the first item of More in place of the conversation, and goes back with ‹ Coordinator or Esc", async () => {
  await show();
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  expect(items[0]?.label).toBe("Set up the Coordinator…");
  // Access for new tasks moved onto the page.
  expect(items.some((i) => i.label.startsWith("Access"))).toBe(false);
  (document.activeElement as HTMLElement | null)?.blur();
  await items[0]?.run();
  await settle();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(page()).not.toBeNull();
  expect(target.querySelector("#coordinator-dock")).toBeNull();
  // The focus that left with More's menu is on the way back, not on the page.
  expect(document.activeElement?.getAttribute("data-testid")).toBe("setup-back");
  // Empty: today's behaviour, Claude plans and does the parts; no check row until a checker exists.
  expect([...(page()?.querySelectorAll("h3") ?? [])].map((h) => h.textContent)).toEqual([
    "Plan",
    "Working with you",
    "Speed and your plan",
    "Team",
  ]);
  expect(menu("setup-pace")).toBe("Standard");
  expect(menu("setup-computer")).toBe("Auto");
  const steps = target.querySelector("[data-testid=setup-steps]");
  expect([...(steps?.querySelectorAll("label") ?? [])].map((l) => l.textContent)).toEqual([
    "Plans the work",
    "Does the work",
  ]);
  expect(target.querySelector("[data-testid=setup-agent]")).toBeNull();
  expect(target.querySelector("[data-testid=setup-access]")).not.toBeNull();

  target.querySelector<HTMLButtonElement>("[data-testid=setup-back]")?.click();
  await settle();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(page()).toBeNull();
  expect(target.querySelector("#coordinator-dock")).not.toBeNull();
  // Back in the conversation, the message box has the focus.
  expect(target.querySelector("#coordinator-dock")?.contains(document.activeElement)).toBe(true);

  setupPage.open = true;
  await settle();
  window.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  await settle();
  expect(page()).toBeNull();

  // The palette finds it from anywhere.
  await listCommands()
    .find((c) => c.id === "coordinator.setup")
    ?.run();
  await settle();
  expect(page()).not.toBeNull();
});

it("sets the project's pace and the computer's share; a number of the person's own reads as Custom", async () => {
  const core = new FakeAgentCore();
  core.team = { ...core.team, agents_at_once: 5 };
  await show(core);
  setupPage.open = true;
  await settle();
  expect(menu("setup-computer")).toBe("5");
  // One control: the number sits under Agents at once, not again in More.
  expect(target.querySelectorAll("[data-testid=agent-limit]")).toHaveLength(1);
  expect(target.querySelector("[data-testid=setup-more] [data-testid=agent-limit]")).toBeNull();
  expect(await pick("setup-pace", "Fast")).toEqual(["Lightest", "Saver", "Standard", "Fast", "Fastest"]);
  expect(core.sent("team.set_pace")[0]?.params).toEqual({ project: "p1", pace: "max" });
  expect(menu("setup-pace")).toBe("Fast");
  expect(page()?.textContent).toContain("Uses your plan about 3× faster");
  expect(await pick("setup-computer", "2")).toEqual(["2", "Auto", "Up to 8", "5"]);
  expect(core.sent("team.set_computer")[0]?.params).toEqual({ computer: "light" });
});

it("shows the number of agents at once only once Custom is picked", async () => {
  const core = new FakeAgentCore();
  await show(core);
  setupPage.open = true;
  await settle();
  expect(menu("setup-computer")).toBe("Auto");
  expect(target.querySelector("[data-testid=agent-limit]")).toBeNull();
  await pick("setup-computer", "Your own number…");
  expect(menu("setup-computer")).toBe("Your own number…");
  expect(target.querySelector("[data-testid=agent-limit] input")).not.toBeNull();
  expect(core.sent("team.set_computer")).toEqual([]);
});

it("sends parts to the cloud only once turned on, and says why it stays off", async () => {
  const core = new FakeAgentCore();
  core.failNext.set(
    "team.set_cloud",
    new CoreError({
      code: "conflict",
      message: "parts run in the cloud only for a project whose origin is on github.com",
    }),
  );
  await show(core);
  setupPage.open = true;
  await settle();
  const toggle = () => target.querySelector<HTMLInputElement>("[data-testid=setup-cloud]");
  const offered = () =>
    [
      ...target.querySelectorAll(
        "[data-testid=template-sheet] [role=radiogroup][aria-label='Which agent'] [role=radio]",
      ),
    ].map((o) => o.textContent);
  expect(toggle()?.checked).toBe(false);
  expect(page()?.textContent).not.toContain("Anthropic's cloud");
  toggle()?.click();
  await settle();
  expect(toggle()?.checked).toBe(false);
  expect(page()?.querySelector("[role=alert]")?.textContent).toContain("github.com");
  target.querySelector<HTMLButtonElement>("[data-testid=setup-add-agent]")?.click();
  await settle();
  expect(offered()).not.toContain("Claude in the cloud");
  target.querySelector<HTMLButtonElement>("[data-testid=template-sheet] [aria-label=Close]")?.click();
  await settle();

  toggle()?.click();
  await settle();
  expect(core.sent("team.set_cloud").at(-1)?.params).toEqual({ project: "p1", on: true });
  expect(toggle()?.checked).toBe(true);
  expect(page()?.textContent).toContain("take this project's code to GitHub and to Anthropic's cloud");
  target.querySelector<HTMLButtonElement>("[data-testid=setup-add-agent]")?.click();
  await settle();
  expect(offered()).toContain("Claude in the cloud");
});

it("adds an agent in the sheet, gives it a step and an exception, and removes it", async () => {
  const { core } = await show();
  setupPage.open = true;
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=setup-add-agent]")?.click();
  await settle();
  const sheet = () => target.querySelector<HTMLElement>("[data-testid=template-sheet]");
  expect(sheet()?.getAttribute("aria-label")).toBe("New agent");
  // It asks what the agent will do first, Builds picked.
  expect(
    [...(sheet()?.querySelectorAll("[aria-label='What will it do?'] [role=radio]") ?? [])].map((c) =>
      c.getAttribute("aria-checked") === "true"
        ? `[${c.querySelector(".card-name")?.textContent}]`
        : c.querySelector(".card-name")?.textContent,
    ),
  ).toEqual(["Plans", "[Builds]", "Checks", "Researches"]);
  const nameField = () => sheet()?.querySelector<HTMLInputElement>("input[placeholder=builder]");
  // The name is checked before the core is asked.
  fill(nameField(), "Builder");
  sheet()?.querySelector("form")?.requestSubmit();
  await settle();
  expect(sheet()?.querySelector("[role=alert]")?.textContent).toContain("a–z");
  expect(core.sent("team.save_template")).toHaveLength(0);
  fill(nameField(), "builder");
  fill(sheet()?.querySelector<HTMLInputElement>("input[placeholder='Code changes with tests']"), "Code changes");
  fill(sheet()?.querySelector("textarea"), "Write a failing test first.");
  sheet()?.querySelector("form")?.requestSubmit();
  await settle();
  expect(core.sent("team.save_template")[0]?.params).toEqual({
    project: "p1",
    place: "project",
    template: {
      name: "builder",
      agent: "claude",
      does: "builds",
      when: "Code changes",
      instructions: "Write a failing test first.",
    },
  });
  expect(sheet()).toBeNull();
  expect(target.querySelector("[data-testid=setup-agent]")?.textContent?.replace(/\s+/g, " ").trim()).toBe(
    "builder Claude · Builds",
  );

  choose(target.querySelector("#step-parts"), "builder");
  await settle();
  expect(core.sent("team.set_steps").at(-1)?.params).toEqual({ project: "p1", steps: { parts: "builder" } });
  // An exception is kept once it says when it applies.
  byText("Add exception")?.click();
  await settle();
  expect(core.sent("team.set_steps")).toHaveLength(1);
  fill(target.querySelector<HTMLInputElement>("[data-testid=setup-exception] input"), "UI work");
  await settle();
  expect(core.sent("team.set_steps").at(-1)?.params.steps).toEqual({
    parts: "builder",
    exceptions: [{ when: "UI work", template: "builder" }],
  });

  target.querySelector<HTMLButtonElement>("[data-testid=setup-agent]")?.click();
  await settle();
  expect(sheet()?.getAttribute("aria-label")).toBe("Agent builder");
  byText("Remove")?.click();
  await settle();
  expect(core.sent("team.remove_template")[0]?.params).toEqual({ project: "p1", place: "project", name: "builder" });
  expect(target.querySelector("[data-testid=setup-agent]")).toBeNull();
});

it("makes templates from the project's Claude subagents", async () => {
  const core = new FakeAgentCore();
  core.catalog = [
    {
      kind: "subagent",
      name: "reviewer",
      description: "Reviews a diff.",
      path: ".claude/agents/reviewer.md",
      agents: ["claude"],
      loads: "agent",
      fields: [],
      files: [],
      problem: null,
    },
  ];
  core.files.set(".claude/agents/reviewer.md", "---\nname: reviewer\n---\nRead the diff.");
  await show(core);
  setupPage.open = true;
  await settle();
  byText("Use from .claude/agents")?.click();
  await settle();
  expect(core.sent("team.save_template")[0]?.params.template).toEqual({
    name: "reviewer",
    agent: "claude",
    does: "builds",
    when: "Reviews a diff.",
    instructions: "Read the diff.",
  });
  // Made once: the button goes.
  expect(byText("Use from .claude/agents")).toBeUndefined();
});

it("sets how many agents work at once under Custom and shows what the core kept", async () => {
  const core = new FakeAgentCore();
  const sent: number[] = [];
  let limit = { limit: 3, default: 3, min: 1, max: 8 };
  const call = core.call.bind(core);
  core.call = ((request: Request) => {
    if (request.method === "agents.limit") return Promise.resolve({ type: "agents.limit", data: limit });
    if (request.method === "agents.set_limit") {
      sent.push(request.params.limit);
      if (request.params.limit > 8)
        return Promise.reject(new CoreError({ code: "bad_request", message: "the limit must be between 1 and 8" }));
      limit = { ...limit, limit: request.params.limit };
      return Promise.resolve({ type: "agents.limit", data: limit });
    }
    return call(request);
  }) as typeof core.call;
  await show(core);
  setupPage.open = true;
  await settle();
  await pick("setup-computer", "Your own number…");
  const field = () => target.querySelector<HTMLInputElement>("[data-testid=agent-limit] input");
  expect(field()?.value).toBe("3");
  const label = target.querySelector<HTMLLabelElement>("[data-testid=agent-limit] label");
  expect(label?.htmlFor).toBe(field()?.id);
  const change = async (value: string) => {
    const input = field();
    if (!input) throw new Error("no field");
    input.value = value;
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
  };
  await change("5");
  expect(field()?.value).toBe("5");
  await change("12");
  expect(sent).toEqual([5, 12]);
  expect(field()?.value).toBe("5");
  expect(target.querySelector("[data-testid=agent-limit] [role=alert]")?.textContent).toContain("between 1 and 8");
  // An empty field is not sent; it shows the kept number again.
  await change("");
  expect(sent).toEqual([5, 12]);
  expect(target.querySelector("[data-testid=agent-limit] [role=alert]")?.textContent).toContain("from 1 to 8");
});

it("keeps a plan from the Plan island, which then offers to plan it together", async () => {
  const { core } = await show();
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items[0]?.run();
  await settle();
  const keep = target.querySelector<HTMLInputElement>("[data-testid=setup-keep-plan]");
  expect(keep?.checked).toBe(false);
  keep?.click();
  await settle();
  expect(core.sent("coordinator.set_plan")[0]?.params).toEqual({ project: "p1", on: true });
  expect(target.querySelector("[data-testid=setup-plan-row]")?.textContent).toContain("No plan yet.");
  byText("Plan it together")?.click();
  await settle();
  expect(page()).toBeNull();
  expect(core.sent("coordinator.send")[0]?.params.text).toContain("Let's plan this project");
});

it("checks in on long tasks once More says so, naming it while folded", async () => {
  const { core } = await show();
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items[0]?.run();
  await settle();
  const hours = () => [...target.querySelectorAll<HTMLButtonElement>("[data-testid=setup-check-in] [role=radio]")];
  hours()[2]?.click();
  await settle();
  expect(core.sent("team.set_more")[0]?.params).toEqual({ project: "p1", more: { check_in_after: 2 } });
  expect(target.querySelector("[data-testid=setup-more] summary")?.textContent).toContain("Checks in after 2 h");
  // Back to the default: nothing is kept.
  hours()[0]?.click();
  await settle();
  expect(core.sent("team.set_more")[1]?.params).toEqual({ project: "p1", more: {} });
});

it("says where tasks end, and how pull requests merge and replies go only where tasks may end as one, naming each while folded", async () => {
  const { core } = await show();
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items[0]?.run();
  await settle();
  const summary = () => target.querySelector("[data-testid=setup-more] summary")?.textContent ?? "";
  const press = (id: string, label: string) =>
    [...target.querySelectorAll<HTMLButtonElement>(`[data-testid=${id}] [role=radio]`)]
      .find((b) => b.textContent === label)
      ?.click();
  // A pull request where one can open, by default: how it merges and replies go are set here too.
  expect(chips("setup-lands")).toEqual(["[Pull request when possible]", "Pull request", "Keep here"]);
  expect(chips("setup-merge")).toEqual(["[Ask me]", "When checks pass, unless risky", "When checks pass"]);
  expect(chips("setup-replies")).toEqual(["[Wait for my Post]", "Post them"]);
  // After Keep is for tasks that keep.
  expect(chips("setup-after-keep")).toEqual([]);

  press("setup-lands", "Pull request");
  await settle();
  expect(core.sent("team.set_more").at(-1)?.params).toEqual({ project: "p1", more: { lands: "pull_request" } });
  expect(summary()).toContain("Tasks end as: Pull request");

  press("setup-merge", "When checks pass, unless risky");
  await settle();
  press("setup-replies", "Post them");
  await settle();
  expect(core.sent("team.set_more").at(-1)?.params).toEqual({
    project: "p1",
    more: { lands: "pull_request", merge: "unless_risky", replies: true },
  });
  expect(summary()).toContain("Merges: When checks pass, unless risky");
  expect(summary()).toContain("Posts agents' replies");

  // Back to waiting for Post and to the default: nothing of either is kept.
  press("setup-replies", "Wait for my Post");
  await settle();
  press("setup-lands", "Pull request when possible");
  await settle();
  expect(core.sent("team.set_more").at(-1)?.params).toEqual({ project: "p1", more: { merge: "unless_risky" } });
  // Keep here: nothing about pull requests, After Keep instead.
  press("setup-lands", "Keep here");
  await settle();
  expect(summary()).toContain("Tasks end as: Keep here");
  expect(chips("setup-merge")).toEqual([]);
  expect(chips("setup-after-keep")).toEqual(["[Nothing]", "Commit", "Push", "Pull request"]);
});

it("keeps what done means and commits after Keep, naming both while folded", async () => {
  // After Keep is for a project whose tasks keep.
  const start = new FakeAgentCore();
  start.team = { ...start.team, more: { lands: "keep" } };
  const { core } = await show(start);
  target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
  flushSync();
  const items = contextMenu.open?.entries.filter((e): e is MenuItem => !!e && e !== "separator") ?? [];
  closeContextMenu();
  await items[0]?.run();
  await settle();
  const box = target.querySelector<HTMLTextAreaElement>("[data-testid=setup-done-means]");
  if (!box) throw new Error("no field");
  box.value = "The tests pass\n\n  Docs updated ";
  box.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(core.sent("team.set_more")[0]?.params).toEqual({
    project: "p1",
    more: { lands: "keep", done_means: ["The tests pass", "Docs updated"] },
  });
  expect(target.querySelector("[data-testid=setup-more] summary")?.textContent).toContain("2 lines of done");
  target.querySelectorAll<HTMLButtonElement>("[data-testid=setup-after-keep] [role=radio]")[1]?.click();
  await settle();
  expect(core.sent("team.set_more")[1]?.params).toEqual({
    project: "p1",
    more: { lands: "keep", done_means: ["The tests pass", "Docs updated"], after_keep: "commit" },
  });
  expect(target.querySelector("[data-testid=setup-more] summary")?.textContent).toContain("Commits after Keep");
  target.querySelectorAll<HTMLButtonElement>("[data-testid=setup-after-keep] [role=radio]")[3]?.click();
  await settle();
  expect(target.querySelector("[data-testid=setup-more] summary")?.textContent).toContain(
    "Opens a pull request after Keep",
  );
  target.querySelectorAll<HTMLButtonElement>("[data-testid=setup-after-keep] [role=radio]")[1]?.click();
  await settle();
  target.querySelectorAll<HTMLButtonElement>("[data-testid=setup-leave] [role=radio]")[2]?.click();
  await settle();
  expect(core.sent("team.set_more")[4]?.params.more).toMatchObject({ leave_for_me: 20 });
  expect(target.querySelector("[data-testid=setup-more] summary")?.textContent).toContain("Leaves 20% of plan");
});

it("switches parts at Claude's limit only to templates that build on another agent", async () => {
  const core = new FakeAgentCore();
  core.team.templates = [
    { place: "personal", template: { name: "planner", agent: "claude", does: "plans" } },
    { place: "personal", template: { name: "reader", agent: "gemini", does: "researches" } },
    { place: "personal", template: { name: "builder", agent: "codex" } },
  ];
  await show(core);
  setupPage.open = true;
  await settle();
  expect(chips("setup-at-limit")).toEqual(["[Wait]", "Codex"]);
  target.querySelectorAll<HTMLButtonElement>("[data-testid=setup-at-limit] [role=radio]")[1]?.click();
  await settle();
  expect(core.sent("team.set_more")[0]?.params).toEqual({ project: "p1", more: { at_limit: "builder" } });
  expect(target.querySelector("[data-testid=setup-more] summary")?.textContent).toContain("Switches at Claude's limit");
});

it("has no row for Claude's limit while Wait is all there is", async () => {
  await show();
  setupPage.open = true;
  await settle();
  expect(target.querySelector("[data-testid=setup-at-limit]")).toBeNull();
  expect(target.querySelector("[data-testid=setup-leave]")).not.toBeNull();
});

it("reports once a day and keeps quiet hours in the person's own time zone", async () => {
  const { core } = await show();
  setupPage.open = true;
  await settle();
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  expect(await pick("setup-reports", "Once a day")).toEqual(["Each step", "When a task ends", "Once a day"]);
  expect(core.sent("team.set_more")[0]?.params.more).toEqual({ reports: "daily", time_zone: zone });
  target.querySelector<HTMLInputElement>("[data-testid=setup-quiet]")?.click();
  await settle();
  expect(core.sent("team.set_more")[1]?.params.more).toEqual({
    reports: "daily",
    quiet: { from: "22:00", to: "08:00" },
    time_zone: zone,
  });
  fill(target.querySelector<HTMLInputElement>("[data-testid=setup-quiet-from]"), "23:30");
  await settle();
  expect(core.sent("team.set_more")[2]?.params.more.quiet).toEqual({ from: "23:30", to: "08:00" });
  // They sit in Working with you, so the folded More does not name them.
  expect(menu("setup-reports")).toBe("Once a day");
  expect(target.querySelector("[data-testid=setup-more] summary")?.textContent).not.toContain("Quiet");
  // Back to the defaults: the zone goes too.
  await pick("setup-reports", "When a task ends");
  target.querySelector<HTMLInputElement>("[data-testid=setup-quiet]")?.click();
  await settle();
  expect(JSON.parse(JSON.stringify(core.sent("team.set_more")[4]?.params.more))).toEqual({});
});
