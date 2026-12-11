import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { change, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;

/**
 * Rows that open in place onto nothing: a card with only its title, which
 * tells the person something waits but gives nothing to press (owner,
 * 2026-12-11, a failed check). Checked after every test here, for every kind.
 */
function deadRows(): string[] {
  return [...document.querySelectorAll<HTMLElement>('[data-testid="coordinator-wait"]')]
    .filter((r) => r.querySelector('[aria-expanded="true"]') && !r.querySelector(".inline button"))
    .map((r) => r.textContent?.replace(/\s+/g, " ").trim() ?? "");
}

afterEach(() => {
  if (app) expect(deadRows(), "a row opened onto nothing to press").toEqual([]);
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
  vi.useRealTimers();
});

async function settle(ms = 0) {
  flushSync();
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

const rows = () =>
  [...document.querySelectorAll<HTMLElement>('[data-testid="coordinator-wait"]')].map((r) =>
    r.textContent?.replace(/\s+/g, " ").trim(),
  );
const row = (title: string) =>
  [...document.querySelectorAll<HTMLElement>('[data-testid="coordinator-wait"]')].find((r) =>
    r.textContent?.includes(title),
  );
const button = (within: Element | undefined, start: string) =>
  [...(within?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) =>
    b.textContent?.trim().startsWith(start),
  );

it("answers an approval and keeps changes in the Coordinator's rows, with the task page's own boxes", async () => {
  const core = new FakeAgentCore();
  const ask = core.addSession("p1", "Upgrade sqlx", { state: "waiting_for_approval" });
  ask.mode = "isolated";
  const done = core.addSession("p1", "Add slugify", { state: "idle" });
  const failed = core.addSession("p1", "Broken build", { state: "failed", message: "exit 1" });
  core.ask({ id: "q1", session: ask.id, project: "p1", tool: "Bash", input: { command: "cargo test" }, title: null });
  core.reviews = [review("r1", { session: done.id, files: [change("src/text.js")] })];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await approvalQueue(core).load();
  await reviewInbox(core).show("p1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace } });
  await settle();

  // Each in the conversation, open at once: what is asked, with Allow and Deny, not only a link.
  expect(rows()).toHaveLength(3);
  expect(rows()[0]).toMatch(/^Upgrade sqlx Wants approval/);
  expect(button(row("Upgrade sqlx"), "Deny")).toBeDefined();

  // It says where it runs; Allow once answers it there.
  await settle(ARM_MS);
  expect(row("Upgrade sqlx")?.querySelector('[data-testid="approval-runs"]')?.textContent).toBe("in its copy of demo");
  button(row("Upgrade sqlx"), "Allow")?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params.decision)).toEqual(["allow"]);
  // Its line stays in the conversation, where it was answered; Allow once says nothing more (owner).
  expect(row("Upgrade sqlx")?.textContent?.trim()).toBe("Upgrade sqlx");
  expect(rows()).toHaveLength(3);
  // The focus goes on in the Coordinator's box, never to the page.
  expect(document.activeElement?.id).toBe("coordinator-dock");
  expect(workspace.selected).toBe("coordinator");

  // A row without an answer here opens its task; what was answered here goes with the page.
  button(row("Broken build"), "Broken build")?.click();
  await settle();
  expect(workspace.selected).toBe(failed.id);
  workspace.openCoordinator();
  await settle();
  expect(rows()[0]).toBe("Broken build Failed");
  // Changes that wait open at once there too: Keep is one press.
  expect(rows()[1]).toMatch(/^Add slugify Ready for review/);

  // Changes: Show changes opens the task with them in the side.
  // Show changes waits in More, beside Discard: the row holds Ask for changes and Keep.
  row("Add slugify")?.querySelector<HTMLButtonElement>("[data-testid=review-more]")?.click();
  await settle();
  button(row("Add slugify"), "Show changes")?.click();
  await settle();
  expect(workspace.selected).toBe(done.id);
  expect(workspace.side).toMatchObject({ open: true, tab: "changes", scope: "task" });

  // Keep works from the row, seen or not, and Undo stays beside it.
  workspace.openCoordinator();
  await settle();
  button(row("Add slugify"), "Keep")?.click();
  await settle();
  expect(core.sent("review.approve").map((c) => c.params.id)).toEqual(["r1"]);
  expect(row("Add slugify")?.querySelector('[role="status"]')?.textContent).toMatch(/^Kept/);
  expect(row("Add slugify")?.contains(document.activeElement)).toBe(true);
  expect(button(row("Add slugify"), "Undo")).toBeDefined();
});

it("brings an opened row into view whole, so its Allow and Deny are not cut off under the box", async () => {
  const core = new FakeAgentCore();
  const ask = core.addSession("p1", "Add tax", { state: "waiting_for_approval" });
  core.ask({ id: "q1", session: ask.id, project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await approvalQueue(core).load();
  const scrolled: { row: Element; how: unknown }[] = [];
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = function (this: Element, how?: unknown) {
    scrolled.push({ row: this, how });
  };
  try {
    vi.useFakeTimers();
    app = mount(TestHost, { target: document.body, props: { transport: core, workspace } });
    await settle();
    scrolled.length = 0;
    // Open at once; folding it moves nothing.
    button(row("Add tax"), "Add tax")?.click();
    await settle();
    expect(scrolled).toHaveLength(0);
    button(row("Add tax"), "Add tax")?.click();
    await settle();
    expect(scrolled).toEqual([{ row: row("Add tax"), how: { block: "nearest" } }]);
  } finally {
    Element.prototype.scrollIntoView = original;
  }
});

it("lets go of open changes Ovra kept itself: no Ready for review row is left over them", async () => {
  const core = new FakeAgentCore();
  const done = core.addSession("p1", "Research for the talk", { state: "idle" });
  core.reviews = [review("r1", { session: done.id, files: [change("notes.md")] })];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await reviewInbox(core).show("p1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace } });
  await settle();
  expect(rows()[0]).toMatch(/^Research for the talk Ready for review/);
  // The person folds the row and opens it again, to read it.
  button(row("Research for the talk"), "Research for the talk")?.click();
  await settle();
  button(row("Research for the talk"), "Research for the talk")?.click();
  await settle();
  expect(row("Research for the talk")?.querySelector("[data-testid=review-decision]")).not.toBeNull();

  const [item] = core.reviews;
  if (!item) throw new Error("no item");
  Object.assign(item, { state: "approved", auto_kept: true });
  core.emit({ type: "review.changed", data: { project: "p1", id: "r1" } });
  await settle();
  expect(rows().join(" ")).not.toMatch(/Ready for review/);
});

it("says what a failed check said, with Ask the agent to fix it and Keep anyway, never an empty card", async () => {
  const core = new FakeAgentCore();
  const done = core.addSession("p1", "Build prototype skills", { state: "idle" });
  core.reviews = [
    review("r1", {
      session: done.id,
      files: [change("skills/a.md")],
      check: { state: "failed", command: "just check", detail: "2 tests failed" },
    }),
  ];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await reviewInbox(core).show("p1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace } });
  await settle();

  const card = row("Build prototype skills");
  expect(card?.textContent).toMatch(/Check failed/);
  expect(card?.querySelector("[data-testid=review-check-failed]")?.textContent).toBe("just check: 2 tests failed");
  expect(button(card, "Keep anyway")).toBeDefined();
  button(card, "Ask the agent to fix it")?.click();
  await settle();
  expect(core.sent("review.comment").map((c) => c.params.id)).toEqual(["r1"]);
});
