import { describe, expect, it } from "vitest";
import { ContextDrafts } from "../agents/context.svelte";
import { FakeAgentCore } from "../agents/fake-core";
import { AgentSessions } from "../agents/sessions.svelte";
import { Accounts } from "../agents/setup/claude-accounts.svelte";
import { CoreError } from "../lib/transport";
import { Composer } from "./composer.svelte";

function setup() {
  const core = new FakeAgentCore();
  const accounts = new Accounts(core);
  const composer = new Composer(new AgentSessions(core), accounts, new ContextDrafts(core), () => "p1");
  return { core, accounts, composer };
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
    composer.how = "research";
    composer.text = "How does sync work?";
    await composer.start();
    expect(core.sent("agents.start").map((c) => [c.params.mode, c.params.plan_first ?? false])).toEqual([
      ["direct", true],
      ["research", false],
    ]);
  });

  it("says why it cannot start, with one way on, and does not send", async () => {
    const { core, accounts, composer } = setup();
    core.setup = { ...core.setup, state: { state: "signed_out" } };
    core.accounts = core.accounts.map((a) => ({ ...a, setup: { ...core.setup } }));
    await accounts.load("p1");
    composer.text = "Anything";
    expect(composer.blocker?.action?.settings).toBe("agents");
    expect(composer.canStart).toBe(false);
    expect(await composer.start()).toBeNull();
    expect(core.sent("orchestration.start")).toEqual([]);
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
});
