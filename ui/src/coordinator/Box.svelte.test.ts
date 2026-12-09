import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentPrefs } from "../agents/prefs.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { CHECK_MS, claudeSignIn } from "../agents/setup/sign-in.svelte";
import { look, startLook } from "../look/look.svelte";
import { settings } from "../settings/panes.svelte";
import { FADE_MS } from "../shell/scheme-fade";
import { Workspace } from "../shell/workspace.svelte";
import { handleOpenTerminalIn, type OpenIn } from "../terminal/open-in";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  agentPrefs.planFirst = false;
  agentPrefs.levelRule = { kind: "auto" };
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

const chips = () => [...target.querySelectorAll<HTMLButtonElement>(".msg-under button")];
const chip = (name: RegExp) => chips().find((b) => name.test(b.getAttribute("aria-label") ?? b.textContent ?? ""));

it("asks one question per chip, and a picked answer closes its menu and names itself on the chip", async () => {
  agentPrefs.planFirst = true;
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  // No Options menu and no list of features that are off: only the chips that are a choice now.
  expect(target.textContent).not.toContain("Options");
  expect(target.textContent).not.toContain("Turn on in Settings");
  expect(chips().map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual([
    "How it runs: Coordinator",
    "Agent sees what you have open",
    "Run settings: Default model",
  ]);
  expect(chip(/^How it runs/)?.textContent?.trim()).toBe("");

  chip(/^How it runs/)?.click();
  await settle();
  const answers = [...target.querySelectorAll('[role="menuitemradio"]')];
  // One list with one check: the ways exclude each other, so they are not switches.
  expect(answers.map((a) => a.querySelector(".grow")?.firstChild?.textContent)).toEqual([
    "Coordinator",
    "One agent",
    "In my folder",
    "Research only",
  ]);
  expect(answers.map((a) => a.getAttribute("aria-checked"))).toEqual(["true", "false", "false", "false"]);
  (answers[2] as HTMLButtonElement).click();
  await settle();
  expect(target.querySelector('[role="menuitemradio"]')).toBeNull();
  expect(chip(/^How it runs/)?.getAttribute("aria-label")).toBe("How it runs: In my folder");
  // Changed from the default, the chip says its way; as the Coordinator it shows only its icon.
  expect(chip(/^How it runs/)?.textContent?.trim()).toBe("In my folder");

  // Plan first, on in Extras, fits one agent's task: a chip that toggles in place.
  const plan = chip(/^Plan first$/);
  expect(plan?.getAttribute("aria-pressed")).toBe("false");
  plan?.click();
  await settle();
  expect(chip(/^Plan first$/)?.getAttribute("aria-pressed")).toBe("true");

  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  field.value = "Fix the typo";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("agents.start")[0]?.params).toMatchObject({ mode: "direct", plan_first: true });
  // The folder is for one task: the chip is back on the Coordinator.
  expect(chip(/^How it runs/)?.getAttribute("aria-label")).toBe("How it runs: Coordinator");
});

