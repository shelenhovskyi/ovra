import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { Project, SessionInfo } from "../lib/protocol";
import type { OvraLink } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { taskLink } from "./links";
import { outsidePrefs } from "./prefs.svelte";
import TestHost from "./TestHost.svelte";

HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  outsidePrefs.icon = false;
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

const other: Project = { id: "p2", name: "app", root: "/code/app", last_opened_ms: null, trusted: false };

/** The desktop app's window over the fake core, with p2's task s7, and a way to click a link. */
async function inApp() {
  const core = new FakeAgentCore();
  core.projects.push(other);
  core.sessions.push({
    id: "s7",
    project: "p2",
    agent: "claude",
    mode: "isolated",
    status: { state: "idle" },
    title: "Fix the login",
    usage: { input_tokens: 0, output_tokens: 0 },
    resumable: false,
    billing: null,
    sandbox: null,
    sandbox_reported: true,
    account: null,
  } as SessionInfo);
  let click: ((link: OvraLink) => void) | undefined;
  Object.assign(core, {
    onOpenLink: (listener: (link: OvraLink) => void) => {
      click = listener;
      return () => (click = undefined);
    },
  });
  const workspace = new Workspace();
  workspace.project = { ...core.projects[0], last_opened_ms: null } as Project;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  flushSync();
  return { core, workspace, click: (link: OvraLink) => click?.(link) };
}

const dialog = () => target.querySelector<HTMLDialogElement>("[data-testid=link-dialog]");
const button = (name: string) =>
  [...(dialog()?.querySelectorAll("button") ?? [])].find((b) => b.textContent?.trim() === name);

it("opens a linked task in its own project, and only shows it", async () => {
  const { core, workspace, click } = await inApp();
  click({ kind: "task", id: "s7" });
  await vi.waitFor(() => expect(workspace.selected).toBe("s7"));
  expect(workspace.project?.id).toBe("p2");
  expect(dialog()).toBeNull();
  // Nothing was started, sent or answered.
  for (const method of ["agents.start", "agents.send", "permissions.answer", "board.answer", "projects.clone"] as const)
    expect(core.sent(method)).toEqual([]);
});

it("opens a linked project, and says when a task or project is not here", async () => {
  const { workspace, click } = await inApp();
  click({ kind: "project", id: "p2" });
  await vi.waitFor(() => expect(workspace.project?.id).toBe("p2"));
  click({ kind: "task", id: "s99" });
  await vi.waitFor(() => expect(dialog()?.textContent).toContain("This task is not on this computer"));
  button("OK")?.click();
  flushSync();
  expect(dialog()).toBeNull();
  click({ kind: "project", id: "p9" });
  await vi.waitFor(() => expect(dialog()?.textContent).toContain("This project is not on this computer"));
  expect(workspace.project?.id).toBe("p2");
});

it("fills the clone form from a clone link and clones only on the person's press", async () => {
  const { core, click } = await inApp();
  const cloned: unknown[] = [];
  const call = core.call.bind(core);
  core.call = (async (request) => {
    if (request.method === "projects.folders")
      return { type: "projects.folders", data: { path: "/home/me", parent: null, folders: [], truncated: false } };
    if (request.method === "projects.clone") {
      cloned.push(request.params);
      throw new Error("offline");
    }
    return call(request);
  }) as typeof core.call;
  click({ kind: "clone", url: "https://github.com/owner/repo" });
  await vi.waitFor(() => expect(button("Clone")?.disabled).toBe(false));
  expect(dialog()?.querySelector("[data-testid=link-clone-url]")?.textContent).toBe("https://github.com/owner/repo");
  // Focus starts on Cancel: an Enter typed for something else clones nothing.
  expect(document.activeElement).toBe(button("Cancel"));
  // A later link does not take the form's place.
  const listed = core.sent("projects.list").length;
  click({ kind: "task", id: "s99" });
  await vi.waitFor(() => expect(core.sent("projects.list").length).toBeGreaterThan(listed));
  await Promise.resolve();
  flushSync();
  expect(dialog()?.querySelector("[data-testid=link-clone-url]")).not.toBeNull();
  expect(cloned).toEqual([]);
  button("Clone")?.click();
  await vi.waitFor(() =>
    expect(cloned).toEqual([{ url: "https://github.com/owner/repo", parent: "/home/me", name: "repo" }]),
  );
  await vi.waitFor(() => expect(dialog()?.querySelector("[role=alert]")?.textContent).toBe("offline"));
  button("Cancel")?.click();
  flushSync();
  expect(dialog()).toBeNull();
});

it("makes a task's link", () => {
  expect(taskLink("s7")).toBe("ovra://task/s7");
});
