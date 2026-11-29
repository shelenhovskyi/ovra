import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { review } from "../inbox/fake-review";
import { registerCommand } from "../keys/commands";
import { PATHS_DRAG_TYPE } from "../lib/drag";
import { Workspace } from "../shell/workspace.svelte";
import { focusMode } from "./mode.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  focusMode.set(true);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  focusMode.set(false);
});

async function setup(prepare: (core: FakeAgentCore) => void) {
  const core = new FakeAgentCore();
  prepare(core);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).load("p1");
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  flushSync();
  await Promise.resolve();
  flushSync();
  return core;
}

const text = (id: string) => target.querySelector(`[data-testid=${id}]`)?.textContent?.replace(/\s+/g, " ").trim();

describe("FocusView", () => {
  it("shows the project, what runs, what is next and what is done", async () => {
    await setup((core) => {
      core.addSession("p1", "Fix sync", { state: "working" });
      core.addSession("p1", "Update docs", { state: "queued" });
      core.addSession("p1", "Add a test", { state: "idle" });
    });
    expect(text("focus-head")).toBe("demo");
    expect(text("focus-progress")).toBe("In progress1 Fix syncWorking");
    expect(text("focus-next")).toBe("Next1 Update docsWaiting its turn");
    expect(text("focus-done")).toBe("Done1 Add a testDone");
    expect(text("focus-nothing")).toBe("Nothing waits for you.");
  });

  it("loads the plan of an agent at work and shows its next steps", async () => {
    await setup((core) => {
      core.addSession("p1", "Fix sync", { state: "working" });
      core.transcripts.set("s1", [
        {
          kind: "tool_use",
          id: "t1",
          name: "TodoWrite",
          input: { todos: [{ content: "Write a <i>test</i>", status: "pending" }] },
        },
      ]);
    });
    await vi.waitFor(() => expect(text("focus-next")).toBe("Next1 Write a <i>test</i>Planned by Fix sync"));
    expect(target.querySelector("[data-testid=focus-next] i")).toBeNull();
  });

  it("shows an agent's question from its task's board and sends the answer as text", async () => {
    const core = await setup((core) => {
      const coordinator = core.addSession("p1", "Make sync robust", { state: "idle" });
      core.tasks = [
        {
          id: "t1",
          project: "p1",
          coordinator: coordinator.id,
          workers: [],
          limits: { max_workers: 3, budget_micro_usd: null },
          spent_micro_usd: 0,
        },
      ];
      core.boards.set("t1", [
        {
          id: "b1",
          author: { kind: "worker", name: "retry" },
          body: { kind: "question", to: { kind: "person" }, text: "Give up after 5 tries?" },
        },
        {
          id: "b2",
          author: { kind: "worker", name: "docs" },
          body: { kind: "question", to: { kind: "coordinator" }, text: "Not for you" },
        },
      ]);
    });
    await vi.waitFor(() => expect(target.querySelectorAll("[data-testid=focus-question]")).toHaveLength(1));
    const card = target.querySelector("[data-testid=focus-question]");
    expect(card?.querySelector(".who")?.textContent).toBe("Question from retry · Make sync robust");
    expect(card?.querySelector("h3")?.textContent).toBe("Give up after 5 tries?");
    expect(target.querySelector("[data-testid=focus-nothing]")).toBeNull();
    const box = card?.querySelector("textarea") as HTMLTextAreaElement;
    box.value = "Yes, after 5, see";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    // A pasted screenshot would need a copy the asking worker cannot see: it is refused.
    const paste = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(paste, "clipboardData", {
      value: { files: [new File(["png"], "log.png")], getData: () => "" },
    });
    box.dispatchEvent(paste);
    flushSync();
    expect(card?.querySelector("[role=alert]")?.textContent).toContain("reply box");
    // A project file from the tree goes in as its path: the answer is text.
    const drop = new Event("drop", { bubbles: true, cancelable: true });
    Object.defineProperty(drop, "dataTransfer", {
      value: { types: [PATHS_DRAG_TYPE], getData: () => "logs/retry.log", files: [] },
    });
    box.dispatchEvent(drop);
    await vi.waitFor(() => expect(box.value).toBe("Yes, after 5, see logs/retry.log "));
    card?.querySelector<HTMLButtonElement>("button[type=submit]")?.click();
    await vi.waitFor(() => expect(target.querySelectorAll("[data-testid=focus-question]")).toHaveLength(0));
    expect(core.calls.find((c) => c.method === "board.answer")?.params).toEqual({
      task: "t1",
      question: "b1",
      text: "Yes, after 5, see logs/retry.log",
    });
  });

  it("offers the agent's answers to tap, marks the recommended one and sends its exact text", async () => {
    const core = await setup((core) => {
      const coordinator = core.addSession("p1", "Make sync robust", { state: "idle" });
      core.tasks = [
        {
          id: "t1",
          project: "p1",
          coordinator: coordinator.id,
          workers: [],
          limits: { max_workers: 3, budget_micro_usd: null },
          spent_micro_usd: 0,
        },
      ];
      core.boards.set("t1", [
        {
          id: "b1",
          author: { kind: "worker", name: "retry" },
          body: {
            kind: "question",
            to: { kind: "person" },
            text: "How many retries?",
            options: ["3 tries", "<b>5</b> tries"],
            recommended: 1,
            reason: "The server is often slow at night.",
          },
        },
      ]);
    });
    await vi.waitFor(() => expect(target.querySelectorAll("[data-testid=focus-option]")).toHaveLength(2));
    const options = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=focus-option]")];
    expect(options.map((o) => o.textContent)).toEqual(["3 tries", "<b>5</b> triesRecommended"]);
    expect(options[1]?.classList.contains("recommended")).toBe(true);
    expect(options[0]?.classList.contains("recommended")).toBe(false);
    expect(target.querySelector("[data-testid=focus-option] b")).toBeNull();
    expect(text("focus-reason")).toBe("The server is often slow at night.");
    expect(core.calls.some((c) => c.method === "board.answer")).toBe(false);
    options[1]?.click();
    await vi.waitFor(() => expect(target.querySelectorAll("[data-testid=focus-question]")).toHaveLength(0));
    expect(core.calls.find((c) => c.method === "board.answer")?.params).toEqual({
      task: "t1",
      question: "b1",
      text: "<b>5</b> tries",
    });
  });

  it("says what ended while the person was away, until they dismiss it", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      const core = await setup((core) => {
        core.addSession("p1", "Fix sync", { state: "working" });
      });
      window.dispatchEvent(new Event("blur"));
      core.status("s1", { state: "idle" });
      vi.setSystemTime(Date.now() + 5 * 60_000);
      window.dispatchEvent(new Event("focus"));
      flushSync();
      // Five minutes is not a break.
      expect(target.querySelector("[data-testid=focus-away]")).toBeNull();
      window.dispatchEvent(new Event("blur"));
      core.addSession("p1", "Add a test", { state: "idle" });
      await agentSessions(core).load("p1");
      vi.setSystemTime(Date.now() + 10 * 60_000);
      window.dispatchEvent(new Event("focus"));
      flushSync();
      expect(text("focus-away")).toBe("While you were away, Add a test finished. Got it");
      target.querySelector<HTMLButtonElement>("[data-testid=focus-away] button")?.click();
      flushSync();
      expect(target.querySelector("[data-testid=focus-away]")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a review that waits, and Review changes leaves Focus for Reviews", async () => {
    const opened = vi.fn();
    const off = registerCommand({ id: "inbox.toggle", title: "Reviews", run: opened });
    await setup((core) => {
      core.addSession("p1", "Offline banner", { state: "idle" });
      core.reviews = [review("r1", { session: "s1", summary: "Shows <b>Offline</b> in the header." })];
    });
    const card = target.querySelector("[data-testid=focus-review]");
    expect(card?.querySelector("h3")?.textContent).toBe("Offline banner");
    // Agent text is text, never markup.
    expect(card?.querySelector(".summary")?.textContent).toBe("Shows <b>Offline</b> in the header.");
    expect(card?.querySelector("b")).toBeNull();
    expect(card?.textContent).toContain("1 file changed");
    expect(target.querySelector("[data-testid=focus-nothing]")).toBeNull();
    card?.querySelector("button")?.click();
    expect(focusMode.on).toBe(false);
    expect(opened).toHaveBeenCalled();
    off();
  });

  it("switches to Code from its title bar and hides parts with nothing in them", async () => {
    await setup(() => {});
    const off = registerCommand({ id: "view.switch", title: "Switch Tasks and Code", run: () => focusMode.toggle() });
    expect(text("focus-head")).toBe("demo");
    expect(target.querySelector("[data-testid=focus-progress]")).toBeNull();
    expect(target.querySelector("[data-testid=focus-next]")).toBeNull();
    expect(target.querySelector("[data-testid=focus-done]")).toBeNull();
    const [tasks, code] = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=view-switch] button")];
    expect(tasks?.getAttribute("aria-pressed")).toBe("true");
    tasks?.click();
    expect(focusMode.on).toBe(true);
    code?.click();
    expect(focusMode.on).toBe(false);
    off();
  });

  it("gives the agents a new task without leaving Focus, the way last chosen", async () => {
    localStorage.setItem("ovra.task-mode.p1", "split");
    const core = await setup(() => {});
    const select = target.querySelector<HTMLSelectElement>("[data-testid=focus-mode]");
    expect(select?.value).toBe("split");
    const box = target.querySelector<HTMLTextAreaElement>("#focus-task");
    if (!box) throw new Error("no task field");
    box.value = "Add offline mode";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    box.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
    await vi.waitFor(() => expect(box.value).toBe(""));
    expect(core.calls.find((c) => c.method === "orchestration.start")?.params).toEqual({
      project: "p1",
      prompt: "Add offline mode",
    });
    expect(focusMode.on).toBe(true);
    localStorage.removeItem("ovra.task-mode.p1");
  });

  it("offers and starts one agent in its own copy when that was the way last chosen", async () => {
    localStorage.setItem("ovra.task-mode.p1", "own");
    const core = await setup(() => {});
    const select = target.querySelector<HTMLSelectElement>("[data-testid=focus-mode]");
    expect(select?.value).toBe("own");
    expect(select?.selectedOptions[0]?.textContent).toBe("Separate copy");
    const box = target.querySelector<HTMLTextAreaElement>("#focus-task");
    if (!box) throw new Error("no task field");
    box.value = "Write the notes";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    box.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
    await vi.waitFor(() => expect(box.value).toBe(""));
    expect(core.calls.find((c) => c.method === "orchestration.start")?.params).toMatchObject({
      project: "p1",
      prompt: "Write the notes",
      solo: true,
    });
    localStorage.removeItem("ovra.task-mode.p1");
  });

  it("starts one agent here when that is the way chosen", async () => {
    const core = await setup(() => {});
    const box = target.querySelector<HTMLTextAreaElement>("#focus-task");
    if (!box) throw new Error("no task field");
    box.value = "Fix the typo";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    target.querySelector<HTMLButtonElement>("[data-testid=focus-start]")?.click();
    await vi.waitFor(() => expect(text("focus-progress")).toContain("Fix the typo"));
    expect(core.calls.find((c) => c.method === "agents.start")?.params).toMatchObject({
      project: "p1",
      prompt: "Fix the typo",
      mode: "direct",
      account: null,
    });
  });

  it("adds context with a button as well as with @", async () => {
    await setup(() => {});
    target.querySelector<HTMLButtonElement>("[data-testid=focus-add-context]")?.click();
    await Promise.resolve();
    flushSync();
    expect(target.querySelector<HTMLTextAreaElement>("#focus-task")?.value).toBe("@");
    expect(document.activeElement?.id).toBe("focus-task");
    expect(target.querySelector("#focus-task")?.getAttribute("aria-controls")).toMatch(/-menu$/);
  });

  it("takes files dropped on the task box as context chips", async () => {
    const core = await setup(() => {});
    const box = target.querySelector<HTMLTextAreaElement>("#focus-task");
    if (!box) throw new Error("no task field");
    const drop = new Event("drop", { bubbles: true, cancelable: true });
    Object.defineProperty(drop, "dataTransfer", {
      value: { types: [PATHS_DRAG_TYPE], getData: () => "src/sync.rs", files: [] },
    });
    box.dispatchEvent(drop);
    await vi.waitFor(() =>
      expect(target.querySelector("[data-testid=focus-compose] [data-testid=context-chip]")?.textContent).toContain(
        "sync.rs",
      ),
    );
    box.value = "Make it retry";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    target.querySelector<HTMLButtonElement>("[data-testid=focus-start]")?.click();
    await vi.waitFor(() => expect(core.calls.some((c) => c.method === "agents.start")).toBe(true));
    expect(core.calls.find((c) => c.method === "agents.start")?.params).toMatchObject({
      context: [{ kind: "file", path: "src/sync.rs", confirmed: false }],
    });
  });
});