it("offers Claude's commands: /model picks this task's model, and a command runs as one agent", async () => {
  const core = new FakeAgentCore();
  core.catalog = [
    {
      kind: "skill",
      name: "ship",
      description: "Ship it",
      path: ".claude/skills/ship/SKILL.md",
      agents: ["claude"],
      loads: "when_trusted",
      fields: [],
      files: [],
      problem: null,
    },
  ];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  const type = async (text: string) => {
    field.value = text;
    field.setSelectionRange(text.length, text.length);
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
  };
  const press = async (code: string) => {
    field.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true }));
    await settle();
  };
  const options = () => [...target.querySelectorAll('[data-testid="slash-menu"] [role="option"]')];

  // A new task has no conversation yet: /clear and /compact are not offered.
  await type("/");
  const names = options().map((o) => o.querySelector(".name")?.textContent);
  expect(names).toEqual(expect.arrayContaining(["/model", "/init", "/security-review"]));
  expect(names).not.toContain("/clear");
  // The arrows keep the highlighted row in view.
  const shown: string[] = [];
  Element.prototype.scrollIntoView = function (this: Element) {
    shown.push(this.id);
  };
  await press("ArrowDown");
  expect(shown.at(-1)).toMatch(/-option-1$/);
  Reflect.deleteProperty(Element.prototype, "scrollIntoView");
  expect([...target.querySelectorAll('[data-testid="slash-group"]')].map((g) => g.textContent?.trim())).toEqual([
    "Claude",
    "This project Loads once you trust it Trust…",
  ]);
  // With no templates yet, one quiet last line says where they come from; it is not a row.
  expect(target.querySelector('[data-testid="slash-no-templates"]')?.textContent?.trim()).toBe(
    "No templates yet Make one…",
  );
  expect(options().map((o) => o.querySelector(".name")?.textContent)).not.toContain("Task templates…");
  // Templates live in Settings > Extras.
  target.querySelector<HTMLButtonElement>('[data-testid="slash-no-templates"] button')?.click();
  await settle();
  expect(settings.pane).toBe("extras");
  expect(field.value).toBe("");

  // /model lists the models; a pick sets the task's model and leaves the box empty.
  await type("/mod");
  await press("Enter");
  expect(field.value).toBe("/model ");
  expect(options().map((o) => o.querySelector(".name")?.textContent)).toEqual([
    "fable",
    "opus",
    "sonnet",
    "haiku",
    "default",
  ]);
  await type("/model hai");
  await press("Enter");
  expect(field.value).toBe("");
  expect(chip(/^Run settings/)?.getAttribute("aria-label")).toBe("Run settings: Haiku");

  // A Claude command runs in its own session: the Coordinator would only read the words.
  await type("/ini");
  await press("Enter");
  expect(field.value).toBe("/init ");
  expect(chip(/^How it runs/)?.getAttribute("aria-label")).toBe("How it runs: One agent");
  await press("Enter");
  expect(core.sent("coordinator.send")).toEqual([]);
  expect(core.sent("orchestration.start")[0]?.params).toMatchObject({ prompt: "/init", model: "haiku" });
  // The typed model was for that task: the run settings are default again.
  expect(chip(/^Run settings/)?.getAttribute("aria-label")).toBe("Run settings: Default model");
  expect(chip(/^How it runs/)?.getAttribute("aria-label")).toBe("How it runs: Coordinator");
});

it("takes a typed /model out of the text, and refuses a word that is no model", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  const send = async (text: string) => {
    field.value = text;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    // The menu closed with Escape: Enter starts.
    field.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
    field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
    await settle();
  };
  await send("/model opus ");
  expect(core.sent("orchestration.start")).toEqual([]);
  expect(core.sent("coordinator.send")).toEqual([]);
  expect(field.value).toBe("");
  expect(chip(/^Run settings/)?.getAttribute("aria-label")).toBe("Run settings: Opus");

  await send("/model gpt fix it");
  expect(target.textContent).toContain('"gpt" is not a model');
  expect(core.sent("coordinator.send")).toEqual([]);

  await send("/model sonnet fix the login");
  expect(core.sent("coordinator.send")[0]?.params).toMatchObject({ text: "fix the login", model: "sonnet" });
});

it("sends Settings' ceiling with a task, and a model picked for it instead", async () => {
  agentPrefs.levelRule = { kind: "cap", model: "sonnet", effort: "high" };
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  const send = async (text: string) => {
    field.value = text;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
    field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
    await settle();
  };
  await send("fix the login");
  expect(core.sent("coordinator.send")[0]?.params).toMatchObject({
    text: "fix the login",
    levels: { cap: { model: "sonnet", effort: "high" } },
  });
  await send("/model opus fix the chart");
  const picked = core.sent("coordinator.send")[1]?.params;
  expect(picked).toMatchObject({ model: "opus" });
  expect(picked).not.toHaveProperty("levels");
});

it("puts long words pasted from a chat into the sentence as one quote pill, sent as a quote", async () => {
  localStorage.removeItem("ovra.quotes");
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  field.focus();
  field.value = "Handle this ";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.setSelectionRange(12, 12);
  const words = "Tetiana Buian  [2:07 PM]\nThe tablet screen is off.\nBuild 25";
  const paste = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(paste, "clipboardData", {
    value: {
      files: [],
      items: [],
      types: ["text/plain"],
      getData: (kind: string) => (kind === "text/plain" ? words : ""),
    },
  });
  field.dispatchEvent(paste);
  await settle();
  expect(paste.defaultPrevented).toBe(true);
  expect(field.value).toBe("Handle this \u2003\u2060Tetiana\u00a0Buian\u00a0·\u00a03\u00a0lines ");
  expect(target.querySelector("[data-testid=context-pills] .pill.quote")).not.toBeNull();

  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("coordinator.send")[0]?.params).toMatchObject({
    text: `Handle this\n<quote from="Tetiana Buian">\n${words}\n</quote>`,
  });
});

