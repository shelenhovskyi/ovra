import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentPrefs } from "../agents/prefs.svelte";
import { SETTLE_MS, watchAgents } from "./agent-events";
import { INFO_MS, Notifier, overlaps } from "./notifier.svelte";
import { doneSound } from "./sound";
import type { SystemNotifications } from "./system.svelte";

function system(granted: boolean, foreground: boolean) {
  const shown: { title: string; body: string; click: () => void }[] = [];
  const closed: string[] = [];
  const api: SystemNotifications = {
    permission: () => (granted ? "granted" : "default"),
    request: async () => "granted",
    show: (title, body, _tag, click) => shown.push({ title, body, click }),
    close: (tag) => closed.push(tag),
    inForeground: () => foreground,
  };
  return { api, shown, closed };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("Notifier", () => {
  it("never shows a key or access code in a toast or notification, which have no Show", () => {
    const sys = system(true, false);
    const notifier = new Notifier(sys.api);
    notifier.notify({ level: "attention", text: "Link: https://pod.example/?code=0uR9SaDIjpjf" });
    expect(notifier.toasts[0]?.text).toBe("Link: https://pod.example/?code=••••••");
    expect(sys.shown[0]?.body).toBe("Link: https://pod.example/?code=••••••");
  });

  it("hides info after a while but keeps what needs the person", () => {
    const notifier = new Notifier(system(false, true).api);
    notifier.notify({ level: "info", text: "done" });
    notifier.notify({ level: "attention", key: "k", text: "needs you" });
    notifier.notify({ level: "attention", key: "k", text: "needs you again" });
    vi.advanceTimersByTime(INFO_MS);
    expect(notifier.toasts.map((t) => t.text)).toEqual(["needs you again"]);
    notifier.dismissKey("k");
    expect(notifier.toasts).toEqual([]);
  });

  it("keeps an info toast while it is held, and gives it its whole time again once let go", () => {
    const notifier = new Notifier(system(false, true).api);
    notifier.notify({ level: "info", text: "done" });
    const [toast] = notifier.toasts;
    notifier.hold(toast?.id ?? 0);
    vi.advanceTimersByTime(INFO_MS * 3);
    expect(notifier.toasts).toHaveLength(1);
    notifier.release(toast?.id ?? 0);
    vi.advanceTimersByTime(INFO_MS - 1);
    expect(notifier.toasts).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(notifier.toasts).toEqual([]);
  });

  it("uses system notifications only when allowed and Ovra is in the background", () => {
    const back = system(true, false);
    new Notifier(back.api).notify({ level: "info", text: "done" }, "Agent");
    expect(back.shown.map((s) => [s.title, s.body])).toEqual([["Agent", "done"]]);
    const front = system(true, true);
    new Notifier(front.api).notify({ level: "info", text: "done" });
    const off = system(false, false);
    new Notifier(off.api).notify({ level: "info", text: "done" });
    expect([...front.shown, ...off.shown]).toEqual([]);
  });

  it("tells whether the stack would cover a box", () => {
    const stack = { left: 0, right: 360, top: 320, bottom: 368 };
    expect(overlaps(stack, { left: 12, right: 628, top: 236, bottom: 441 })).toBe(true);
    expect(overlaps(stack, { left: 12, right: 628, top: 100, bottom: 320 })).toBe(false);
    // Nothing laid out covers nothing.
    expect(overlaps(stack, { left: 0, right: 0, top: 0, bottom: 0 })).toBe(false);
  });
});

describe("watchAgents", () => {
  it("notifies about approvals, finished turns and failures", async () => {
    const core = new FakeAgentCore();
    core.addSession("p1", "Fix the typo", { state: "working" });
    const back = system(true, false);
    const notifier = new Notifier(back.api);
    const review = vi.fn();
    watchAgents(core, notifier, review, vi.fn());
    core.emit({ type: "agents.status", data: { session: "s1", project: "p1", status: { state: "starting" } } });

    core.ask({ id: "perm1", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
    await vi.advanceTimersByTimeAsync(0);
    // Named as the Tasks list names it once its title is known, never "Session s1".
    expect(notifier.toasts.map((t) => [t.level, t.text])).toEqual([["attention", "Fix the typo needs you: Run ls"]]);
    // The toast's Show opens it; the system notification for requests is one per task (need-notices.ts).
    notifier.toasts[0]?.action?.run();
    expect(review).toHaveBeenCalledExactlyOnceWith("perm1");
    expect(back.shown).toEqual([]);
    // A second request: still one toast, with the count; one answered: the count goes down quietly.
    core.ask({ id: "perm2", session: "s1", project: "p1", tool: "Bash", input: { command: "pwd" }, title: null });
    await vi.advanceTimersByTimeAsync(0);
    expect(notifier.toasts.map((t) => t.text)).toEqual(["2 requests need you"]);
    core.emit({ type: "permissions.resolved", data: { id: "perm2", decision: "allow" } });
    expect(notifier.toasts.map((t) => t.text)).toEqual(["Fix the typo needs you: Run ls"]);
    core.emit({ type: "permissions.resolved", data: { id: "perm1", decision: "allow" } });
    expect(notifier.toasts).toEqual([]);
    expect(back.shown).toEqual([]);

    core.status("s1", { state: "working" });
    core.status("s1", { state: "idle" });
    await vi.advanceTimersByTimeAsync(0);
    expect(notifier.toasts.map((t) => [t.level, t.text])).toEqual([["info", "Fix the typo is done."]]);
    core.status("s1", { state: "working" });
    core.status("s1", { state: "idle" });
    core.status("s1", { state: "failed", message: "crashed" });
    await vi.advanceTimersByTimeAsync(0);
    expect(notifier.toasts.map((t) => [t.level, t.text])).toEqual([["error", "Fix the typo failed. Crashed."]]);
  });

  it("takes back a done toast when the session works again, and never calls a failed turn done", async () => {
    const core = new FakeAgentCore();
    core.addSession("p1", "Fix the typo", { state: "working" });
    const notifier = new Notifier(system(false, true).api);
    watchAgents(core, notifier, vi.fn(), vi.fn());
    const toasts = async () => {
      await vi.advanceTimersByTimeAsync(0);
      return notifier.toasts.map((t) => [t.level, t.text]);
    };
    core.status("s1", { state: "starting" });
    core.status("s1", { state: "working" });
    core.status("s1", { state: "idle" });
    expect(await toasts()).toEqual([["info", "Fix the typo is done."]]);
    // A reply: it asks again. "Done" is no longer true.
    core.status("s1", { state: "working" });
    expect(await toasts()).toEqual([]);
    core.status("s1", { state: "waiting_for_approval" });
    core.status("s1", { state: "working" });
    // The turn ends with an error, as claude ends any turn.
    core.message("s1", { kind: "error", message: "Reached the turn limit." });
    core.status("s1", { state: "idle" });
    expect(await toasts()).toEqual([["error", "Fix the typo failed. Reached the turn limit."]]);
    core.status("s1", { state: "working" });
    expect(await toasts()).toEqual([]);
  });

  it("chimes when a task is done, only when turned on, and never for a failure", async () => {
    const core = new FakeAgentCore();
    core.addSession("p1", "Fix the typo", { state: "working" });
    const play = vi.spyOn(doneSound, "play").mockImplementation(() => {});
    watchAgents(core, new Notifier(system(false, true).api), vi.fn(), vi.fn());
    const turn = async (end: () => void) => {
      core.status("s1", { state: "working" });
      end();
      await vi.advanceTimersByTimeAsync(0);
    };
    await turn(() => core.status("s1", { state: "idle" }));
    expect(play).not.toHaveBeenCalled();
    agentPrefs.doneSound = true;
    try {
      await turn(() => core.status("s1", { state: "idle" }));
      expect(play).toHaveBeenCalledTimes(1);
      await turn(() => core.status("s1", { state: "failed", message: "crashed" }));
      expect(play).toHaveBeenCalledTimes(1);
    } finally {
      agentPrefs.doneSound = false;
      play.mockRestore();
    }
  });

  it("gives no toast for a request answered before its name was known", async () => {
    const core = new FakeAgentCore();
    const notifier = new Notifier(system(false, true).api);
    watchAgents(core, notifier, vi.fn(), vi.fn());
    core.ask({ id: "perm1", session: "s9", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
    core.emit({ type: "permissions.resolved", data: { id: "perm1", decision: "allow" } });
    await vi.advanceTimersByTimeAsync(0);
    expect(notifier.toasts).toEqual([]);
  });

  it("says what a direct session changed and offers Reviews", async () => {
    const core = new FakeAgentCore();
    core.addSession("p1", "Fix the typo", { state: "working" });
    core.reviews = [
      {
        id: "r1",
        project: "p1",
        session: "s1",
        mode: "direct",
        state: "open",
        summary: null,
        files: [
          {
            path: "README.md",
            kind: "modified",
            from: null,
            by: "agent",
            additions: 1,
            deletions: 1,
            blocked: false,
            protected: false,
          },
        ],
        can_undo: false,
        not_copied: [],
        can_undo_take: false,
        can_undo_discard: false,
        can_undo_keep: false,
        can_publish_kept: false,
        fingerprint: null,
        git_changes: [],
        git_unchecked: false,
      },
    ];
    const notifier = new Notifier(system(false, true).api);
    watchAgents(core, notifier, vi.fn(), vi.fn());
    core.status("s1", { state: "working" });
    core.status("s1", { state: "idle" });
    await vi.advanceTimersByTimeAsync(0);
    expect(notifier.toasts.map((t) => [t.text, t.action?.label, t.review])).toEqual([
      ["Fix the typo is ready for review: 1 file changed.", "Review", true],
    ]);
    // Kept (here or in the task): nothing waits, so its Review goes too.
    const [item] = core.reviews;
    if (item) item.state = "approved";
    core.emit({ type: "review.changed", data: { project: "p1", id: "r1" } });
    await vi.advanceTimersByTimeAsync(0);
    expect(notifier.toasts).toEqual([]);
  });

  it("says a task finished only when none of its agents works", async () => {
    const core = new FakeAgentCore();
    core.addSession("p1", "Add notes", { state: "working" });
    core.addSession("p1", "Write the notes", { state: "working" });
    core.tasks.push({
      id: "t1",
      project: "p1",
      coordinator: "s1",
      workers: [{ session: "s2", name: "docs", branch: "ovra/t1/docs", worktree: "/w/docs", kept: null }],
      limits: { max_workers: 3, budget_micro_usd: null },
      spent_micro_usd: 0,
    });
    const notifier = new Notifier(system(false, true).api);
    const opened = vi.fn();
    watchAgents(core, notifier, vi.fn(), opened);
    const texts = async () => {
      await vi.advanceTimersByTimeAsync(0);
      return notifier.toasts.map((t) => t.text);
    };
    core.status("s1", { state: "working" });
    core.status("s2", { state: "working" });
    // The coordinator handed out the work; its worker still runs.
    core.status("s1", { state: "idle" });
    expect(await texts()).toEqual([]);
    // Its worker waits for a free agent: nothing is done yet.
    core.status("s2", { state: "queued" });
    core.status("s1", { state: "working" });
    core.status("s1", { state: "idle" });
    expect(await texts()).toEqual([]);
    core.status("s2", { state: "working" });
    core.status("s2", { state: "idle" });
    expect(await texts()).toEqual(["Task: Add notes is done."]);
    // Its worker asked for review: the toast says so and opens Reviews.
    core.reviews = [
      {
        id: "r1",
        project: "p1",
        session: "s2",
        mode: "isolated",
        state: "open",
        summary: "Wrote notes",
        files: [
          {
            path: "NOTES.md",
            kind: "added",
            from: null,
            by: "agent",
            additions: 1,
            deletions: 0,
            blocked: false,
            protected: false,
          },
        ],
        can_undo: false,
        not_copied: [],
        can_undo_take: false,
        can_undo_discard: false,
        can_undo_keep: false,
        can_publish_kept: false,
        fingerprint: null,
        git_changes: [],
        git_unchecked: false,
      },
    ];
    core.status("s2", { state: "working" });
    core.status("s2", { state: "idle" });
    expect(await texts()).toEqual(["Add notes: 1 change to review"]);
    expect(notifier.toasts[0]?.action?.label).toBe("Review");
    expect(notifier.toasts[0]?.review).toBe(true);
    // It opens the task on its coordinator, where its changes are.
    void notifier.toasts[0]?.action?.run();
    expect(opened).toHaveBeenCalledExactlyOnceWith("s1");
    // Work starts again: the toast no longer holds.
    core.status("s2", { state: "working" });
    expect(await texts()).toEqual([]);
    // Its lead waits for the person's answer and goes on after it: nothing to review yet.
    core.boards.set("t1", [
      {
        id: "b1",
        author: { kind: "coordinator" },
        body: { kind: "question", to: { kind: "person" }, text: "Dark too?" },
      },
    ]);
    core.status("s2", { state: "idle" });
    expect(await texts()).toEqual([]);
  });

  it("never calls a task done while a part's long run goes on after its turn", async () => {
    const core = new FakeAgentCore();
    core.addSession("p1", "Icons on the orbs", { state: "working" });
    core.addSession("p1", "3D icons", { state: "working" });
    core.addSession("p1", "Fix the typo", { state: "working" });
    core.tasks.push({
      id: "t1",
      project: "p1",
      coordinator: "s1",
      workers: [{ session: "s2", name: "icons", branch: "ovra/t1/icons", worktree: "/w/icons", kept: null }],
      limits: { max_workers: 3, budget_micro_usd: null },
      spent_micro_usd: 0,
    });
    const notifier = new Notifier(system(false, true).api);
    const stop = watchAgents(core, notifier, vi.fn(), vi.fn());
    const texts = async (ms = 0) => {
      await vi.advanceTimersByTimeAsync(ms);
      return notifier.toasts.map((t) => t.text);
    };
    const check = { id: "run1", description: "make check, then the device build", kind: "command" as const };
    for (const s of ["s1", "s2", "s3"]) core.status(s, { state: "working" });
    // The part waits for its long run; its lead's turn ends too.
    core.background("s2", [{ ...check, started_ms: 1 }]);
    core.status("s2", { state: "idle" });
    core.status("s1", { state: "idle" });
    expect(await texts()).toEqual([]);
    // One agent alone in the same spot.
    core.background("s3", [{ ...check, id: "run2", started_ms: 1 }]);
    core.status("s3", { state: "idle" });
    expect(await texts()).toEqual([]);
    // The run's end wakes the part, which goes on and ends its turn: now the task is done.
    core.background("s2", []);
    core.status("s2", { state: "working" });
    expect(await texts(SETTLE_MS)).toEqual([]);
    core.status("s2", { state: "idle" });
    expect(await texts()).toEqual(["Task: Icons on the orbs is done."]);
    // Work ended and the agent did not go on: its turn is over after the core's moment.
    core.background("s3", []);
    expect(await texts(SETTLE_MS - 1)).toEqual(["Task: Icons on the orbs is done."]);
    expect(await texts(1)).toEqual(["Task: Icons on the orbs is done.", "Fix the typo is done."]);
    stop();
  });

  it("never calls a task done while its workers are prepared or their setup failed", async () => {
    const core = new FakeAgentCore();
    core.addSession("p1", "Add notes", { state: "working" });
    const names = ["docs", "tests", "lint"];
    for (const n of names) core.addSession("p1", `Write ${n}`, { state: "preparing" });
    const setup = { step: 0, steps: 1, command: "pnpm install", log: [], failed: null as string | null };
    core.tasks.push({
      id: "t1",
      project: "p1",
      coordinator: "s1",
      workers: names.map((name, i) => ({
        session: `s${i + 2}`,
        name,
        branch: `ovra/t1/${name}`,
        worktree: `/w/${name}`,
        kept: null,
        setup: { ...setup },
      })),
      limits: { max_workers: 3, budget_micro_usd: null },
      spent_micro_usd: 0,
    });
    const notifier = new Notifier(system(false, true).api);
    watchAgents(core, notifier, vi.fn(), vi.fn());
    const toasts = async () => {
      await vi.advanceTimersByTimeAsync(0);
      return notifier.toasts.map((t) => [t.level, t.text]);
    };
    // Their setups still run: the task is under way.
    core.status("s1", { state: "idle" });
    expect(await toasts()).toEqual([]);
    // Two failed, one still runs.
    const workers = core.tasks[0]?.workers ?? [];
    for (const w of workers.slice(0, 2)) w.setup = { ...setup, failed: "exited with code 1" };
    core.status("s1", { state: "working" });
    core.status("s1", { state: "idle" });
    expect(await toasts()).toEqual([]);
    // All failed: the task waits on the person, it is not done.
    for (const w of workers) w.setup = { ...setup, failed: "exited with code 1" };
    core.status("s1", { state: "working" });
    core.status("s1", { state: "idle" });
    expect(await toasts()).toEqual([["attention", "Add notes: setup failed for 3 agents"]]);
  });
});
