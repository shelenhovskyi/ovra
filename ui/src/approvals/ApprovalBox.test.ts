import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import BoxHost from "./BoxHost.svelte";
import { ARM_MS } from "./queue.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  vi.useFakeTimers();
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  vi.useRealTimers();
});

async function settle(ms = 0) {
  flushSync();
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

const key = (on: Element, code: string, init: KeyboardEventInit = {}) =>
  on.dispatchEvent(
    new KeyboardEvent("keydown", { code, key: code, bubbles: true, cancelable: true, ctrlKey: true, ...init }),
  );

it("answers only when meant: armed, from its own buttons or keys while it has focus, once", async () => {
  const core = new FakeAgentCore();
  const answers: [string, string | undefined][] = [];
  app = mount(BoxHost, {
    target,
    props: {
      transport: core,
      onanswer: (decision, asked) => answers.push([decision, asked.kind === "tool" ? asked.request.id : undefined]),
    },
  });
  await settle();
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  core.ask({ id: "q2", session: "s1", project: "p1", tool: "Bash", input: { command: "rm -rf build" }, title: null });
  await settle();
  const [first, second] = [...target.querySelectorAll<HTMLElement>("[data-testid=approval-box]")];
  const allow = () => first?.querySelector<HTMLButtonElement>("button.primary");

  // Too soon after it appeared: a click meant for something else.
  allow()?.click();
  await settle();
  expect(core.sent("permissions.answer")).toEqual([]);
  await settle(ARM_MS);

  // The keys do nothing from a text field, nor from outside the box.
  const field = target.querySelector<HTMLInputElement>("[data-testid=field]");
  field?.focus();
  key(field as Element, "Enter");
  key(document.body, "Enter");
  await settle();
  expect(core.sent("permissions.answer")).toEqual([]);

  // Inside the box they answer it, and only it.
  second?.focus();
  key(second as Element, "Backspace");
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([{ id: "q2", decision: "deny" }]);
  expect(second?.querySelector("[role=status]")).toBeNull();
  // The answer comes back with the request as it was asked, for places that are gone by then.
  expect(answers).toEqual([["deny", "q2"]]);

  allow()?.click();
  allow()?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params.id)).toEqual(["q2", "q1"]);
  // No line after Allow once (owner): the box keeps the focus; no button is left where Allow was.
  expect(first?.querySelector("[role=status]")).toBeNull();
  expect(document.activeElement).toBe(first);
  expect(first?.querySelectorAll(".acts button")).toHaveLength(0);
  expect(first?.textContent).toContain("Wanted to run a command");
});

it("saves a rule only from a deliberate press, and says the truth about Undo", async () => {
  const core = new FakeAgentCore();
  const exact = { tool: "Bash", match: "cargo test -p core", action: "auto" as const, exact: true as const };
  const prefix = { tool: "Bash", match: "cargo test", action: "auto" as const };
  let rules: (typeof exact | typeof prefix)[] = [];
  let readFails = false;
  const call = core.call.bind(core);
  core.call = (async (request: Parameters<typeof call>[0]) => {
    if (request.method === "policy.get") {
      if (readFails) throw new Error("connection lost");
      return { type: "policy.policy", data: { rules } };
    }
    if (request.method === "policy.set") {
      rules = request.params.policy.rules as typeof rules;
      return { type: "policy.policy", data: { rules } };
    }
    return call(request);
  }) as typeof core.call;
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  const ask = (id: string) =>
    core.ask({
      id,
      session: "s1",
      project: "p1",
      tool: "Bash",
      input: { command: `cargo test -p core ${id}` },
      title: null,
      always: exact,
      always_prefix: prefix,
    });
  ask("q1");
  ask("q2");
  await settle(ARM_MS);
  const [first, second] = [...target.querySelectorAll<HTMLElement>("[data-testid=approval-box]")];
  const status = (box: HTMLElement | undefined) => box?.querySelector("[role=status]")?.textContent;
  const slot = (box: HTMLElement | undefined) => box?.querySelector(".slot")?.textContent?.trim();
  // The button keeps its two words; what it covers is the line over the buttons, which wraps.
  expect(first?.querySelector("[data-testid=approval-always]")?.textContent).toBe("Always allow");
  expect(slot(first)).toMatch(/^Always allow covers exactly this command in demo\./);
  // Tab reaches Deny and Allow once before the widest answer.
  const order = [...(first?.querySelectorAll<HTMLButtonElement>(".acts button") ?? [])].map((b) =>
    b.textContent?.trim(),
  );
  expect(order.slice(0, 3)).toEqual(["Deny", expect.stringMatching(/^Allow/), "Always allow"]);

  // A held Enter on the menu button repeats onto the menu's first item: nothing is saved.
  first?.querySelector<HTMLButtonElement>("[data-testid=approval-always-more]")?.click();
  await settle();
  const item = first?.querySelector<HTMLButtonElement>("[role=menuitem]");
  const repeat = new KeyboardEvent("keydown", {
    key: "Enter",
    code: "Enter",
    repeat: true,
    bubbles: true,
    cancelable: true,
  });
  item?.dispatchEvent(repeat);
  expect(repeat.defaultPrevented).toBe(true);
  first?.querySelector<HTMLButtonElement>("[data-testid=approval-always-prefix]")?.click();
  await settle();
  expect(status(first)).toContain("Allowed and saved as a prefix rule");

  // The exact rule is sent without the prefix flag.
  second?.querySelector<HTMLButtonElement>("[data-testid=approval-always]")?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([
    { id: "q1", decision: "allow", always: true, prefix: true },
    { id: "q2", decision: "allow", always: true },
  ]);

  // Undo: a failed read, then a rule that is not there, then the real removal.
  rules = [{ ...prefix, from_approval: true, added_ms: 1 } as typeof prefix];
  readFails = true;
  first?.querySelector<HTMLButtonElement>("[data-testid=approval-undo-rule]")?.click();
  await settle();
  expect(slot(first)).toBe("Could not remove the rule: connection lost");
  readFails = false;
  second?.querySelector<HTMLButtonElement>("[data-testid=approval-undo-rule]")?.click();
  await settle();
  expect(slot(second)).toBe("No saved rule to remove: it is not in this project's rules.");
  first?.querySelector<HTMLButtonElement>("[data-testid=approval-undo-rule]")?.click();
  await settle();
  expect(rules).toEqual([]);
  expect(status(first)).toBe("Allowed once. The rule is removed: next time it asks again.");
});