it("puts four or more files pasted at once into the sentence as one pill, and Backspace takes them all", async () => {
  localStorage.removeItem("ovra.file-groups");
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  field.focus();
  const zips = [1, 2, 3, 4, 5].map((n) => new File(["zip"], `feedback (${n}).zip`, { type: "application/zip" }));
  const paste = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(paste, "clipboardData", { value: { files: zips, getData: () => "" } });
  field.dispatchEvent(paste);
  for (let i = 0; i < 6; i++) await settle();
  expect(field.value).toBe("\u2003\u20605\u00a0files ");
  expect(target.querySelector("[data-testid=context-pills] .pill.group")?.textContent).toBe("\u2003\u20605\u00a0files");
  expect(target.querySelector("[data-testid=context-chip]")).toBeNull();

  field.setSelectionRange(field.value.length - 1, field.value.length - 1);
  field.dispatchEvent(
    new KeyboardEvent("keydown", { code: "Backspace", key: "Backspace", bubbles: true, cancelable: true }),
  );
  await settle();
  expect(field.value).toBe("");
  expect(target.querySelector("[data-testid=context-pills] .pill")).toBeNull();
});

it("puts a pasted screenshot into the sentence as a pill, and Backspace takes the pill and its file out", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector("textarea");
  if (!field) throw new Error("no field");
  field.focus();
  field.value = "Look at ";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.setSelectionRange(8, 8);
  const shot = new File(["png"], "Screenshot 2026-12-04 at 10.33.36.png", { type: "image/png" });
  const paste = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(paste, "clipboardData", { value: { files: [shot], getData: () => "" } });
  field.dispatchEvent(paste);
  for (let i = 0; i < 4; i++) await settle();
  // One unbreakable run: a joiner after the mark and a no-break space in the name.
  expect(field.value).toBe("Look at \u2003\u2060Screenshot\u00a010.33 ");
  expect(target.querySelector("[data-testid=context-pills] .pill")?.textContent).toBe(
    "\u2003\u2060Screenshot\u00a010.33",
  );
  // The pill is in the text: no chip under the field says it again.
  expect(target.querySelector("[data-testid=context-chip]")).toBeNull();

  field.setSelectionRange(field.value.length - 1, field.value.length - 1);
  field.dispatchEvent(
    new KeyboardEvent("keydown", { code: "Backspace", key: "Backspace", bubbles: true, cancelable: true }),
  );
  await settle();
  expect(field.value).toBe("Look at ");
  expect(target.querySelector("[data-testid=context-pills] .pill")).toBeNull();
});

it("puts a part of the screen the person picks in as a screenshot pill, and a cancelled pick adds nothing", async () => {
  const core = new FakeAgentCore();
  const shots: (File | null)[] = [
    null,
    new File(["png"], "Screenshot 2026-12-09 at 10-33-36.png", { type: "image/png" }),
  ];
  Object.assign(core, { captureScreen: async () => shots.shift() ?? null });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const camera = target.querySelector<HTMLButtonElement>("[data-testid=capture-screen]");
  camera?.click();
  await settle();
  expect(target.querySelector("[data-testid=context-pills] .pill")).toBeNull();
  camera?.click();
  for (let i = 0; i < 4; i++) await settle();
  expect(target.querySelector("[data-testid=context-pills] .pill")?.textContent).toContain("Screenshot");
});

it("offers no camera where the app cannot take a part of the screen", async () => {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: new FakeAgentCore(), workspace } });
  await settle();
  expect(target.querySelector("[data-testid=capture-screen]")).toBeNull();
});

it("gives the pills' layer the field's ground again when the window turns light or dark", async () => {
  const root = document.createElement("html");
  const stopLook = startLook(root);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  try {
    const core = new FakeAgentCore();
    const workspace = new Workspace();
    workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    app = mount(TestHost, { target, props: { transport: core, workspace } });
    await settle();
    const field = target.querySelector("textarea");
    const layer = target.querySelector<HTMLElement>("[data-testid=context-pills]");
    if (!field || !layer) throw new Error("no field");
    field.style.backgroundColor = "rgb(22, 21, 20)";
    look.setAppearance(look.scheme === "light" ? "dark" : "light");
    flushSync();
    vi.advanceTimersByTime(FADE_MS + 60);
    expect(layer.style.backgroundColor).toBe("rgb(22, 21, 20)");
  } finally {
    look.setAppearance("system");
    flushSync();
    stopLook();
    vi.useRealTimers();
  }
});

