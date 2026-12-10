import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentPrefs } from "../agents/prefs.svelte";
import { listCommands, registerCommand } from "../keys/commands";
import { registerContextKeys } from "../keys/context-keys";
import type { ConfigItem, CoreEvent, ProjectConfigReview, Request, Response } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { openSettings, registerSettingsCommands } from "./commands";
import { type PaneId, settings } from "./panes.svelte";
import TestHost from "./TestHost.svelte";
import { settingsWindow } from "./window.svelte";

/** Today at 09:12, when the last backup was made. */
const LAST_BACKUP = new Date().setHours(9, 12, 0, 0);
const asked: string[] = [];
const transport: Transport = {
  call: ((request: Request) => {
    asked.push(request.method);
    if (request.method === "info.get")
      return Promise.resolve({ type: "info", data: { name: "ovra", version: "1.2.3", mode: "headless" } });
    if (request.method === "info.backups" || request.method === "info.show_backups")
      return Promise.resolve({ type: "info.backups", data: { on: true, last_ms: LAST_BACKUP } });
    return Promise.reject(new Error(`unexpected ${request.method}`));
  }) as Transport["call"],
  onEvent: () => () => {},
};

let cleanup: (() => void)[] = [];

afterEach(() => {
  settingsWindow.close(false);
  for (const off of cleanup) off();
  cleanup = [];
});

/** A Keyboard row as it reads: the title and the keys, without its buttons. */
function rowText(row: Element): string {
  return `${row.querySelector("td")?.textContent ?? ""}${row.querySelector("kbd")?.textContent ?? ""}`;
}

async function settle(): Promise<void> {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

it("opens on a pane from its command, moves with the arrow keys and reopens on the last pane", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(
    registerSettingsCommands(),
    registerCommand({ id: "t.save", title: "Save", keys: "Mod+S", run: () => {} }),
  );
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  const run = (id: string) =>
    listCommands()
      .find((c) => c.id === id)
      ?.run();

  await run("settings.keyboard");
  await settle();
  const pane = () => target.querySelector("[data-testid=settings] section.pane");
  expect(pane()?.querySelector("h2")?.textContent).toBe("Keyboard");
  // The title sits above the part that scrolls, which starts at its top on each pane.
  const body = () => pane()?.querySelector<HTMLElement>(".body");
  expect(body()?.querySelector("h2")).toBeNull();
  expect(body()?.querySelector("table")).not.toBeNull();
  expect([...(pane()?.querySelectorAll("tr") ?? [])].map(rowText)).toEqual(["Open settingsCtrl+,", "SaveCtrl+S"]);
  // The search field takes focus; the list is one tab stop, and arrows move in it.
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Search settings");
  const current = () => target.querySelector<HTMLElement>("nav [aria-current=page]");
  (body() as HTMLElement).scrollTop = 120;
  current()?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true }));
  flushSync();
  // Keyboard sits under General; without a project there is no Access.
  expect(current()?.textContent).toBe("Agents");
  expect(body()?.scrollTop).toBe(0);
  expect(document.activeElement).toBe(current());
  current()?.dispatchEvent(new KeyboardEvent("keydown", { code: "End", bubbles: true }));
  await settle();
  expect(current()?.textContent).toBe("Devices");
  await run("settings.about");
  await settle();
  expect(pane()?.textContent).toContain("ovra 1.2.3");
  // The daily copy of the database: when, and its folder one press away.
  const backups = pane()?.querySelector("[data-testid=about-backups]");
  expect(backups?.textContent?.replace(/\s+/g, " ").trim()).toBe(
    `Backups daily, last today 09:12 ${backups?.querySelector("button")?.textContent}`,
  );
  backups?.querySelector("button")?.click();
  expect(asked).toContain("info.show_backups");

  settingsWindow.close(false);
  await run("settings.open");
  flushSync();
  expect(pane()?.querySelector("h2")?.textContent).toBe("About");
  // The key that opened it closes it again.
  await run("settings.open");
  flushSync();
  expect(pane()).toBeNull();
});

