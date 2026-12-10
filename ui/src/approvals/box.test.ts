import { expect, it } from "vitest";
import type { PermissionRequest } from "../lib/protocol";
import { siteKey } from "../needs/queue";
import { toolAsk } from "../needs/rows";
import {
  type Asked,
  allowLabel,
  alwaysOffer,
  boxText,
  identical,
  optInLabel,
  optInLine,
  refusedLine,
  resultText,
  sameRule,
  savedText,
  uncontainedLine,
  whereShown,
} from "./box";
import { claudeCall } from "./claude-calls";
import { KEY_TOOL, RUN_BUILD_TOOL, START_TASK_TOOL, USE_SIMULATOR_TOOL } from "./describe";

const tool = (name: string, input: unknown, extra: Partial<PermissionRequest> = {}) => ({
  kind: "tool" as const,
  request: {
    id: "q1",
    session: "s1",
    project: "p1",
    tool: name,
    input,
    call: claudeCall(name, input),
    title: null,
    ...extra,
  },
});

it("shows a command whole, the agent's words as its claim and why it asks", () => {
  const long = `cargo test ${"--flag ".repeat(30)}`.trim();
  const asked = tool(
    "Bash",
    { command: long, description: "Runs the tests" },
    { reason: { text: "This command requires approval" } },
  );
  expect(boxText(asked)).toEqual({
    head: "Wants to run a command",
    past: "Wanted to run a command",
    code: long,
    says: "Runs the tests",
    why: "This command requires approval",
    plain: "",
    brief: "",
    note: "",
  });
  // Allow once says nothing after it: the command shows in the conversation, nothing to undo.
  expect([allowLabel(asked), resultText("allow", asked)]).toEqual(["Allow once", ""]);
});

it("shows an edit as its file and lines, and never puts Ovra's words in the agent's mouth", () => {
  const asked = tool("Edit", { file_path: "/demo/a.ts", old_string: "a", new_string: "b", replace_all: true });
  const text = boxText(asked);
  expect(text.head).toBe("Wants to change a file");
  expect(text.code).toBe("/demo/a.ts\n- a\n+ b\nReplaces every match in the file.");
  expect(text.says).toBe("");
  expect(resultText("deny", asked)).toBe("");
});

it("says that a key, once allowed, holds for the task, and names the site a browser may open", () => {
  const key = tool(KEY_TOOL, { key: "GITHUB_TOKEN", host: "api.github.com" });
  expect([boxText(key).head, allowLabel(key), resultText("allow", key)]).toEqual([
    "Wants to use one of your keys",
    "Allow for this task",
    "Allowed for this task.",
  ]);
  const site = { kind: "site" as const, ask: { page: "p", session: "s1", origin: "https://docs.rs" } };
  expect([boxText(site).code, allowLabel(site), resultText("allow", site)]).toEqual([
    "https://docs.rs",
    "Allow",
    "Allowed: the agent may open https://docs.rs.",
  ]);
});

it("counts the requests that would do exactly the same", () => {
  const { request } = tool("Bash", { command: "ls" });
  const other = { ...request, id: "q2", input: { command: "pwd" } };
  expect(identical([request, { ...request, id: "q3" }, other], request)).toBe(2);
});