it("signs a signed-out Claude in from the box with one press, and the box takes tasks once it is ready", async () => {
  const core = new FakeAgentCore();
  core.setup = { ...core.setup, state: { state: "signed_out" } };
  core.accounts = core.accounts.map((a) => ({ ...a, setup: { ...core.setup } }));
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const opened: [string, OpenIn | undefined][] = [];
  const stop = handleOpenTerminalIn((cwd, more) => void opened.push([cwd, more]));
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await claudeAccounts(core).load("p1");
  await settle();
  const note = () => target.querySelector(".note");
  expect(note()?.textContent).toContain("Claude is signed out.");
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  try {
    [...(note()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Sign in")?.click();
    flushSync();
    expect(opened).toEqual([["", { run: "claude auth login" }]]);
    core.setup = { ...core.setup, state: { state: "ready" } };
    core.accounts = core.accounts.map((a) => ({ ...a, setup: { ...core.setup } }));
    await vi.advanceTimersByTimeAsync(CHECK_MS);
    flushSync();
    expect(note()?.textContent ?? "").not.toContain("signed out");
  } finally {
    stop();
    claudeSignIn(core).stop();
    vi.useRealTimers();
  }
});

/** A core with Gemini, which Ovra's rules do not hold, and the project's rules `rules`; the box on In my folder. */
async function geminiInFolder(rules: { tool: string; action: string }[]): Promise<void> {
  const core = new FakeAgentCore();
  const call = core.call.bind(core);
  core.call = (async (request: { method: string; params?: { policy?: { rules: typeof rules } } }) => {
    if (request.method === "policy.get") return { type: "policy.policy", data: { rules: [...rules] } };
    if (request.method === "policy.set") {
      rules.splice(0, rules.length, ...(request.params?.policy?.rules ?? []));
      return { type: "policy.policy", data: { rules: [...rules] } };
    }
    return call(request as never);
  }) as typeof core.call;
  const [claude] = core.providers;
  if (!claude) throw new Error("no Claude");
  core.providers = [
    claude,
    {
      id: "gemini",
      name: "Gemini",
      capabilities: { ...claude.capabilities, enforced_policy: false, folder_when_allowed: true },
    },
  ];
  core.setups = { gemini: { ...core.setup, state: { state: "ready" } } };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  chip(/^Agent:/)?.click();
  await settle();
  [...target.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]')]
    .find((b) => b.textContent?.includes("Gemini"))
    ?.click();
  await settle();
  chip(/^How it runs/)?.click();
  await settle();
  [...target.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]')]
    .find((b) => b.textContent?.includes("In my folder"))
    ?.click();
  await settle();
}

const allowButton = () =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Allow in this project");

it("lets an agent Ovra's rules do not hold into the folder only once the project allows it", async () => {
  const rules: { tool: string; action: string }[] = [];
  await geminiInFolder(rules);
  expect(target.textContent).toContain("In your folder Gemini follows only its own asking, not Ovra's rules.");
  expect(target.querySelector<HTMLButtonElement>('button[aria-label="Start"]')?.disabled).toBe(true);
  allowButton()?.click();
  await settle();
  expect(rules).toEqual([{ tool: "AgentsInFolder", action: "auto" }]);
  expect(target.textContent).not.toContain("follows only its own asking");
});

it("says the project's deny rule keeps such an agent out, with nothing to press", async () => {
  await geminiInFolder([
    { tool: "AgentsInFolder", action: "auto" },
    { tool: "AgentsInFolder", action: "deny" },
  ]);
  expect(target.textContent).toContain("The project's policy keeps Gemini out of your folder.");
  expect(allowButton()).toBeUndefined();
  expect(target.querySelector<HTMLButtonElement>('button[aria-label="Start"]')?.disabled).toBe(true);
});

it("keeps what is typed for later with the clock button or Alt+Enter instead of starting it", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  // Nothing typed, nothing to keep (a draft of an earlier test may be there).
  field.value = "";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(target.querySelector('[aria-label="Later"]')).toBeNull();
  field.value = "Add tests\nfor the share sheet";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  target.querySelector<HTMLButtonElement>('[aria-label="Later"]')?.click();
  await settle();
  expect(core.sent("coordinator.later_add")[0]?.params).toEqual({
    project: "p1",
    title: "Add tests",
    note: "for the share sheet",
  });
  expect(field.value).toBe("");
  field.value = "Dark mode";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", altKey: true, bubbles: true }));
  await settle();
  expect(core.sent("coordinator.later_add")[1]?.params).toEqual({ project: "p1", title: "Dark mode" });
  expect(core.sent("coordinator.send")).toEqual([]);
  expect(core.later.get("p1")?.map((i) => i.title)).toEqual(["Add tests", "Dark mode"]);
});