it("lists every key by where it works, keys of one place too, and filters them", async () => {
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(
    registerSettingsCommands(),
    registerContextKeys([
      { keys: "Y", title: "Allow", where: "Approvals" },
      { keys: "S", title: "Stage", where: "Git" },
      { keys: "Shift+F10", title: "Open the menu", where: "Editor" },
    ]),
    registerCommand({ id: "t.rename", title: "Rename symbol", keys: "F2", where: "Editor", run: () => {} }),
    () => {
      unmount(app);
      target.remove();
    },
  );
  await listCommands()
    .find((c) => c.id === "settings.keyboard")
    ?.run();
  await settle();
  const groups = () =>
    [...target.querySelectorAll("table")].map((table) => [
      document.getElementById(table.getAttribute("aria-labelledby") ?? "")?.textContent,
      [...table.querySelectorAll("tr")].map(rowText),
    ]);
  expect(groups()).toEqual([
    ["Everywhere", ["Open settingsCtrl+,"]],
    ["Approvals", ["AllowY"]],
    ["Editor", ["Rename symbolF2", "Open the menuShift+F10"]],
    ["Git", ["StageS"]],
  ]);
  expect(target.querySelector("section.pane")?.textContent).toContain("Shortcuts work on any keyboard layout");

  const filter = target.querySelector<HTMLInputElement>("[data-testid=keys-filter]");
  if (!filter) throw new Error("no filter");
  filter.value = "git";
  filter.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(groups()).toEqual([["Git", ["StageS"]]]);
  // The first Escape clears the filter and keeps Settings open.
  filter.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true, cancelable: true }));
  flushSync();
  expect(filter.value).toBe("");
  expect(settingsWindow.open).toBe(true);
  expect(groups()).toHaveLength(4);
});