it("says what a saved rule reaches beside Always allow, has no access chip of its own, and Deny and explain sends the reason", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Fix the chart", { state: "waiting_for_approval" });
  Object.assign(info, { sandbox: null, sandbox_reported: true });
  await agentSessions(core).show("p1");
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "rm -rf build" },
    title: null,
    always: { tool: "Bash", match: "rm -rf build", action: "auto", exact: true },
  });
  await settle(ARM_MS);
  const box = target.querySelector<HTMLElement>("[data-testid=approval-box]");

  // The task's header has the access chip: the card does not repeat it.
  expect(box?.querySelector("[data-testid=change-access]")).toBeNull();
  // No sandbox holds the agent: the card's reserved line says what Always allow would save, in sight.
  expect(box?.querySelector(".slot")?.textContent?.trim()).toBe(
    "Always allow covers exactly this command in demo. No sandbox. With Always allow, this runs as you without asking.",
  );
  // Always allow takes the left of the buttons' row: the risk goes on its own line just above them.
  expect(box?.querySelector(".acts > .slot")).toBeNull();
  expect(box?.querySelector(".slot + .acts [data-testid=approval-always]")).not.toBeNull();

  const explain = () => box?.querySelector<HTMLButtonElement>("[data-testid=approval-explain]")?.click();
  explain();
  await settle();
  const field = box?.querySelector<HTMLInputElement>("input.note");
  expect(document.activeElement).toBe(field);
  key(field as Element, "Escape", { ctrlKey: false });
  await settle();
  expect(box?.querySelector("input.note")).toBeNull();
  expect(document.activeElement).toBe(box);

  explain();
  await settle();
  const again = box?.querySelector<HTMLInputElement>("input.note") as HTMLInputElement;
  again.value = "Keep the build folder";
  again.dispatchEvent(new Event("input", { bubbles: true }));
  key(again, "Enter", { ctrlKey: false });
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([
    { id: "q1", decision: "deny", message: "Keep the build folder" },
  ]);
  expect(box?.querySelector("[role=status]")).toBeNull();
});

