import { describe, expect, it } from "vitest";
import { callLine, verbOf } from "../audit/describe";
import type { AuditEntry, DecidedBy, ExtRow, SessionInfo } from "../lib/protocol";
import { didAlone } from "./did-alone";
import {
  asRun,
  hereOf,
  inForce,
  levelOfSwitches,
  levelsCount,
  newTasksLevel,
  offered,
  riskMark,
  savedAnswers,
  switchesOf,
  taskHere,
  taskLevel,
  taskMark,
} from "./levels";
import {
  alsoRuns,
  confirmLabel,
  didAloneLead,
  extensionsLeave,
  type Here,
  leaves,
  levelLine,
  riskSentence,
  sandboxSentence,
  savedAnswersSwitch,
  suggested,
} from "./words";

const MAC: Here = { sandbox: false, computer: "this Mac" };
const LINUX: Here = { sandbox: true, computer: "this computer" };

describe("levels", () => {
  it("map to and from today's switches", () => {
    for (const level of ["ask_first", "edit_files", "work_alone"] as const) {
      const { quiet, askCommands } = switchesOf(level);
      expect(levelOfSwitches(quiet, askCommands)).toBe(level);
    }
    // ask_commands without quiet changes nothing.
    expect(levelOfSwitches(false, true)).toBe("ask_first");
  });

  it("read the project's level from new_tasks, else from the switches", () => {
    expect(newTasksLevel({ rules: [], quiet: true })).toBe("work_alone");
    expect(newTasksLevel({ rules: [], quiet: true, new_tasks: "edit_files" })).toBe("edit_files");
    expect(newTasksLevel({ rules: [] })).toBe("ask_first");
    // Full access as an older core stored it is Auto.
    expect(newTasksLevel({ rules: [], quiet: true, full_access: true })).toBe("auto");
    expect(newTasksLevel({ rules: [], quiet: true, full_access: true, auto: true })).toBe("auto");
    expect(newTasksLevel({ rules: [], quiet: true, full_access: true, bypass: true })).toBe("bypass");
  });

  it("keep Bypass in force wherever it is given, and offer it in the person's own folder", () => {
    expect(inForce("bypass", false, "direct")).toBe("bypass");
    expect(offered("direct", ["ask_first", "edit_files", "auto", "bypass"])).toEqual(["ask_first", "auto", "bypass"]);
  });

  it("offer Ask first, Auto and Bypass, a sandbox level only while the task has it, nothing to a research task", () => {
    const all = ["ask_first", "edit_files", "work_alone", "auto", "bypass"] as const;
    expect(offered("isolated", [...all])).toEqual(["ask_first", "auto", "bypass"]);
    expect(offered("isolated", [...all], "work_alone")).toEqual(["ask_first", "work_alone", "auto", "bypass"]);
    expect(offered("direct", [...all])).toEqual(["ask_first", "auto", "bypass"]);
    expect(offered("direct", ["ask_first", "edit_files"])).toEqual(["ask_first"]);
    expect(offered("research", [...all])).toEqual([]);
  });

  it("show Edit files and Work alone as Auto where the core does not offer them", () => {
    const mac = ["ask_first", "auto", "bypass"] as const;
    expect(asRun("work_alone", [...mac])).toBe("auto");
    expect(asRun("edit_files", [...mac])).toBe("auto");
    expect(asRun("ask_first", [...mac])).toBe("ask_first");
    expect(asRun("work_alone", ["ask_first", "work_alone", "auto"])).toBe("work_alone");
  });

  it("ask as Ask first where levels do not count", () => {
    expect(levelsCount(MAC, false)).toBe(false);
    expect(levelsCount(MAC, true)).toBe(true);
    expect(levelsCount(LINUX, false)).toBe(true);
    expect(inForce("work_alone", false)).toBe("ask_first");
    expect(inForce("edit_files", true)).toBe("edit_files");
    expect(taskLevel({ access: "work_alone" }, "ask_first")).toBe("work_alone");
    expect(taskLevel({}, "edit_files")).toBe("edit_files");
    // In the person's own folder edits and commands ask below Auto.
    expect(inForce("work_alone", true, "direct")).toBe("ask_first");
  });

  it("judge a task by its own sandbox once it reported", () => {
    const report = { name: "bubblewrap", gaps: [], network: "proxy" } as NonNullable<SessionInfo["sandbox"]>;
    expect(taskHere(LINUX, { sandbox: null, sandbox_reported: false })).toEqual(LINUX);
    expect(taskHere(LINUX, { sandbox: null, sandbox_reported: true }).sandbox).toBe(false);
    expect(taskHere(LINUX, { sandbox: { ...report, network: "open" }, sandbox_reported: true }).sandbox).toBe(false);
    expect(taskHere(LINUX, { sandbox: report, sandbox_reported: true }).sandbox).toBe(true);
    expect(taskHere(MAC, { sandbox: report, sandbox_reported: true }).sandbox).toBe(false);
  });

  it("name the computer from the setup check", () => {
    expect(hereOf({ state: "available", name: "bubblewrap", gaps: [], quiet: true })).toEqual(LINUX);
    expect(hereOf({ state: "available", name: "seatbelt", gaps: [], quiet: false }).sandbox).toBe(false);
    expect(hereOf({ state: "unavailable", reason: "The macOS sandbox has not been tested yet." })).toEqual(MAC);
  });

  it("mark a task without a sandbox or with an open network", () => {
    const report = { name: "bubblewrap", gaps: [], network: "proxy" } as NonNullable<SessionInfo["sandbox"]>;
    expect(riskMark({ sandbox: null, sandbox_reported: true })).toBe("No sandbox");
    // The task's chip says only what differs between tasks.
    expect(taskMark({ sandbox: null, sandbox_reported: true })).toBeNull();
    expect(taskMark({ sandbox: { network: "open" }, sandbox_reported: true } as never)).toBe("Network open");
    expect(riskMark({ sandbox: null, sandbox_reported: false })).toBeNull();
    expect(riskMark({ sandbox: { ...report, network: "open" }, sandbox_reported: true })).toBe("Network open");
    expect(riskMark({ sandbox: report, sandbox_reported: true })).toBeNull();
  });
});