it("shows only the open project's Claude settings, and re-reads them when they may have changed", async () => {
  const asked: { project: string; answer: (review: ProjectConfigReview) => void }[] = [];
  const listeners: ((event: CoreEvent) => void)[] = [];
  const core: Transport = {
    call: ((request: Request) =>
      request.method === "agents.project_config"
        ? new Promise<Response>((resolve) =>
            asked.push({
              project: request.params.project,
              answer: (data) => resolve({ type: "agents.project_config", data }),
            }),
          )
        : transport.call(request)) as Transport["call"],
    onEvent: (listener) => {
      listeners.push(listener);
      return () => listeners.splice(listeners.indexOf(listener), 1);
    },
  };
  const emit = (event: CoreEvent) => {
    for (const listener of listeners) listener(event);
  };
  const config = (items: ConfigItem[]): ProjectConfigReview => ({
    current: { fingerprint: "f", items },
    trusted: null,
  });
  const skills = config([{ path: ".claude/skills", kind: "skills", entries: ["a"] }]);
  const project = (id: string) => ({ id, name: id, root: `/${id}`, last_opened_ms: null, trusted: false });
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = project("p1");
  const app = mount(TestHost, { target, props: { transport: core, workspace } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  await listCommands()
    .find((c) => c.id === "settings.trust")
    ?.run();
  await settle();
  const pane = () => target.querySelector("[data-testid=trust-settings]")?.textContent ?? "";
  asked[0]?.answer(skills);
  await settle();
  expect(pane()).toContain("Not trusted");

  // "Check and trust…" closes Settings, which lies over the card, and opens the trust card.
  const ran: string[] = [];
  cleanup.push(
    registerCommand({ id: "projects.review_trust", title: "Trust", run: () => void ran.push("trust card") }),
  );
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Check and trust…")?.click();
  await settle();
  expect(ran).toEqual(["trust card"]);
  expect(settingsWindow.open).toBe(false);
  await listCommands()
    .find((c) => c.id === "settings.trust")
    ?.run();
  await settle();
  asked[1]?.answer(skills);
  await settle();
  expect(pane()).toContain("Not trusted");

  // A read for p1 still on its way when p2 opens: p1's list neither stays nor comes back.
  emit({ type: "fs.changed", data: { project: "p1", paths: [".claude/skills/a/SKILL.md"] } });
  workspace.project = project("p2");
  await settle();
  expect(pane()).toContain("Reading the project's settings");
  expect(asked.map((a) => a.project)).toEqual(["p1", "p1", "p1", "p2"]);
  asked[3]?.answer(config([]));
  asked[2]?.answer(skills);
  await settle();
  expect(pane()).toContain("None: this project brings no Claude settings");

  emit({ type: "review.changed", data: { project: "p1", id: "r1" } });
  emit({ type: "review.changed", data: { project: "p2", id: "r2" } });
  await settle();
  expect(asked.map((a) => a.project)).toEqual(["p1", "p1", "p1", "p2", "p2"]);
});

it("leaves Agents at once to the Coordinator's setup", async () => {
  const core = new FakeAgentCore();
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  await listCommands()
    .find((c) => c.id === "settings.agents")
    ?.run();
  await settle();
  expect(target.querySelector("[data-testid=keep-changes], [data-testid=archive-rules]")).not.toBeNull();
  expect(target.querySelector("[data-testid=agent-limit]")).toBeNull();
});

it("offers the terminal start only where the runtime can do it, and keeps the core's choice", async () => {
  const sent: boolean[] = [];
  let on = false;
  let listeners: ((event: CoreEvent) => void)[] = [];
  const claude = {
    id: "claude" as const,
    name: "Claude",
    capabilities: {} as never,
    terminal: {} as never,
  };
  const core: Transport = {
    call: ((request: Request) => {
      if (request.method === "agents.providers") return Promise.resolve({ type: "agents.providers", data: [claude] });
      if (request.method === "agents.terminal") return Promise.resolve({ type: "agents.terminal", data: { on } });
      if (request.method === "agents.set_terminal") {
        sent.push(request.params.on);
        on = request.params.on;
        return Promise.resolve({ type: "agents.terminal", data: { on } });
      }
      return transport.call(request);
    }) as Transport["call"],
    onEvent: (listener) => {
      listeners.push(listener);
      return () => {
        listeners = listeners.filter((l) => l !== listener);
      };
    },
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  await listCommands()
    .find((c) => c.id === "settings.extras")
    ?.run();
  await settle();
  await settle();
  const toggle = () => target.querySelector<HTMLInputElement>("[data-testid=terminal-start]");
  expect(toggle()?.checked).toBe(false);
  expect(target.querySelector("[data-testid=settings-extras]")?.textContent).toContain("Start Claude in a terminal");
  const input = toggle();
  if (!input) throw new Error("no switch");
  input.checked = true;
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(sent).toEqual([true]);
  expect(toggle()?.checked).toBe(true);
  // Another window turned it off: this one follows.
  for (const l of listeners) l({ type: "agents.terminal_changed", data: { on: false } } as CoreEvent);
  await settle();
  expect(toggle()?.checked).toBe(false);
});

it("hides the terminal start where the runtime cannot do it", async () => {
  const core: Transport = {
    call: ((request: Request) => {
      if (request.method === "agents.providers")
        return Promise.resolve({
          type: "agents.providers",
          data: [{ id: "claude", name: "Claude", capabilities: {} as never }],
        });
      if (request.method === "agents.terminal")
        return Promise.resolve({ type: "agents.terminal", data: { on: false } });
      return transport.call(request);
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  await listCommands()
    .find((c) => c.id === "settings.extras")
    ?.run();
  await settle();
  await settle();
  expect(target.querySelector("[data-testid=terminal-start]")).toBeNull();
});

it("turns the agents' resource usage on and off, off at first", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
    agentPrefs.showResources = false;
    agentPrefs.attempts = false;
  });
  await listCommands()
    .find((c) => c.id === "settings.extras")
    ?.run();
  await settle();
  const toggle = target.querySelector<HTMLInputElement>("[data-testid=show-resources]");
  expect(toggle?.checked).toBe(false);
  toggle?.click();
  await settle();
  expect(agentPrefs.showResources).toBe(true);
  // Several attempts at one task are off at first too.
  const attempts = target.querySelector<HTMLInputElement>("[data-testid=offer-attempts]");
  expect(attempts?.checked).toBe(false);
  attempts?.click();
  await settle();
  expect(agentPrefs.attempts).toBe(true);
});

it("sets how many research agents work at once, apart from the other agents", async () => {
  const sent: number[] = [];
  let limit = { limit: 2, default: 2, min: 0, max: 5 };
  const core: Transport = {
    call: ((request: Request) => {
      if (request.method === "agents.limit")
        return Promise.resolve({ type: "agents.limit", data: { limit: 3, default: 3, min: 1, max: 8 } });
      if (request.method === "agents.research_limit")
        return Promise.resolve({ type: "agents.research_limit", data: limit });
      if (request.method === "agents.set_research_limit") {
        sent.push(request.params.limit);
        limit = { ...limit, limit: request.params.limit };
        return Promise.resolve({ type: "agents.research_limit", data: limit });
      }
      return transport.call(request);
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  await listCommands()
    .find((c) => c.id === "settings.extras")
    ?.run();
  await settle();
  const box = () => target.querySelector("[data-testid=research-limit]");
  const field = () => box()?.querySelector<HTMLInputElement>("input");
  expect(box()?.textContent).toContain("Research agents at once");
  expect(box()?.textContent).toContain("0 turns research off");
  expect(field()?.value).toBe("2");
  const input = field();
  if (!input) throw new Error("no field");
  input.value = "0";
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(sent).toEqual([0]);
  expect(field()?.value).toBe("0");
});

it("opens as a window that finds panes by their words, closes on Escape and gives focus back", async () => {
  const target = document.body.appendChild(document.createElement("div"));
  const before = document.body.appendChild(document.createElement("button"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
    before.remove();
  });
  before.focus();
  await listCommands()
    .find((c) => c.id === "settings.open")
    ?.run();
  await settle();
  const window = target.querySelector<HTMLElement>("[role=dialog][aria-modal=true]");
  expect(window?.getAttribute("aria-label")).toBe("Settings");
  const search = target.querySelector<HTMLInputElement>("[data-testid=settings-search]");
  if (!search) throw new Error("no search");
  expect(document.activeElement).toBe(search);
  const listed = () => [...target.querySelectorAll("nav button")].map((b) => b.textContent);
  const press = (code: string) =>
    search.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));

  search.value = "hotkeys";
  search.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(listed()).toEqual(["Keyboard"]);
  press("Enter");
  flushSync();
  expect(target.querySelector("section.pane h2")?.textContent).toBe("Keyboard");

  search.value = "zzz";
  search.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(target.querySelector("nav [role=status]")?.textContent).toBe("No settings match “zzz”.");
  // The first Escape empties the search, the next one closes the window.
  press("Escape");
  flushSync();
  expect([search.value, listed()]).toEqual(["", ["General", "Agents", "Extras", "Devices"]]);
  press("Escape");
  flushSync();
  expect(target.querySelector("[role=dialog]")).toBeNull();
  expect(document.activeElement).toBe(before);
});

it("titles a page a pane opened, with one way back that takes the focus", async () => {
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    settings.sub = null;
    unmount(app);
    target.remove();
  });
  openSettings("editor");
  await settle();
  let backs = 0;
  settings.sub = { title: "CSV table", detail: "1.2.0", back: () => backs++ };
  await settle();
  const head = target.querySelector("section.pane header");
  expect(head?.querySelector("h2")?.textContent?.trim()).toBe("CSV table 1.2.0");
  const back = target.querySelectorAll<HTMLButtonElement>("[data-testid=settings-back]");
  expect([...back].map((b) => b.textContent)).toEqual(["Editor"]);
  expect(document.activeElement).toBe(back[0]);
  back[0]?.click();
  expect(backs).toBe(1);
  // Escape from there still closes the window.
  back[0]?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true, cancelable: true }));
  flushSync();
  expect(target.querySelector("[role=dialog]")).toBeNull();
});

