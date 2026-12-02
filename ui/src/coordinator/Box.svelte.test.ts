import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentPrefs } from "../agents/prefs.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  agentPrefs.planFirst = false;
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

const chips = () => [...target.querySelectorAll<HTMLButtonElement>(".chips button")];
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
  expect(chips().map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual(["How it runs: Coordinator"]);

  chip(/^How it runs/)?.click();
  await settle();
  const answers = [...target.querySelectorAll('[role="menuitemradio"]')];
  // One list with one check: the ways exclude each other, so they are not switches.
  expect(answers.map((a) => a.firstElementChild?.nextElementSibling?.firstChild?.textContent)).toEqual([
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
