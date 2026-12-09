import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { listCommands } from "../keys/commands";
import type { CoreEvent, LookBack, Request, ResponseFor, Week } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { registerStatsCommands } from "./commands";
import TestHost from "./TestHost.svelte";

const WEEK: Week = {
  commits: 3,
  files: 2,
  added: 1200,
  removed: 40,
  kept: 2,
  discarded: 1,
  most_changed: [{ path: "src/a.ts", commits: 2 }],
  days: [],
  streak: 4,
};

/** The core as This week uses it: stats, one research session, AGENTS.md. */
class FakeCore implements Transport {
  calls: Request[] = [];
  look: LookBack = {
    allow: [
      {
        command: "pnpm vitest run",
        times: 4,
        rule: { tool: "Bash", match: "pnpm vitest run", action: "auto", exact: true, from_approval: true },
      },
    ],
    notes: [{ kind: "changes", text: "Run just check first" }],
  };
  agentsMd = "# Rules\n\n- Never push.\n";
  private listeners = new Set<(event: CoreEvent) => void>();

  async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    this.calls.push(request);
    const reply = (value: unknown) => value as ResponseFor<R>;
    switch (request.method) {
      case "stats.week":
        return reply({ type: "stats.week", data: { ...WEEK, commits: request.params.days === 30 ? 9 : 3 } });
      case "stats.look_back":
        return reply({ type: "stats.look_back", data: this.look });
      case "agents.start":
        return reply({ type: "agents.session", data: { id: "r1" } });
      case "fs.read_file":
        return reply({
          type: "fs.file",
          data: { path: "AGENTS.md", body: { kind: "text", text: this.agentsMd }, mtime_ms: 5 },
        });
      case "fs.write_file":
        this.agentsMd = request.params.text;
        return reply({ type: "fs.written", data: { mtime_ms: 6 } });
      case "stats.allow":
      case "agents.stop":
        return reply({ type: "ok" });
      default:
        throw new Error(`unexpected ${request.method}`);
    }
  }

  onEvent(listener: (event: CoreEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  emit(event: CoreEvent): void {
    for (const listener of this.listeners) listener(event);
  }

  methods(): string[] {
    return this.calls.map((c) => c.method);
  }
}

let app: Record<string, unknown> | null = null;
let target: HTMLElement;
let off: (() => void) | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  off?.();
  off = null;
  target.remove();
});

async function settle() {
  // The sheet loads the view when it opens (a dynamic import): one turn of the event loop.
  await new Promise((done) => setTimeout(done, 0));
  for (let i = 0; i < 8; i++) {
    flushSync();
    await Promise.resolve();
  }
  flushSync();
}

let projects = 0;
async function setup() {
  await import("./Week.svelte");
  const core = new FakeCore();
  const workspace = new Workspace();
  // A project of its own per test: look backs outlive the sheet.
  const id = `p${++projects}`;
  workspace.project = { id, name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  off = registerStatsCommands(workspace);
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  return { core, workspace, id };
}

const q = (id: string) => target.querySelector<HTMLElement>(`[data-testid=${id}]`);
const text = (id: string) => q(id)?.textContent?.replace(/\s+/g, " ").trim();

describe("This week", () => {
  it("shows the week from the core and the month on Month", async () => {
    const { core, workspace } = await setup();
    workspace.openSheet({ kind: "view", name: "week" });
    await settle();
    expect(text("week-git")).toBe("3 commits, 2 files+1,200 −40 lines");
    expect([text("week-kept"), text("week-discarded"), text("week-streak")]).toEqual(["2", "1", "4 days"]);
    expect(q("week-heat")?.getAttribute("aria-label")).toBe("Last 12 weeks: 0 days with work");
    expect(text("week-files")).toBe("src/a.ts 2×");
    q("week-range-30")?.click();
    await settle();
    expect(text("week-git")).toBe("9 commits, 2 files+1,200 −40 lines");
    const weeks = core.calls.filter((c) => c.method === "stats.week").map((c) => c.params);
    expect(weeks.map((p) => (p as { days: number }).days)).toEqual([7, 30]);
    // Nothing started on its own.
    expect(core.methods()).not.toContain("agents.start");
  });

  it("looks back from the palette, then adds a rule and a line only on Add", async () => {
    const { core, id } = await setup();
    listCommands()
      .find((c) => c.id === "stats.look_back")
      ?.run();
    await settle();
    expect(text("look-back")).toContain("Looking back…");
    const start = core.calls.find((c) => c.method === "agents.start");
    expect(start?.params).toMatchObject({ project: id, mode: "research", no_web: true });
    expect(text("look-allow")).toContain("You allowed pnpm vitest run 4 times");

    const answer =
      'Two things.\n```json\n{"rules": [{"text": "Never push.", "why": "old"}, {"text": "Run just check before saying done.", "why": "Asked once"}]}\n```';
    core.emit({
      type: "agents.message",
      data: { session: "r1", message: { kind: "assistant_text", text: answer } },
    } as CoreEvent);
    core.emit({ type: "agents.message", data: { session: "r1", message: { kind: "turn_end" } } } as CoreEvent);
    await settle();
    // AGENTS.md has "Never push." already.
    const rules = [...target.querySelectorAll("[data-testid=look-rule]")].map((el) => el.textContent);
    expect(rules).toHaveLength(1);
    expect(rules[0]).toContain("Run just check before saying done.");
    expect(core.methods()).not.toContain("stats.allow");
    expect(core.methods()).not.toContain("fs.write_file");

    q("look-allow")?.querySelector<HTMLButtonElement>(".btn:not(.quiet)")?.click();
    await settle();
    expect(core.calls.find((c) => c.method === "stats.allow")?.params).toEqual({
      project: id,
      command: "pnpm vitest run",
    });
    expect(q("look-allow")).toBeNull();

    q("look-rule")?.querySelector<HTMLButtonElement>(".btn:not(.quiet)")?.click();
    await settle();
    expect(core.agentsMd).toContain("- Run just check before saying done.");
    expect(q("look-rule")).toBeNull();
    expect(text("look-nothing")).toBe("Nothing to suggest from the last two weeks.");
  });
});