it("lists five groups, opens a pane from its group page and goes back to it", async () => {
  const target = document.body.appendChild(document.createElement("div"));
  const workspace = new Workspace();
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  const run = (id: string) =>
    listCommands()
      .find((c) => c.id === id)
      ?.run();
  expect(listCommands().some((c) => c.id === "settings.claude")).toBe(false);
  settings.pane = "agents";
  await run("settings.open");
  await settle();
  const names = () => [...target.querySelectorAll("nav button")].map((b) => b.textContent);
  const title = () => target.querySelector("section.pane h2")?.textContent;
  expect(names()).toEqual(["General", "Agents", "Extras", "Devices"]);
  expect(target.querySelector("nav h3")).toBeNull();
  expect(title()).toBe("Agents");
  expect(workspace.place.settings).toBe("agents");

  await run("settings.general");
  await settle();
  expect(workspace.place.settings).toBe("general");
  const row = target.querySelector<HTMLButtonElement>("[data-testid=open-editor]");
  row?.focus();
  row?.click();
  await settle();
  expect(title()).toBe("Editor");
  // The row that opened it went with its pane: the way back has the focus, so Escape still closes the window.
  expect(document.activeElement).toBe(target.querySelector("[data-testid=settings-back]"));
  // The group stays marked in the list while one of its panes shows.
  expect(target.querySelector("nav [aria-current=page]")?.textContent).toBe("General");
  expect(workspace.place.settings).toBe("general");
  target.querySelector<HTMLButtonElement>("[data-testid=settings-back]")?.click();
  flushSync();
  expect(title()).toBe("General");

  settingsWindow.close(false);
  flushSync();
  expect(workspace.place.settings).toBeNull();
});