it("where saved answers are off, Always allow first shows the risk, and only a second, separate press turns them on", async () => {
  const core = new FakeAgentCore();
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  const always = { tool: "Bash", match: "cargo test -p core", action: "auto" as const, exact: true as const };
  const prefix = { tool: "Bash", match: "cargo test", action: "auto" as const };
  for (const id of ["q1", "q2"])
    core.ask({
      id,
      session: "s1",
      project: "p1",
      tool: "Bash",
      input: { command: `cargo test -p core ${id}` },
      title: null,
      always,
      always_prefix: prefix,
      always_needs_saved_answers: true,
    });
  await settle(ARM_MS);
  const [first, second] = [...target.querySelectorAll<HTMLElement>("[data-testid=approval-box]")];
  const press = (box: HTMLElement | undefined, id: string) =>
    box?.querySelector<HTMLButtonElement>(`[data-testid=${id}]`)?.click();
  const turnOn = () => first?.querySelector<HTMLButtonElement>("[data-testid=approval-saved-answers]");

  press(first, "approval-always");
  await settle();
  expect(first?.querySelector(".slot")?.textContent?.trim()).toBe(
    "This computer has no sandbox. This turns on saved answers in demo: this answer and the project's other saved rules then run without asking, in every task. Ovra cannot limit what they do.",
  );
  // Read whole, wrapping, never cut; the buttons wrap rather than run past the box.
  expect(first?.querySelector(".slot")?.classList.contains("wrap")).toBe(true);
  expect(first?.querySelector(".slot .cut, .slot [data-cut]")).toBeNull();
  expect(first?.querySelector(".acts")?.classList.contains("wrap")).toBe(true);
  expect(document.activeElement).toBe(turnOn());
  // A screen reader hears the risk with the button that takes it.
  const risk = document.getElementById(turnOn()?.getAttribute("aria-describedby") ?? "");
  expect(risk).toBe(first?.querySelector(".slot"));
  // Cancel, then press again: the first press's timer does not arm the new button early.
  press(first, "approval-saved-answers-cancel");
  await settle(ARM_MS - 100);
  press(first, "approval-always");
  await settle(150);
  turnOn()?.click();
  // A held Enter repeats onto it: nothing.
  const repeat = new KeyboardEvent("keydown", { code: "Enter", repeat: true, bubbles: true, cancelable: true });
  turnOn()?.dispatchEvent(repeat);
  expect(repeat.defaultPrevented).toBe(true);
  // Escape goes back to the plain buttons.
  key(turnOn() as Element, "Escape", { ctrlKey: false });
  await settle();
  expect(turnOn()).toBeNull();
  expect(core.sent("permissions.answer")).toEqual([]);

  // The prefix rule is named on the button, and sent with it.
  press(first, "approval-always-more");
  await settle();
  press(first, "approval-always-prefix");
  await settle(ARM_MS);
  expect(turnOn()?.textContent).toBe('Turn on saved answers in demo and allow the prefix rule "cargo test"');
  turnOn()?.click();
  await settle();

  // Allow once by key while the opt-in shows: saved answers stay off.
  press(second, "approval-always");
  await settle(ARM_MS);
  key(second as Element, "Enter");
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([
    { id: "q1", decision: "allow", always: true, prefix: true, saved_answers: true },
    { id: "q2", decision: "allow" },
  ]);
  expect(first?.querySelector("[role=status]")?.textContent).toContain("Saved answers are on");
});

it("says when a long request is cut, and shows the rest in place", async () => {
  const core = new FakeAgentCore();
  // jsdom lays nothing out: a text taller than its box, as a browser measures it.
  const tall = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(148);
  const high = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(104);
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "curl a\nb\nc\nd\n; rm -rf ~" },
    title: null,
  });
  await settle();
  const more = target.querySelector<HTMLButtonElement>("[data-testid=approval-whole]");
  expect(more?.textContent).toBe("Show all");
  expect(target.querySelector("pre.code")?.classList.contains("cut")).toBe(true);
  // It reads from the start of the command, never left scrolled to its end.
  expect(target.querySelector("pre.code")?.scrollTop).toBe(0);
  more?.click();
  await settle();
  expect(more?.getAttribute("aria-expanded")).toBe("true");
  expect(target.querySelector("pre.code")?.classList.contains("whole")).toBe(true);
  // Scrolled to its end instead, nothing is faded.
  more?.click();
  await settle();
  const pre = target.querySelector<HTMLElement>("pre.code");
  const top = vi.spyOn(HTMLElement.prototype, "scrollTop", "get").mockReturnValue(44);
  pre?.dispatchEvent(new Event("scroll"));
  flushSync();
  expect(pre?.classList.contains("cut")).toBe(false);
  top.mockRestore();
  tall.mockRestore();
  high.mockRestore();
  core.ask({ id: "q2", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  await settle();
  // A short one says nothing more.
  expect(
    target.querySelectorAll("[data-testid=approval-box]")[1]?.querySelector("[data-testid=approval-whole]"),
  ).toBeNull();
});