describe("words", () => {
  it("say both variants of the sandbox line and the defaults", () => {
    expect(sandboxSentence(LINUX, "work_alone")).toMatch(/^Agents here run in a sandbox/);
    // The agent itself runs outside it at Auto and Bypass.
    expect(sandboxSentence(LINUX, "auto")).toBeNull();
    expect(sandboxSentence(LINUX, "bypass")).toBeNull();
    expect(sandboxSentence(MAC, "auto")).toBe(
      "This Mac has no sandbox. Ovra cannot limit what a command does once it runs.",
    );
    expect(suggested(MAC)).toBe("Suggested on this Mac");
    expect(levelLine("ask_first", MAC, true)).toBe("Reads freely. Asks before changes.");
    expect(levelLine("ask_first", MAC, false)).toBe("Asks before every change.");
    expect(levelLine("work_alone", LINUX, true)).toBe("Edits a copy and runs commands.");
    expect(levelLine("work_alone", MAC, true)).toBe("Edits a copy and runs commands that only read.");
  });

  it("ask for a second press only where a level loosens what no sandbox limits", () => {
    expect(riskSentence("ask_first", MAC, false)).toBeNull();
    expect(riskSentence("edit_files", LINUX, false)).toBeNull();
    expect(riskSentence("edit_files", MAC, true)).toBeNull();
    expect(riskSentence("edit_files", MAC, false)).toMatch(/levels work only after you say yes/);
    expect(riskSentence("work_alone", LINUX, false)).toBeNull();
    expect(riskSentence("work_alone", MAC, true)).toMatch(
      /^This Mac has no sandbox\. Ovra cannot limit what a command does/,
    );
    expect(riskSentence("auto", MAC, true)).not.toMatch(/sandbox/);
    // A task in the person's own folder has no copy, and nothing to Discard.
    expect(riskSentence("auto", MAC, true, true)).toMatch(/There is no copy to discard\.$/);
    expect(riskSentence("auto", MAC, true)).not.toMatch(/discard/);
    // Auto keeps its commands in the sandbox where it works; Bypass leaves it.
    expect(riskSentence("auto", LINUX, true)).not.toMatch(/sandbox/);
    expect(riskSentence("bypass", LINUX, true)).toMatch(/Its commands run outside the sandbox\.$/);
  });

  it("name the confirm button short and say the waiting work it runs beside it", () => {
    expect(confirmLabel("work_alone")).toBe("Use Work alone");
    expect(confirmLabel("auto")).toBe("Use Auto");
    expect(alsoRuns({ count: 0, commands: true })).toBeNull();
    expect(alsoRuns({ count: 1, commands: true })).toBe("The 1 waiting command then runs.");
    expect(alsoRuns({ count: 2, commands: false })).toBe("The 2 waiting requests then run.");
  });

  it("say what leaves the computer, with what a sandbox does and does not keep in", () => {
    const sites = (here: typeof MAC) => leaves(here).find((row) => row.title === "Sites")?.line;
    expect(sites(LINUX)).toBe(
      "Agents' commands reach only the sites under Network and the agent's company. Ovra refuses the rest and logs it. A task at Auto or Bypass can reach any site.",
    );
    expect(sites(MAC)).toBe("This Mac has no sandbox, so an agent's command can reach any site.");
  });

  it("list each background extension on here with its hosts and events", () => {
    const row: ExtRow = {
      id: "acme.time",
      name: "Time",
      version: "1",
      description: "",
      sentences: [],
      on: true,
      off_here: false,
      state: "ready",
      needs_sandbox: false,
      unsandboxed: false,
    };
    expect(
      extensionsLeave([
        { ...row, background: { events: ["file.saved", "task.ended"], hosts: ["api.wakatime.com"] } },
        { ...row, id: "acme.quiet", name: "Quiet", background: { events: ["task.started"], hosts: [] } },
        { ...row, id: "acme.off", name: "Off", on: false, background: { events: ["task.started"], hosts: [] } },
        { ...row, id: "acme.csv", name: "CSV" },
        // Where no sandbox holds it: by the person's choice it can reach any site, else nothing runs.
        {
          ...row,
          id: "acme.bare",
          name: "Bare",
          needs_sandbox: true,
          unsandboxed: true,
          background: { events: ["file.saved"], hosts: ["api.wakatime.com"] },
        },
        {
          ...row,
          id: "acme.held",
          name: "Held",
          needs_sandbox: true,
          background: { events: ["file.saved"], hosts: [] },
        },
      ]),
    ).toEqual([
      {
        title: "Extension Time",
        line: "Sends what happened to api.wakatime.com when you save a file or when a task ends.",
      },
      { title: "Extension Quiet", line: "Gets what happened when a task starts. In the sandbox it reaches no site." },
      {
        title: "Extension Bare",
        line: "Gets what happened when you save a file. Without the sandbox it can reach any site.",
      },
    ]);
  });

  it("say what saved answers do", () => {
    expect(savedAnswersSwitch(MAC, false, 0)).toMatch(/Always allow first asks you to turn this on/);
    expect(savedAnswersSwitch(MAC, false, 2)).toMatch(
      /^Off\. In tasks without a sandbox, the 2 saved answers below ask again until you turn this on; tasks in a sandbox that limits the network use them\. If you turn it on, .* on this Mac Ovra cannot limit what they do\.$/,
    );
    expect(savedAnswersSwitch(MAC, true, 2)).toMatch(/This Mac has no sandbox/);
  });
});

