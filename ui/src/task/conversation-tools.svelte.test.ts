// Find in a task's conversation (Mod+F) and its More menu's Markdown: the
// task page as the centre shows it, with a fake core.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeCall } from "../approvals/claude-calls";
import TestHost from "../centre/TestHost.svelte";
import type { AgentMessage } from "../lib/protocol";
import { closeContextMenu, contextMenu, type MenuItem } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  closeContextMenu();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

async function settle() {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

const use = (id: string, name: string, input: Record<string, unknown>): AgentMessage => ({
  kind: "tool_use",
  id,
  name,
  input,
  call: claudeCall(name, input),
});

async function open(): Promise<FakeAgentCore> {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the export", { state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix the export", from: "person" },
    use("x1", "Bash", { command: "npm test" }),
    { kind: "tool_result", tool_use_id: "x1", output: "export.test.ts failed", is_error: false },
    use("x2", "Bash", { command: "npm run build" }),
    { kind: "tool_result", tool_use_id: "x2", output: "built", is_error: false },
    { kind: "assistant_text", text: "The export works now." },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  workspace.openTask("s1");
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  return core;
}

function more(label: string): void {
  document.querySelector<HTMLButtonElement>("[aria-label=More]")?.click();
  flushSync();
  const item = contextMenu.open?.entries.find((e): e is MenuItem => !!e && e !== "separator" && e.label === label);
  expect(item, label).toBeDefined();
  closeContextMenu();
  void item?.run();
}

it("finds words in the conversation with Mod+F, opens the fold that holds a match, and closes on Escape", async () => {
  await open();
  const reply = document.querySelector<HTMLElement>("#task-message");
  reply?.focus();
  reply?.dispatchEvent(new KeyboardEvent("keydown", { key: "f", code: "KeyF", ctrlKey: true, bubbles: true }));
  await settle();
  const field = document.querySelector<HTMLInputElement>("[data-testid=conversation-find] input");
  expect(document.activeElement).toBe(field);
  if (!field) return;
  field.value = "export";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  const count = () => document.querySelector("[data-testid=conversation-find-count]")?.textContent;
  // The person's message, the command's output inside the fold, the answer.
  expect(count()).toBe("1 of 3");
  const burst = document.querySelector<HTMLDetailsElement>("[data-testid=burst]");
  expect(burst?.open).toBe(false);
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  flushSync();
  expect(count()).toBe("2 of 3");
  expect(burst?.open).toBe(true);
  expect(burst?.querySelector<HTMLDetailsElement>("details.step:has(pre)")?.open).toBe(true);
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  flushSync();
  expect(document.querySelector("[data-testid=conversation-find]")).toBeNull();
  expect(document.activeElement).toBe(reply);
});

it("copies the conversation as Markdown and saves it in the project", async () => {
  const core = await open();
  const writeText = vi.fn(async () => {});
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  more("Copy as Markdown");
  await settle();
  expect(writeText).toHaveBeenCalledOnce();
  const copied = String(writeText.mock.calls[0]?.[0 as never]);
  expect(copied).toMatch(/^# Fix the export\n\n_Task with Claude, saved from Ovra /);
  expect(copied).toContain(
    "**You**\n\nFix the export\n\n_Ran 2 commands_\n\n```console\n$ npm test\n$ npm run build\n```\n\n**Claude**\n\nThe export works now.\n",
  );
  expect(document.querySelector("[data-testid=task-more-done]")?.textContent).toBe("Copied as Markdown");

  more("Save as Markdown…");
  await settle();
  const field = document.querySelector<HTMLInputElement>("#save-markdown-path");
  expect(field?.value).toBe("fix-the-export.md");
  document.querySelector<HTMLFormElement>("[data-testid=save-markdown]")?.requestSubmit();
  await settle();
  expect(core.files.get("fix-the-export.md")).toContain("The export works now.");
  expect(document.querySelector("[data-testid=save-markdown]")).toBeNull();
  expect(document.querySelector("[data-testid=task-more-done]")?.textContent).toBe("Saved as fix-the-export.md");
});

it("asks before Save as Markdown replaces a file of the same name, and asks again for a new name", async () => {
  const core = await open();
  const call = core.call.bind(core);
  // The project holds fix-the-export.md already.
  core.call = (async (request: Parameters<typeof call>[0]) =>
    request.method === "fs.list_dir"
      ? { type: "fs.dir", data: { path: "", entries: [{ name: "fix-the-export.md", kind: "file", git: null }] } }
      : call(request)) as typeof core.call;
  more("Save as Markdown…");
  await settle();
  const form = () => document.querySelector<HTMLFormElement>("[data-testid=save-markdown]");
  const submit = () => form()?.querySelector<HTMLButtonElement>("button[type=submit]");
  form()?.requestSubmit();
  await settle();
  expect(form()?.textContent).toContain("fix-the-export.md exists. Replace it?");
  expect(submit()?.textContent).toBe("Replace");
  expect(core.files.has("fix-the-export.md")).toBe(false);
  // Another name asks anew.
  const field = document.querySelector<HTMLInputElement>("#save-markdown-path");
  if (field) {
    field.value = "notes.md";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.value = "fix-the-export.md";
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
  flushSync();
  expect(submit()?.textContent).toBe("Save");
  form()?.requestSubmit();
  await settle();
  form()?.requestSubmit();
  await settle();
  expect(core.files.get("fix-the-export.md")).toContain("The export works now.");
});