it("on the board fills each group page and opens Skills and tools as a sheet", async () => {
  const target = document.body.appendChild(document.createElement("div"));
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  const show = async (pane: PaneId) => {
    openSettings(pane);
    await settle();
    return target.querySelector<HTMLElement>("section.pane .body");
  };
  const rows = (body: HTMLElement | null) =>
    [...(body?.querySelectorAll("[data-testid^=open-] .name") ?? [])].map((n) => n.textContent);

  const general = await show("general");
  expect(general?.querySelector("[data-testid=appearance] [aria-checked=true]")?.textContent).toBe("System");
  // The pane list holds only items (its rules are drawn, not read), and no unnamed landmark sits beside it.
  expect(
    [...target.querySelectorAll("#settings-panes ul > *")].every((c) => c.tagName === "LI" && !c.hasAttribute("role")),
  ).toBe(true);
  expect(target.querySelectorAll("#settings-panes ul > li.rule[aria-hidden=true]").length).toBeGreaterThan(0);
  expect(target.querySelector("aside")).toBeNull();
  expect(general?.querySelector("[data-testid=notifications-state]")).not.toBeNull();
  // Settings B: every setting is a row in an island, its state at the row's end.
  expect(general?.querySelector("[data-testid=notifications-state]")?.closest(".xrow")).not.toBeNull();
  expect(
    general?.querySelector("#done-sound")?.closest(".xrow")?.querySelector("label[for=done-sound]"),
  ).not.toBeNull();
  // Rows at their defaults carry no second line: what they do is in their tooltip.
  expect(general?.querySelector("#done-sound")?.closest(".xrow")?.querySelector(".hint")).toBeNull();
  expect(general?.querySelector("label[for=done-sound]")?.getAttribute("title")).toBe("Also while Ovra is in front");
  expect(rows(general)).toEqual([
    "Themes",
    "Editor",
    "Computer",
    "Keyboard",
    "Accessibility",
    "About",
    "Servers",
    "Copies",
  ]);
  expect(general?.textContent).toContain("This project · demo");
  // The project's servers are a sheet over the board.
  general?.querySelector<HTMLButtonElement>("[data-testid=open-servers]")?.click();
  flushSync();
  expect(workspace.place.sheet).toEqual({ kind: "view", name: "servers" });
  expect(settingsWindow.open).toBe(false);

  const extras = await show("extras");
  for (const id of ["offer-plan-first", "offer-attempts", "show-resources"])
    expect(extras?.querySelector(`[data-testid=${id}]`), id).not.toBeNull();

  const copies = await show("copies");
  expect(copies?.querySelector("[data-testid=no-leftovers]")?.textContent).toBe("None.");
  // How a copy is made waits behind Learn more.
  expect(copies?.querySelector("details")?.open).toBe(false);

  const devices = await show("devices");
  expect(rows(devices)).toEqual(["Phone", "Remote machines"]);

  const agents = await show("agents");
  expect(rows(agents)).toEqual(["Setup check"]);
  agents?.querySelector<HTMLButtonElement>("[data-testid=open-skills]")?.click();
  flushSync();
  expect(settingsWindow.open).toBe(false);
  expect(workspace.place.sheet).toEqual({ kind: "view", name: "catalog" });
});