it("offers Always allow only as the core built it, with the prefix rule named a prefix rule", () => {
  const always = { tool: "Bash", match: "cargo test -p core", action: "auto" as const, exact: true as const };
  const prefix = { tool: "Bash", match: "cargo test", action: "auto" as const };
  const asked = tool("Bash", { command: "cargo test -p core" }, { always, always_prefix: prefix });
  const offer = alwaysOffer(asked.request, "spark-api");
  expect(offer).toEqual({
    label: "Always allow exactly this command in spark-api",
    rule: always,
    prefix,
    note: "Runs whatever this project's scripts say.",
    optIn: false,
  });
  // A command rule that is not exact is never called "exactly this command".
  expect(alwaysOffer({ ...asked.request, always: prefix }, "")).toBeNull();
  if (!offer) throw new Error("no offer");
  expect(savedText(offer, false, "spark-api")).toBe(
    "Allowed and saved: exactly this command now runs in spark-api without asking.",
  );
  expect(savedText(offer, true, "spark-api")).toBe(
    'Allowed and saved as a prefix rule: anything that starts with "cargo test" now runs in spark-api without asking.',
  );
  expect(sameRule({ ...always, from_approval: true, added_ms: 5 }, always)).toBe(true);
  expect(sameRule(prefix, always)).toBe(false);

  // Refused by the core: no offer, and the line says why.
  const refused = tool("Bash", { command: "npm install" }, { always, always_refused: "installs" });
  expect(alwaysOffer(refused.request, "")).toBeNull();
  expect(refusedLine(refused.request)).toBe("Always allow is not offered for commands that install or change data.");
  // Offered only with turning saved answers on: the first press shows the risk, the result says how to undo it.
  const needs = tool("Bash", { command: "cargo test -p core" }, { always, always_needs_saved_answers: true });
  const optIn = alwaysOffer(needs.request, "spark-api");
  expect(optIn?.optIn).toBe(true);
  // Saved answers are the project's switch: the risk and the button name the project, not the computer.
  expect(optInLine("this Mac", "spark-api")).toBe(
    "This Mac has no sandbox. This turns on saved answers in spark-api: this answer and the project's other saved rules then run without asking, in every task. Ovra cannot limit what they do.",
  );
  expect(optInLabel("spark-api")).toBe("Turn on saved answers in spark-api and allow");
  expect(optInLabel("", "cargo test")).toBe(
    'Turn on saved answers in this project and allow the prefix rule "cargo test"',
  );
  if (!optIn) throw new Error("no offer");
  expect(savedText(optIn, false, "spark-api")).toBe(
    "Allowed and saved: exactly this command now runs in spark-api without asking. Saved answers are on: turn them off in Settings > Access.",
  );
  // A file outside the agent's folder is never offered, whatever the rule says.
  const outside = tool(
    "Edit",
    { file_path: "/etc/hosts", old_string: "a", new_string: "b" },
    { cwd: "/demo", always: { tool: "Edit", match: "/etc/hosts", action: "auto" } },
  );
  expect(alwaysOffer(outside.request, "")).toBeNull();
});

it("warns beside Always allow when no sandbox, or one with an open network, contains the agent", () => {
  const ran = (network: "proxy" | "open" | null) =>
    ({ sandbox: network && { network }, sandbox_reported: true }) as never;
  expect(uncontainedLine(ran(null))).toBe("No sandbox. With Always allow, this runs as you without asking.");
  expect(uncontainedLine(ran("open"))).toBe(
    "Its sandbox does not limit the network. With Always allow, this may reach any site without asking.",
  );
  expect(uncontainedLine(ran("proxy"))).toBeNull();
});

it("says a script on a page the person typed into could read it, apart from opening a site", () => {
  const ask = { page: "pg1", session: "s1", origin: "http://localhost:5173" };
  const script: Asked = { kind: "site", ask: { ...ask, script: true } };
  expect(boxText(script).head).toBe("Wants to run a script where you typed");
  expect(boxText(script).why).toBe("It could read what you typed on this page.");
  expect(resultText("allow", script)).toBe(
    "Allowed: the agent may run scripts on http://localhost:5173 for this task.",
  );
  expect(boxText({ kind: "site", ask }).head).toBe("Wants to open a site");
  expect(siteKey({ ...ask, script: true })).not.toBe(siteKey(ask));
});

it("says a task for another project in plain words first, its brief folded, and offers Always allow for that project", () => {
  const input = {
    project: "product-docs",
    root: "/w/product-docs",
    from: "equip",
    prompt: "## Why\nThe row is missing.",
    summary: "Adds the missing row to strings.csv, so the subscription screen shows it.",
  };
  const rule = {
    tool: START_TASK_TOOL,
    match: "/w/product-docs",
    action: "auto" as const,
  };
  const asked = tool(START_TASK_TOOL, input, { always: rule, cwd: "/w/equip" });
  const text = boxText(asked);
  expect([text.head, text.code, text.plain, text.brief, text.note]).toEqual([
    "Wants to start a task in product-docs",
    "",
    input.summary,
    input.prompt,
    "Works in its own copy.",
  ]);
  expect(text.past).toBe("Wanted to start a task in product-docs");
  expect([allowLabel(asked), resultText("allow", asked)]).toEqual([
    "Allow",
    "Allowed. The task works in its own copy of that project.",
  ]);
  expect(alwaysOffer(asked.request, "equip")?.label).toBe("Always allow tasks in product-docs");
});