describe("saved answers", () => {
  it("list Always allow rules newest first, prefix rules named", () => {
    const rules = [
      { tool: "Bash", match: "cargo test", action: "auto", from_approval: true, added_ms: Date.UTC(2026, 10, 20, 12) },
      {
        tool: "Bash",
        match: "npm run lint",
        action: "auto",
        exact: true,
        from_approval: true,
        added_ms: Date.UTC(2026, 10, 28, 12),
      },
      { tool: "Bash", match: "rm", action: "deny" },
      { tool: "Edit", match: "docs/**", action: "auto" },
    ] as const;
    const saved = savedAnswers([...rules]);
    expect(saved.map((s) => [s.text, s.prefix, s.index])).toEqual([
      ["npm run lint", false, 1],
      ["cargo test", true, 0],
    ]);
    expect(saved[0]?.since).toBe("28 November");
  });
});

describe("what it did without asking", () => {
  it("lists the calls a rule or the level allowed, newest first, with why", () => {
    const call = (seq: number, allowed: boolean, by: DecidedBy): AuditEntry => ({
      seq,
      at_ms: 0,
      project: "p1",
      session: "s1",
      event: {
        kind: "tool_decided",
        tool: "Bash",
        input: { kind: "json", text: '{"command":"cargo test"}' },
        allowed,
        by,
      },
    });
    const rows = didAlone([
      call(1, true, { kind: "policy", rule: "quiet mode" }),
      call(2, true, { kind: "person" }),
      call(3, false, { kind: "policy", rule: "Bash(rm)" }),
      call(4, true, { kind: "policy", rule: "Bash(cargo test)" }),
      call(4, true, { kind: "policy", rule: "Bash(cargo test)" }),
      call(5, true, { kind: "policy", rule: "ReadFolder(/Users/me/docs)" }),
    ]);
    expect(rows.map((r) => [r.seq, r.verb, r.input, r.why])).toEqual([
      [5, "Ran", "cargo test", "Your folder rule: /Users/me/docs"],
      [4, "Ran", "cargo test", "Your rule: Bash(cargo test)"],
      [1, "Ran", "cargo test", "Its access level allows this"],
    ]);
    // Ovra's own rules at Auto are not a rule the person wrote.
    expect(didAlone([call(6, true, { kind: "policy", rule: "full access" })])[0]?.why).toBe("Allowed by Auto");
    expect(didAlone([call(7, true, { kind: "policy", rule: "bypass" })])[0]?.why).toBe("Allowed by Bypass");
    const prefix = { tool: "Bash", match: "cargo test", action: "auto", from_approval: true } as const;
    expect(didAlone([call(4, true, { kind: "policy", rule: "Bash(cargo test)" })], [prefix])[0]?.why).toBe(
      "Your prefix rule: anything that starts with cargo test",
    );
    expect(
      didAlone([call(4, true, { kind: "policy", rule: "Bash(cargo test)" })], [{ ...prefix, exact: true }])[0]?.why,
    ).toBe("Your saved answer: cargo test");
    expect(didAloneLead(rows.length, false)).toBe("3 steps it took without asking you.");
    expect(didAloneLead(0, false)).toBe("It has not done anything without asking you.");
    expect(didAloneLead(rows.length, true)).toMatch(/^The latest 3 steps .* Older ones are in the activity log\.$/);
  });

  it("says each call as a verb and a short time", () => {
    const at = (seq: number, rule: string, tool: string, atMs: number): AuditEntry => ({
      seq,
      at_ms: atMs,
      project: "p1",
      session: "s1",
      event: {
        kind: "tool_decided",
        tool,
        input: { kind: "json", text: '{"command":"ls","file_path":"a.ts","pattern":"*.ts"}' },
        allowed: true,
        by: { kind: "policy", rule },
      },
    });
    const now = new Date(2026, 11, 2, 15, 0).getTime();
    const rows = didAlone(
      [
        at(1, "full access", "Glob", new Date(2026, 11, 1, 9, 5).getTime()),
        at(2, "quiet mode", "Write", new Date(2026, 11, 2, 14, 30).getTime()),
        at(3, "full access", "Bash", new Date(2026, 11, 2, 14, 35).getTime()),
      ],
      [],
      now,
    );
    expect(rows.map((r) => `${r.verb} ${r.at}`)).toEqual(["Ran 14:35", "Wrote 14:30", "Searched 1 Dec 09:05"]);
    expect(verbOf("mcp__ovra__request_review")).toBe("Used");
    expect(callLine("mcp__ovra__request_review", "Done")).toBe("Ovra: request review: Done");
  });
});