it("lists the extras that were on first, and a switch flipped now stays in its row", async () => {
  agentPrefs.showPassport = true;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
    agentPrefs.showPassport = false;
    agentPrefs.planFirst = false;
  });
  openSettings("extras");
  await settle();
  const groups = () =>
    [...target.querySelectorAll("[data-testid=settings-extras] section")].map((s) => ({
      name: s.querySelector("h3")?.textContent,
      rows: [...s.querySelectorAll("input[role=switch]")].map((i) => i.getAttribute("data-testid")),
    }));
  expect(groups().slice(0, 2)).toEqual([
    { name: "On", rows: ["show-passport"] },
    { name: "Starting tasks", rows: ["offer-plan-first", "offer-attempts", "offer-multi-repo"] },
  ]);
  // Each switch is named by its short label, with its one line as the description.
  const plan = target.querySelector<HTMLInputElement>("[data-testid=offer-plan-first]");
  expect(plan?.labels?.[0]?.textContent).toBe("Plan first");
  plan?.click();
  await settle();
  expect(agentPrefs.planFirst).toBe(true);
  expect(groups()[0]?.rows).toEqual(["show-passport"]);
});

it("takes the recommended answer after 30 minutes only once the person turns it on", async () => {
  const core = new FakeAgentCore();
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  await listCommands()
    .find((c) => c.id === "settings.extras")
    ?.run();
  await settle();
  await settle();
  const toggle = target.querySelector<HTMLInputElement>("[data-testid=take-recommended]");
  expect(toggle?.checked).toBe(false);
  toggle?.click();
  await settle();
  expect(core.sent("board.set_take_recommended").map((c) => c.params)).toEqual([{ on: true }]);
  expect(core.takeRecommended).toBe(true);
});

it("keeps a task's changes automatically until the person picks their own review", async () => {
  const core = new FakeAgentCore();
  // The project's Coordinator decides On its own: it keeps work whatever this says, and the field tells.
  core.decides.set("p1", "alone");
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: core, workspace } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
  });
  await listCommands()
    .find((c) => c.id === "settings.agents")
    ?.run();
  await settle();
  await settle();
  const alone = () => target.querySelector("[data-testid=keep-changes-alone]")?.textContent;
  expect(alone()).toBeUndefined();
  const select = target.querySelector<HTMLSelectElement>("[data-testid=keep-changes]");
  expect(select?.value).toBe("auto");
  if (select) {
    select.value = "review";
    select.dispatchEvent(new Event("change", { bubbles: true }));
  }
  await settle();
  expect(core.sent("review.set_auto_keep").map((c) => c.params)).toEqual([{ on: false }]);
  expect(core.autoKeep).toBe(false);
  expect(alone()).toBe("On its own keeps it in this project.");
});