it("takes the brief's first line when the agent gave no summary", () => {
  const prompt = "\nTask: AIDD Desk: hover cards for references.\n\n## Why\nManagers look them up by hand.";
  const text = boxText(tool(START_TASK_TOOL, { project: "aidd-desk", prompt }, { cwd: "/w/ios" }));
  expect(text.plain).toBe("AIDD Desk: hover cards for references.");
  // A bare "Task:" line says nothing: the next line does.
  const bare = boxText(tool(START_TASK_TOOL, { project: "a", prompt: "Task:\n## \nDo X" }, { cwd: "/w/ios" }));
  expect([bare.plain, bare.brief]).toEqual(["Do X", "Task:\n## \nDo X"]);
});

it("says a task for another project by its summary in Needs you and in a notification's text", () => {
  const request = tool(START_TASK_TOOL, { project: "a", prompt: "Long brief.", summary: "Adds a row." }).request;
  expect(toolAsk(request).line).toBe("Adds a row.");
});

it("says a folder not yet in Ovra opens as a project on Allow, and at what level the task works", () => {
  const input = {
    project: "backend",
    root: "/w/backend",
    from: "ios",
    prompt: "Check the API.",
    new_project: true,
    access: "auto",
  };
  const text = boxText(tool(START_TASK_TOOL, input, { cwd: "/w/ios" }));
  expect(text.head).toBe("Wants to open backend and start a task there");
  expect(text.note).toBe("/w/backend joins your projects. Works in its own copy at Auto.");
  // Not "in ios": that is the asking task's folder, not the new task's.
  expect(whereShown(tool(START_TASK_TOOL, input, { cwd: "/w/ios" }), "your folder ios", "ios")).toBe("");
  expect(whereShown(tool(USE_SIMULATOR_TOOL, {}, { call: undefined }), "your folder ios", "ios")).toBe(
    "your folder ios",
  );
});

it("names the running simulator an agent asks to use, and the build it asks to run there", () => {
  const use = tool(USE_SIMULATOR_TOOL, { device: "iPhone 16", device_id: "A1" }, { call: undefined });
  expect(boxText(use).head).toBe("Wants to use your simulator");
  expect(boxText(use).code.split("\n")[0]).toBe("Use the iPhone 16 simulator that is running");
  expect([allowLabel(use), resultText("allow", use)]).toEqual([
    "Allow",
    "Allowed: this project's agents use it while it runs.",
  ]);
  const run = tool(RUN_BUILD_TOOL, {}, { call: undefined });
  expect(boxText(run).head).toBe("Wants to run its build in the simulator");
  expect(allowLabel(run)).toBe("Allow for this task");
});

it("offers another MCP server's tool, or every tool of that server", () => {
  const always = { tool: "mcp__xcode__DeviceInteractionStartSession", action: "auto" as const };
  const server = { tool: "mcp__xcode", action: "auto" as const };
  const asked = tool(
    "mcp__xcode__DeviceInteractionStartSession",
    { deviceIdentifier: "B8B3" },
    {
      always,
      always_prefix: server,
    },
  );
  const offer = alwaysOffer(asked.request, "equip_iOS");
  expect(offer).toEqual({
    label: "Always allow this tool in equip_iOS",
    rule: always,
    prefix: server,
    note: "",
    optIn: false,
    menu: {
      exact: "Exactly this tool",
      wider: "Every Xcode tool",
      hint: "Also the other tools Xcode has, now and later.",
    },
  });
  if (!offer) throw new Error("no offer");
  expect(savedText(offer, false, "equip_iOS")).toBe(
    "Allowed and saved: this tool now runs in equip_iOS without asking.",
  );
  expect(savedText(offer, true, "equip_iOS")).toBe(
    "Allowed and saved: every Xcode tool now runs in equip_iOS without asking.",
  );
  // Ovra's own tools never get one.
  const own = tool("mcp__ovra__spawn_agent", {}, { always: { tool: "mcp__ovra__spawn_agent", action: "auto" } });
  expect(alwaysOffer(own.request, "")).toBeNull();
});