it("the open task's request takes its keys from the page, but not from a field, another request, a menu, a dialog or a held key", async () => {
  const core = new FakeAgentCore();
  app = mount(BoxHost, { target, props: { transport: core, page: true } });
  await settle();
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  core.ask({ id: "q2", session: "s1", project: "p1", tool: "Bash", input: { command: "rm -rf build" }, title: null });
  await settle();
  const [, other] = [...target.querySelectorAll<HTMLElement>("[data-testid=approval-box]")];
  const $ = (id: string) => target.querySelector(`[data-testid=${id}]`) as Element;
  const answered = () => core.sent("permissions.answer").map((c) => c.params);

  // Not before it is armed.
  key($("elsewhere"), "Enter");
  await settle();
  expect(answered()).toEqual([]);
  await settle(ARM_MS);

  // A field, a menu, a second request's box, an open dialog and a held key keep their own keys.
  key($("field"), "Enter");
  key($("menu"), "Enter");
  key($("elsewhere"), "Enter", { repeat: true });
  const dialog = document.createElement("div");
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-modal", "true");
  document.body.append(dialog);
  key($("elsewhere"), "Enter");
  dialog.remove();
  await settle();
  expect(answered()).toEqual([]);

  // Inside another request's box they answer that one only.
  key(other as Element, "Backspace");
  await settle();
  expect(answered()).toEqual([{ id: "q2", decision: "deny" }]);
  // From anywhere else on the page they answer the open task's request.
  key($("elsewhere"), "Enter");
  await settle();
  expect(answered()).toEqual([
    { id: "q2", decision: "deny" },
    { id: "q1", decision: "allow" },
  ]);
});

it("says why Full access asks before why Always allow is not offered", async () => {
  const core = new FakeAgentCore();
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  const ask = { session: "s1", project: "p1", tool: "Bash", title: null, always_refused: "interpreter" as const };
  core.ask({ ...ask, id: "q1", input: { command: "python3 - <<'E'" } });
  core.ask({
    ...ask,
    id: "q2",
    input: { command: "cd .. && python3 x.py" },
    reason: { text: "Full access still asks when a command leaves the task's folder first." },
  });
  await settle();
  const [plain, full] = [...target.querySelectorAll<HTMLElement>("[data-testid=approval-box]")];
  expect(plain?.textContent).toContain("Always allow is not offered for commands that run a script or an interpreter.");
  expect(full?.textContent).toContain(
    "Why it asks: Full access still asks when a command leaves the task's folder first.",
  );
  expect(full?.textContent).not.toContain("Always allow is not offered");
  // Without Always allow the reason sits in the buttons' row, beside Deny and Allow: no line of its own.
  expect(plain?.querySelector(".acts > [data-testid=approval-slot]")).not.toBeNull();
  expect(plain?.querySelectorAll("[data-testid=approval-slot]")).toHaveLength(1);
});

it("says a task for another project in plain words, and folds its brief word for word", async () => {
  const core = new FakeAgentCore();
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  const input = {
    project: "aidd-desk",
    root: "/w/aidd-desk",
    from: "ai-dev",
    prompt: "## Why\nManagers look **ids** up by hand.\n\n[x]: <hidden-in-markdown>",
    summary: "Adds hover cards for ids in chat answers, so managers stop looking them up.",
  };
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "StartTask", input, title: null });
  await settle();
  const box = target.querySelector<HTMLElement>("[data-testid=approval-box]");
  expect(box?.querySelector(".head")?.textContent).toBe("Wants to start a task in aidd-desk");
  expect(box?.querySelector("[data-testid=approval-plain]")?.textContent).toBe(input.summary);
  // No mono block: the brief waits folded.
  expect(box?.querySelector("pre.code")).toBeNull();
  expect(box?.querySelector("[data-testid=approval-brief-text]")).toBeNull();
  const show = box?.querySelector<HTMLButtonElement>("[data-testid=approval-brief]");
  show?.click();
  await settle();
  const brief = box?.querySelector("[data-testid=approval-brief-text]");
  // Nothing the new agent reads is hidden by rendering: a reference line stays.
  expect(brief?.textContent).toBe(input.prompt);
  expect(show?.textContent).toBe("Hide brief");
});

it("leaves no Show all from a cut command when the same box turns to a task for another project", async () => {
  const core = new FakeAgentCore();
  // jsdom lays nothing out: a command taller than its box, as a browser measures it.
  const tall = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(148);
  const high = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(104);
  app = mount(BoxHost, { target, props: { transport: core, one: true } });
  await settle();
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "curl a\nb\nc\nd" },
    title: null,
  });
  await settle();
  expect(target.querySelector("[data-testid=approval-whole]")).not.toBeNull();
  const input = { project: "docs", prompt: "Add a row.", summary: "Adds a row." };
  core.ask({ id: "q2", session: "s1", project: "p1", tool: "StartTask", input, title: null });
  await settle();
  expect(target.querySelectorAll("[data-testid=approval-box]")).toHaveLength(1);
  expect(target.querySelector("[data-testid=approval-whole]")).toBeNull();
  expect(target.querySelector("[data-testid=approval-brief]")).not.toBeNull();
  tall.mockRestore();
  high.mockRestore();
});
