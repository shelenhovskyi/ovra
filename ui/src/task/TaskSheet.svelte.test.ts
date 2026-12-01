import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { listCommands } from "../keys/commands";
import { closeContextMenu, contextMenu, type MenuItem } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const width = window.innerWidth;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
  Object.defineProperty(window, "innerWidth", { value: width, configurable: true });
});

async function settle() {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

it("puts the task's state, Next and More in the header, its steps in the rail and the composer in the footer; More renames it", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "working" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix the export", from: "person" },
    {
      kind: "tool_use",
      id: "t1",
      name: "TodoWrite",
      input: {
        todos: [
          { content: "Read the export code", status: "completed" },
          { content: "Fix the button", status: "in_progress" },
        ],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openSheet({ kind: "task", session: "s1", tab: "review" });
  Object.defineProperty(window, "innerWidth", { value: 1500, configurable: true });
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1", sheet: true } });
  await settle();

  expect(document.querySelector("[data-testid=sheet] h2")?.textContent?.trim()).toBe("Fix the export");
  expect(document.querySelector("[data-testid=task-state]")?.textContent).toContain("Working");
  expect(document.querySelector("[data-testid=needs-next], [data-testid=needs-next-done]")).not.toBeNull();
  // Nothing to review yet: the sheet falls back to the conversation, its only tab.
  const tabs = [...document.querySelectorAll("[role=tab]")].map((t) => [
    t.textContent,
    t.getAttribute("aria-selected"),
  ]);
  expect(tabs).toEqual([["Conversation", "true"]]);
  const steps = [...document.querySelectorAll("[data-testid=task-rail] li")].map((li) => [
    li.classList.contains("current") ? "current" : li.classList.contains("done") ? "done" : "todo",
    li.textContent?.trim(),
  ]);
  expect(steps).toEqual([
    ["done", "Read the export code (done)"],
    ["current", "Fix the button (current step)"],
  ]);
  expect(document.querySelector("[data-testid=task-live]")).not.toBeNull();
  expect(document.querySelector("#task-message")).not.toBeNull();

  document.querySelector<HTMLButtonElement>("[aria-label=More]")?.click();
  const rename = contextMenu.open?.entries.find((e): e is MenuItem => e !== "separator" && e.label === "Rename…");
  closeContextMenu(false);
  await rename?.run();
  flushSync();
  const field = document.querySelector<HTMLInputElement>("#task-rename-field");
  expect(field?.value).toBe("Fix the export");
  if (field) {
    field.value = "Fix the CSV export";
    field.dispatchEvent(new Event("input"));
  }
  document.querySelector<HTMLFormElement>("[data-testid=task-rename]")?.requestSubmit();
  await settle();
  expect(core.sent("agents.rename").map((c) => c.params.title)).toEqual(["Fix the CSV export"]);
  expect(document.querySelector("[data-testid=sheet] h2")?.textContent?.trim()).toBe("Fix the CSV export");

  // The palette's commands act on the open task.
  const command = (id: string) => listCommands().find((c) => c.id === id);
  await command("agents.interrupt")?.run();
  await settle();
  await command("agents.stop")?.run();
  await settle();
  expect([core.sent("agents.interrupt").length, core.sent("agents.stop").length]).toEqual([1, 1]);
});
