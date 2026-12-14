import { describe, expect, it, vi } from "vitest";
import { ContextDrafts } from "../agents/context.svelte";
import { FakeAgentCore } from "../agents/fake-core";
import { AgentSessions } from "../agents/sessions.svelte";
import { Accounts } from "../agents/setup/claude-accounts.svelte";
import { CoreError } from "../lib/transport";
import { Composer } from "./new-task.svelte";

function setup() {
  const core = new FakeAgentCore();
  const accounts = new Accounts(core);
  const prefs = { planFirst: true, attempts: true, multiRepo: true };
  const extras = { prefs, startable: () => ["gemini" as const] };
  const sessions = new AgentSessions(core);
  const composer = new Composer(sessions, accounts, new ContextDrafts(core), () => "p1", extras);
  return { core, accounts, composer, prefs, sessions };
}

describe("the Coordinator field", () => {
  it("starts a task through the Coordinator by default, then is empty and remembers what it started", async () => {
    const { core, composer } = setup();
    composer.text = "Add a health check endpoint\nwith a test";
    const id = await composer.start();
    expect(core.sent("orchestration.start")[0]?.params).toMatchObject({
      project: "p1",
      prompt: "Add a health check endpoint\nwith a test",
    });
    expect(core.sent("orchestration.start")[0]?.params.solo).toBeUndefined();
    expect(id).not.toBeNull();
    expect(composer.text).toBe("");
    expect(composer.started).toEqual({ id, title: "Add a health check endpoint" });
  });

  it("keeps what is typed while a task starts as the next one, and gives a refused text back above it", async () => {
    const { core, composer } = setup();
    composer.text = "Fix the login redirect";
    const first = composer.start();
    composer.text = "Write rel";
    await first;
    expect(core.sent("orchestration.start")[0]?.params.prompt).toBe("Fix the login redirect");
    expect(composer.text).toBe("Write rel");

    const call = core.call.bind(core);
    core.call = (async (request: Parameters<typeof call>[0]) => {
      if (request.method === "orchestration.start") throw new CoreError({ code: "conflict", message: "no" });
      return call(request);
    }) as typeof core.call;
    composer.text = "Rename utils";
    const refused = composer.start();
    composer.text = "Add tests";
    await refused;
    expect(composer.text).toBe("Rename utils\nAdd tests");
  });

  it("tells the Coordinator, which answers or starts the task; another way still joins its conversation", async () => {
    const { core, composer } = setup();
    composer.fromCoordinator = true;
    composer.text = "Which branch are we on?";
    expect(await composer.start()).toBe("");
    expect([composer.started, core.sent("coordinator.send").map((c) => c.params.text)]).toEqual([
      null,
      ["Which branch are we on?"],
    ]);
    // The answer comes from the account the box shows.
    composer.account = "work";
    composer.text = "Is it signed in?";
    await composer.start();
    expect(core.sent("coordinator.send").map((c) => c.params.account)).toEqual([undefined, "work"]);
    composer.text = "Fix the typo again";
    await composer.start({ task: true });
    composer.agent = "gemini";
    composer.text = "Fix the other typo";
    await composer.start();
    expect(core.sent("orchestration.start").map((c) => c.params.from_coordinator)).toEqual([true, true]);
  });

  it("takes a handed-over text and how it runs, and drops what was chosen before", () => {
    const { composer } = setup();
    composer.agent = "gemini";
    composer.tries = 3;
    composer.repos = ["p2"];
    composer.take({ text: "Research found:\n\nTask: ", how: "coordinator", account: "work" });
    expect([composer.text, composer.runs, composer.agent, composer.account, composer.tries, composer.repos]).toEqual([
      "Research found:\n\nTask: ",
      "coordinator",
      "claude",
      "work",
      1,
      [],
    ]);
  });

  it("takes a task's effort and chips when it is started again, in place of the chips before", async () => {
    const core = new FakeAgentCore();
    const drafts = new ContextDrafts(core);
    const composer = new Composer(new AgentSessions(core), new Accounts(core), drafts, () => "p1", {
      prefs: { planFirst: false, attempts: false, multiRepo: false },
      startable: () => [],
    });
    await drafts.add("p1", composer.target, { kind: "file", path: "old.ts" });
    composer.take({ text: "Fix it", how: "solo", effort: "high", context: [{ kind: "file", path: "src/a.ts" }] });
    await vi.waitFor(() =>
      expect(drafts.items(composer.target).map((i) => i.kind === "file" && i.path)).toEqual(["src/a.ts"]),
    );
    expect([composer.effort, composer.how]).toEqual(["high", "solo"]);
  });

  it("runs another agent alone in a copy, since only Claude coordinates", async () => {
    const { core, composer } = setup();
    composer.agent = "gemini";
    composer.text = "Fix the typo";
    expect(composer.runs).toBe("solo");
    await composer.start();
    expect(core.sent("orchestration.start")[0]?.params).toMatchObject({ solo: true, agent: "gemini" });
  });

  it("works in the person's folder or reads only when asked, with a plan first where it applies", async () => {
    const { core, composer } = setup();
    composer.how = "folder";
    composer.plan = true;
    composer.text = "Rename the flag";
    await composer.start();
    // Chosen for one task: the next one goes to a copy through the Coordinator again.
    expect(composer.how).toBe("coordinator");
    composer.how = "research";
    composer.text = "How does sync work?";
    await composer.start();
    expect(core.sent("agents.start").map((c) => [c.params.mode, c.params.plan_first ?? false])).toEqual([
      ["direct", true],
      ["research", false],
    ]);
    expect(composer.how).toBe("coordinator");
  });

  it("says why it cannot start, with one way on, and does not send", async () => {
    const { core, accounts, composer } = setup();
    core.setup = { ...core.setup, state: { state: "signed_out" } };
    core.accounts = core.accounts.map((a) => ({ ...a, setup: { ...core.setup } }));
    await accounts.load("p1");
    composer.text = "Anything";
    expect(composer.blocker?.action).toEqual({ label: "Sign in", signIn: "default" });
    expect(composer.canStart).toBe(false);
    expect(await composer.start()).toBeNull();
    expect(core.sent("orchestration.start")).toEqual([]);
  });

  it("offers signing the chosen account back in first, and the signed-in account only beside it", async () => {
    const { core, accounts, composer } = setup();
    const out = { ...core.setup, state: { state: "signed_out" as const } };
    core.accounts = [
      { account: { provider: "claude", id: "default", name: "Default", config_dir: null }, setup: out },
      {
        account: { provider: "claude", id: "work", name: "Work", config_dir: "/home/me/.claude-work" },
        setup: core.setup,
      },
    ];
    await accounts.load("p1");
    composer.text = "Anything";
    expect(composer.blocker).toEqual({
      text: "Default is signed out.",
      action: { label: "Sign in", signIn: "default" },
      instead: { label: "Use Work", account: "work" },
    });
    await composer.useAccount("work");
    expect([composer.blocker, accounts.projectAccount, core.defaultAccount]).toEqual([null, "work", "work"]);
    expect(composer.canStart).toBe(true);
    // Every project, not only this one: another starts with Work too.
    await accounts.load("p2");
    expect(accounts.projectAccount).toBe("work");
  });

  it("never offers switching in place of Sign in, whichever account is signed out", async () => {
    // The whole class: for every signed-out state and every mix of other accounts, Sign in for the chosen one leads.
    for (const state of ["signed_out", "signed_out_in_sandbox"] as const) {
      for (const othersReady of [false, true]) {
        const { core, accounts, composer } = setup();
        const out = { ...core.setup, state: { state } };
        core.accounts = [
          {
            account: { provider: "claude", id: "default", name: "Home", config_dir: null },
            setup: othersReady ? core.setup : out,
          },
          {
            account: { provider: "claude", id: "work", name: "Work", config_dir: "/home/me/.claude-work" },
            setup: out,
          },
        ];
        core.projectAccounts.set("p1", "work");
        await accounts.load("p1");
        composer.text = "Anything";
        expect(composer.blocker?.action, `${state}, others ready: ${othersReady}`).toEqual({
          label: "Sign in",
          signIn: "work",
        });
        expect(composer.blocker?.instead).toEqual(othersReady ? { label: "Use Home", account: "default" } : undefined);
      }
    }
  });

  it("makes a chosen account the project's before the Coordinator starts with it, whatever was loaded", async () => {
    const { core, accounts, composer } = setup();
    // Loaded for another project whose default is Work: p1's own is still the default account.
    core.projectAccounts.set("p0", "work");
    await accounts.load("p0");
    composer.take({ text: "Fix it", how: "coordinator", account: "work", replaces: "s1" });
    await composer.start();
    const order = core.calls
      .map((c) => c.method)
      .filter((m) => m === "agents.set_project_account" || m === "orchestration.start");
    expect([order, core.projectAccounts.get("p1")]).toEqual([
      ["agents.set_project_account", "orchestration.start"],
      "work",
    ]);
  });

  it("keeps the text and says why when the core refuses", async () => {
    const { core, composer } = setup();
    const call = core.call.bind(core);
    core.call = (async (request: Parameters<typeof call>[0]) => {
      if (request.method === "orchestration.start")
        throw new CoreError({ code: "conflict", message: "the project has no git" });
      return call(request);
    }) as typeof core.call;
    composer.text = "Do it";
    expect(await composer.start()).toBeNull();
    expect([composer.text, composer.error, composer.busy]).toEqual([
      "Do it",
      "Could not start: the project has no git",
      false,
    ]);
  });

  it("offers the Extras only where they apply, and sends what was chosen", async () => {
    const { core, composer } = setup();
    expect([composer.offersPlan, composer.offersAttempts]).toEqual([false, false]);
    composer.how = "solo";
    composer.tries = 2;
    composer.plan = true;
    composer.model = "haiku";
    composer.text = "Try it twice";
    await composer.start();
    expect(
      core.sent("orchestration.start").map((c) => [c.params.agent ?? "claude", c.params.plan_first, c.params.model]),
    ).toEqual([
      ["claude", true, "haiku"],
      ["gemini", true, undefined],
    ]);
    // The run settings' choice stays for the next task.
    expect(composer.model).toBe("haiku");
  });

  it("sends a chosen effort with the model as the task's fixed level", async () => {
    const { core, composer } = setup();
    composer.model = "opus";
    composer.effort = "high";
    composer.text = "Think hard";
    await composer.start();
    const params = core.sent("orchestration.start")[0]?.params;
    expect([params?.model, params?.levels]).toEqual([undefined, { fixed: { model: "opus", effort: "high" } }]);
    composer.agent = "gemini";
    expect(composer.level).toBeNull();
  });

  it("gives other repositories to one agent in its own copy, never to a Coordinator", async () => {
    const { core, composer } = setup();
    composer.repos = ["p2"];
    expect([composer.runs, composer.offersAttempts]).toEqual(["solo", false]);
    composer.text = "Change both";
    await composer.start();
    expect(core.sent("orchestration.start")[0]?.params).toMatchObject({ solo: true, repos: ["p2"] });
    expect(composer.repos).toEqual([]);
  });
  it("says before Start that the folder is taken or research is full, with the way on", () => {
    const { core, composer, sessions } = setup();
    const holder = core.addSession("p1", "Fix the typo", { state: "working" });
    sessions.byId.set(holder.id, holder);
    composer.how = "folder";
    expect(composer.blocker).toEqual({
      text: '"Fix the typo" works in your folder. One task at a time works there.',
      action: { label: "Open it", open: holder.id },
    });
    // Finished with nothing waiting: the folder is free (the core stops it on Start).
    sessions.byId.set(holder.id, { ...holder, status: { state: "idle" } });
    expect(composer.blocker).toBeNull();
    const waits = vi.spyOn(sessions, "waitsForReview").mockReturnValue(true);
    expect(composer.blocker?.text).toBe('Keep or undo "Fix the typo" first: its changes wait in your folder.');
    waits.mockRestore();
    sessions.byId.set(holder.id, { ...holder, status: { state: "stopped" } });
    expect(composer.blocker).toBeNull();

    composer.how = "research";
    const room = { working: 0, limit: 3, queued: 0, research_working: 2, research_limit: 2, waiting: [] };
    sessions.capacity.set("p1", room);
    expect(composer.blocker?.text).toBe("All 2 research agents are busy.");
    sessions.capacity.set("p1", { ...room, research_working: 0, research_limit: 0 });
    expect(composer.blocker?.action).toEqual({ label: "Open Settings", settings: "extras" });
    expect(composer.canStart).toBe(false);
  });
});