it("says what Model and effort does only once it is changed from Auto", async () => {
  const core = new FakeAgentCore();
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  cleanup.push(registerSettingsCommands(), () => {
    unmount(app);
    target.remove();
    agentPrefs.levelRule = { kind: "auto" };
  });
  await listCommands()
    .find((c) => c.id === "settings.agents")
    ?.run();
  await settle();
  const rule = () => target.querySelector("[data-testid=level-rule]");
  expect(rule()?.querySelector(".hint")).toBeNull();
  expect(rule()?.querySelector("#level-rule")?.getAttribute("title")).toBe(
    "The Coordinator picks for each task and part.",
  );
  const select = rule()?.querySelector<HTMLSelectElement>("#level-rule");
  if (select) {
    select.value = "always";
    select.dispatchEvent(new Event("change", { bubbles: true }));
  }
  await settle();
  expect(rule()?.querySelector(".hint")?.textContent).toBe("One choice for every task; nothing is picked.");
});

it("in a narrow window shows the page list first, then one page full width with a way back", async () => {
  const real = globalThis.matchMedia;
  globalThis.matchMedia = ((query: string) => ({
    matches: query.includes("max-width: 720px"),
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  })) as unknown as typeof matchMedia;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
    globalThis.matchMedia = real;
  });
  openSettings("general");
  await settle();
  const dialog = () => target.querySelector<HTMLElement>("[data-testid=settings]");
  expect(dialog()?.querySelector("nav")).not.toBeNull();
  expect(dialog()?.querySelector("section.pane")).toBeNull();
  dialog()?.querySelector<HTMLButtonElement>("[data-pane=devices]")?.click();
  await settle();
  expect(dialog()?.querySelector("nav")).toBeNull();
  expect(dialog()?.querySelector("section.pane h2")?.textContent).toBe("Devices");
  const back = dialog()?.querySelector<HTMLButtonElement>("[data-testid=settings-back]");
  expect(back?.textContent).toBe("Settings");
  back?.click();
  await settle();
  expect(dialog()?.querySelector("section.pane")).toBeNull();
  expect(document.activeElement?.getAttribute("data-pane")).toBe("devices");
});

it("offers the Web Inspector only in the app window, and turning it on opens it", async () => {
  const calls: [boolean, boolean][] = [];
  const app_window: Transport = {
    ...transport,
    setDevtools: (on, open) => {
      calls.push([on, open]);
      return Promise.resolve(true);
    },
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport: app_window, workspace: new Workspace() } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
    agentPrefs.webInspector = false;
  });
  openSettings("extras");
  await settle();
  const inspector = target.querySelector<HTMLInputElement>("[data-testid=web-inspector-switch]");
  expect(inspector?.checked).toBe(false);
  inspector?.click();
  await settle();
  // The app was asked once whether it has one, keeping the switch as it was.
  expect([agentPrefs.webInspector, calls]).toEqual([
    true,
    [
      [false, false],
      [true, true],
    ],
  ]);
  inspector?.click();
  await settle();
  expect([agentPrefs.webInspector, calls.at(-1)]).toEqual([false, [false, false]]);
});

it("has no Web Inspector switch in a browser tab or a build without one", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const without: Transport = { ...transport, setDevtools: () => Promise.resolve(false) };
  const app = mount(TestHost, { target, props: { transport: without, workspace: new Workspace() } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("extras");
  await settle();
  expect(target.querySelector("[data-testid=web-inspector-switch]")).toBeNull();
});
