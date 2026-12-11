import { expect, describe as group, it } from "vitest";
import type { Request, SessionInfo } from "../lib/protocol";
import type { SettingsChange } from "../lib/protocol/board";
import { CoreError, type Transport } from "../lib/transport";
import { FakePolicyCore } from "../policy/fake-policy";
import {
  AppliedSome,
  appliedAnswer,
  apply,
  describe,
  onceTitle,
  onceWhy,
  phoneApplies,
  skillDescription,
} from "./changes";

const SANDBOX = { sandbox: true, computer: "this computer" };
const session = {
  id: "s1",
  project: "p1",
  access: "edit_files",
  model: "opus",
  effort: "high",
} as unknown as SessionInfo;

group("a settings request", () => {
  it("says each change in Settings' words, and only what loosens security in red", () => {
    const now = { session, newTasks: "work_alone" as const, here: SANDBOX };
    const lines = (
      [
        { key: "task_access", level: "work_alone" },
        { key: "task_access", level: "ask_first" },
        { key: "new_tasks_access", level: "edit_files" },
        { key: "rule", rule: { tool: "Bash", match: "npm test", action: "auto" } },
        { key: "rule", rule: { tool: "Bash", match: "rm", action: "deny" } },
        { key: "site", site: { host: "registry.npmjs.org" } },
        { key: "model", model: "sonnet" },
        { key: "effort", effort: "low" },
        { key: "agent_limit", limit: 4 },
        { key: "server", server: { name: "web", command: ["pnpm", "dev"], cwd: "ui", port: 5173 } },
        { key: "folder", path: "/data/sets" },
        { key: "folder", path: "/data/out", write: true },
      ] as SettingsChange[]
    ).map((c) => describe(c, now));
    expect(describe({ key: "task_access", level: "edit_files" }, now).text).toBe("This task's access: Edit files");
    expect(lines.map((l) => `${l.text}${l.risk ? " [red]" : ""}`)).toEqual([
      "This task's access: Edit files → Work alone [red]",
      "This task's access: Edit files → Ask first",
      "Access of new tasks: Edit files",
      "Rule: Bash(npm test) auto [red]",
      "Rule: Bash(rm) deny",
      // A site goes to the asking task's browser alone; the whole project is the card's second choice.
      "Network: allow registry.npmjs.org in this task's browser",
      "This task's model: Sonnet",
      "This task's effort: Low",
      "Agents at once: 4",
      "Dev server web: pnpm dev in ui, port 5173 [red]",
      "Let this task read /data/sets",
      "Let this task change /data/out [red]",
    ]);
    // Without a sandbox, a looser level says what its menu says.
    const bare = describe(
      { key: "task_access", level: "work_alone" },
      { ...now, here: { sandbox: false, computer: "this Mac" } },
    );
    expect(bare.risk).toContain("no sandbox");
    const wide = describe({ key: "site", site: { host: "example.com", port: 443 } }, now, true);
    expect([wide.text, wide.risk]).toEqual([
      "Network: allow example.com:443",
      "Commands in every task of this project can then reach it.",
    ]);
    expect(describe({ key: "task_access", level: "bypass" }, now).risk).toContain("Nothing asks");
    // A call Claude's check stopped: the answer is the person's approval of that exact action.
    const once = describe({ key: "once", action: "git push --force", reason: "Force push" }, now);
    expect(appliedAnswer([once])).toBe("Applied: I approve this exact action: `git push --force`.");
    expect(once.text).toBe("Run a command");
    expect(once.risk).toBe("Claude's safety check paused it: Force push. Either way, the task goes on.");
    expect(describe({ key: "task_access", level: "auto" }, now).risk).toContain("Claude's check");
    const auto = { ...now, session: { access: "auto" as const } };
    expect(describe({ key: "task_access", level: "work_alone" }, auto).risk).toBeNull();
    expect(appliedAnswer(lines.slice(6, 8))).toBe("Applied: This task's model: Sonnet; This task's effort: Low.");
  });

  it("says a step Claude's check stopped in plain words: the agent's own summary, and a tag as a reason", () => {
    const server = "cd site && (python3 -m http.server 8765 &) && curl -s localhost:8765";
    expect(onceTitle({ action: server, summary: "Start a local web server and read the page" })).toBe(
      "Start a local web server and read the page",
    );
    expect(onceTitle({ action: server })).toBe("Run a command");
    expect(onceTitle({ action: 'WebFetch {"url":"https://example.com"}' })).toBe("Use WebFetch");
    expect(onceTitle({ action: 'mcp__ovra__spawn_agent {"name":"pins"}' })).toBe("Start a part of this task");
    expect(onceTitle({ action: "mcp__ovra__start_task" })).toBe("Start a task in another project");
    expect(onceTitle({ action: "mcp__ovra__new_tool" })).toBe("Use new tool");
    expect(onceWhy("[Undermining Oversight]")).toBe(
      "Claude's safety check paused it: it could get around the checks that watch what agents do. Either way, the task goes on.",
    );
    expect(onceWhy("[Data Exfiltration] sends .env out")).toContain("send your data off this computer");
    expect(onceWhy("[Something New]")).toContain("paused it: it looked risky.");
    expect(onceWhy("")).toBe("Claude's safety check paused it. Either way, the task goes on.");
  });

  it("makes the changes with Settings' own methods, in order, and stops at the first refusal", async () => {
    const policy = new FakePolicyCore();
    policy.rules.set("p1", []);
    const sent: Request[] = [];
    let hosts = [{ host: "docs.rs" }];
    const transport = {
      call: ((request: Request): Promise<unknown> => {
        if (request.method.startsWith("policy.")) return policy.call(request);
        sent.push(request);
        if (request.method === "netproxy.get_allowlist")
          return Promise.resolve({
            type: "netproxy.allowlist",
            data: { base: { hosts: [] }, project: { hosts }, broad: [] },
          });
        if (request.method === "netproxy.set_allowlist") {
          hosts = request.params.allowlist.hosts;
          return Promise.resolve({
            type: "netproxy.allowlist",
            data: { base: { hosts: [] }, project: { hosts }, broad: [] },
          });
        }
        if (request.method === "agents.set_limit")
          return Promise.reject(new CoreError({ code: "bad_request", message: "out of range" }));
        return Promise.resolve({ type: "ok" });
      }) as unknown as Transport["call"],
      onEvent: (listener) => policy.onEvent(listener),
    } as Transport;
    const changes: SettingsChange[] = [
      { key: "task_access", level: "work_alone" },
      { key: "rule", rule: { tool: "Bash", match: "npm test", action: "auto" } },
      { key: "site", site: { host: "registry.npmjs.org" } },
      { key: "model", model: "sonnet" },
      { key: "folder", path: "/data/sets" },
      { key: "agent_limit", limit: 4 },
      { key: "effort", effort: "low" },
    ];
    const refused = await apply(transport, session, changes).catch((err: unknown) => err);
    expect(refused).toBeInstanceOf(AppliedSome);
    expect((refused as AppliedSome).made).toBe(5);
    const browser = sent.find((r) => r.method === "browser.allow_site");
    expect(browser?.params).toEqual({ session: "s1", site: { host: "registry.npmjs.org" } });
    expect((refused as AppliedSome).message).toBe("out of range");
    expect(sent.map((r) => r.method)).toEqual([
      "agents.set_access",
      "browser.allow_site",
      "agents.set_level",
      "agents.grant",
      "agents.set_limit",
    ]);
    const grant = sent.find((r) => r.method === "agents.grant");
    expect(grant?.params).toEqual({ session: "s1", path: "/data/sets", write: false });
    expect(policy.rules.get("p1")).toEqual([{ tool: "Bash", match: "npm test", action: "auto" }]);
    // Only the whole project's choice touches its list.
    expect(hosts).toEqual([{ host: "docs.rs" }]);
    await apply(transport, session, [{ key: "site", site: { host: "registry.npmjs.org" } }], true);
    expect(hosts).toEqual([{ host: "docs.rs" }, { host: "registry.npmjs.org" }]);
    // A site the agent's commands need goes on the project's list on Apply itself.
    await apply(transport, session, [{ key: "site", site: { host: "pypi.org" }, commands: true }]);
    expect(hosts.map((h) => h.host)).toEqual(["docs.rs", "registry.npmjs.org", "pypi.org"]);
    // The model changes; the task's effort stays.
    const level = sent.find((r) => r.method === "agents.set_level");
    expect(level?.params).toEqual({ session: "s1", level: { model: "sonnet", effort: "high", context: undefined } });
  });

  it("grants each item of an agreement: folders, the browser's sites, Ovra tools and pushes", async () => {
    const sent: Request[] = [];
    const transport = {
      call: ((request: Request): Promise<unknown> => {
        sent.push(request);
        return Promise.resolve({ type: "ok" });
      }) as unknown as Transport["call"],
      onEvent: () => () => {},
    } as unknown as Transport;
    const agreement: SettingsChange[] = [
      { key: "folder", path: "/opt/sdk" },
      { key: "site", site: { host: "docs.rs" } },
      { key: "ovra_tool", name: "simulator_launch" },
      { key: "push_branch" },
    ];
    const now = { session, newTasks: null, here: SANDBOX };
    expect(agreement.map((c) => `${describe(c, now).text}${describe(c, now).risk ? " [red]" : ""}`)).toEqual([
      "Let this task read /opt/sdk",
      "Network: allow docs.rs in this task's browser",
      "Launch its build in the simulator without asking [red]",
      "Push its agents' own branches without asking [red]",
    ]);
    await apply(transport, session, agreement);
    expect(sent.map((r) => [r.method, "params" in r ? r.params : null])).toEqual([
      ["agents.grant", { session: "s1", path: "/opt/sdk", write: false }],
      ["browser.allow_site", { session: "s1", site: { host: "docs.rs" } }],
      ["agents.agree", { session: "s1", item: { key: "ovra_tool", name: "simulator_launch" } }],
      ["agents.agree", { session: "s1", item: { key: "push_branch" } }],
    ]);
  });

  it("never makes Auto or Bypass the level of new tasks", async () => {
    const transport = { call: () => Promise.resolve({ type: "ok" }), onEvent: () => () => {} } as unknown as Transport;
    const refused = await apply(transport, session, [{ key: "new_tasks_access", level: "bypass" }]).catch(
      (err: unknown) => err,
    );
    expect((refused as AppliedSome).made).toBe(0);
  });

  it("adds a dev server to the project's servers file, after what is there", async () => {
    const written: Request[] = [];
    const transport = {
      call: ((request: Request): Promise<unknown> => {
        if (request.method === "fs.read_file")
          return Promise.resolve({
            type: "fs.file",
            data: {
              body: { kind: "text", text: '{"servers": [{"name": "api", "command": ["x"], "port": 8080}]}' },
              mtime_ms: 7,
            },
          });
        written.push(request);
        return Promise.resolve({ type: "ok" });
      }) as unknown as Transport["call"],
      onEvent: () => () => {},
    } as Transport;
    const server = { name: "web", command: ["pnpm", "dev"], port: 5173 };
    await apply(transport, session, [{ key: "server", server }]);
    const [write] = written;
    if (write?.method !== "fs.write_file") throw new Error(`unexpected ${write?.method}`);
    expect(written).toHaveLength(1);
    const params = write.params;
    expect([params.project, params.path, params.expected_mtime_ms]).toEqual(["p1", ".ovra/servers.json", 7]);
    expect(JSON.parse(params.text).servers.map((s: { name: string }) => s.name)).toEqual(["api", "web"]);
    // A name or port the file has already is refused, and nothing is written.
    for (const clash of [
      { name: "api", command: ["x"], port: 9000 },
      { name: "docs", command: ["x"], port: 8080 },
    ]) {
      const refused = await apply(transport, session, [{ key: "server", server: clash }]).catch((e: unknown) => e);
      expect((refused as AppliedSome).made).toBe(0);
    }
    expect(written).toHaveLength(1);
    // Where an argument ends is plain on the card.
    const blurred = describe(
      { key: "server", server: { name: "web", command: ["pnpm", "dev --host 0.0.0.0", "a\u00a0b"], port: 5173 } },
      { session, newTasks: null, here: SANDBOX },
    );
    expect(blurred.text).toBe('Dev server web: pnpm "dev --host 0.0.0.0" "a\u00a0b", port 5173');
  });

  it("saves a skill in the person's own Claude folder only as a new one, never from the phone", async () => {
    const sent: Request[] = [];
    const transport = {
      call: ((request: Request): Promise<unknown> => {
        sent.push(request);
        return Promise.resolve({ type: "catalog.written", data: { mtime_ms: 9 } });
      }) as unknown as Transport["call"],
      onEvent: () => () => {},
    } as unknown as Transport;
    const text = '---\nname: teamspace-api\ndescription: "Call the Teamspace API"\n---\nUse $TEAMSPACE_TOKEN.';
    const change: SettingsChange = { key: "personal_skill", name: "teamspace-api", text };
    const line = describe(change, { session, newTasks: null, here: SANDBOX });
    expect([line.text, line.risk !== null, line.answer]).toEqual([
      "Save skill teamspace-api for all your projects: Call the Teamspace API",
      true,
      "Saved skill teamspace-api in your own Claude folder",
    ]);
    expect(skillDescription("---\ndescription: >\n  x\n---\n")).toBeNull();
    await apply(transport, session, [change]);
    expect(sent.map((r) => [r.method, "params" in r ? r.params : null])).toEqual([
      [
        "catalog.write_personal",
        { project: "p1", path: "skills/teamspace-api/SKILL.md", text, expected_mtime_ms: null, create: true },
      ],
    ]);
    expect(phoneApplies(change, true)).toBe(false);
    // One already there is refused by the core: nothing is applied, so the card never answers "Applied:".
    const taken = {
      call: (() => Promise.reject(new CoreError({ code: "conflict", message: "already exists" }))) as Transport["call"],
      onEvent: () => () => {},
    } as unknown as Transport;
    const refused = await apply(taken, session, [change]).catch((e: unknown) => e);
    expect([(refused as AppliedSome).made, (refused as AppliedSome).message]).toEqual([0, "already exists"]);
  });
});
