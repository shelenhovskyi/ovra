import { describe, expect, it } from "vitest";
import { FakePolicyCore } from "./fake-policy";
import { ChangedElsewhere, ProjectPolicy } from "./policy.svelte";

const settle = async () => {
  for (let i = 0; i < 4; i++) await Promise.resolve();
};

describe("ProjectPolicy", () => {
  it("reads the project's rules and reads them again when they change elsewhere", async () => {
    const core = new FakePolicyCore();
    core.rules.set("p1", [{ tool: "WebFetch", action: "deny" }]);
    const policy = new ProjectPolicy(core);
    await policy.show("p1");
    expect(policy.rules).toEqual([{ tool: "WebFetch", action: "deny" }]);

    core.rules.set("p1", []);
    core.emit({ type: "policy.changed", data: { project: "p2" } });
    await settle();
    expect(policy.rules).toHaveLength(1);
    core.emit({ type: "policy.changed", data: { project: "p1" } });
    await settle();
    expect(policy.rules).toEqual([]);
    policy.dispose();
  });

  it("says yes or no to levels without a sandbox and keeps saved answers as they meant", async () => {
    const core = new FakePolicyCore();
    core.unsandboxed.add("p1");
    const policy = new ProjectPolicy(core);
    await policy.show("p1");
    // Absent saved answers followed the old switch: they stay on when levels go off.
    await policy.setLevelsWithoutSandbox(false);
    expect([core.unsandboxed.has("p1"), core.savedAnswers.get("p1")]).toEqual([false, true]);
    await policy.setSavedAnswers(false);
    await policy.setNewTasks("work_alone", true, true);
    expect([core.quiet.has("p1"), core.askCommands.has("p1"), core.unsandboxed.has("p1")]).toEqual([true, false, true]);
    expect([core.savedAnswers.get("p1"), core.unsandboxedCommands.has("p1")]).toEqual([false, true]);
    // The second press for commands stays through other changes, and ends with levels without a sandbox.
    await policy.setSavedAnswers(true);
    expect(policy.unsandboxedCommands).toBe(true);
    await policy.setLevelsWithoutSandbox(false);
    expect(core.unsandboxedCommands.has("p1")).toBe(false);
    await policy.setLevelsWithoutSandbox(true, true);
    await policy.stopCommandsWithoutSandbox();
    expect([core.unsandboxed.has("p1"), core.unsandboxedCommands.has("p1")]).toEqual([true, false]);
    policy.dispose();
  });

  it("saves through policy.set and passes the core's refusal on in its own words", async () => {
    const core = new FakePolicyCore();
    core.refuse.set("Grep", "Grep(x): only Bash and file tools take a match");
    const policy = new ProjectPolicy(core);
    await policy.show("p1");
    await policy.save([{ tool: "Bash", match: "npm test", action: "auto" }], []);
    expect(policy.rules).toEqual([{ tool: "Bash", match: "npm test", action: "auto" }]);
    expect(core.calls.at(-2)).toMatchObject({ method: "policy.set", params: { expected: { rules: [] } } });
    await expect(policy.save([{ tool: "Grep", match: "x", action: "deny" }], policy.rules ?? [])).rejects.toThrow(
      /Grep\(x\)/,
    );
    expect(policy.rules).toHaveLength(1);
    policy.dispose();
  });

  it("keeps saved answers as stored through a change of the other switches", async () => {
    const core = new FakePolicyCore();
    core.savedAnswers.set("p1", false);
    const policy = new ProjectPolicy(core);
    await policy.show("p1");
    await policy.setUnsandboxed(true);
    expect(core.unsandboxed.has("p1")).toBe(true);
    expect(core.savedAnswers.get("p1")).toBe(false);
    policy.dispose();
  });

  it("refuses a change built from an older policy and reads the fresh one", async () => {
    const core = new FakePolicyCore();
    const policy = new ProjectPolicy(core);
    await policy.show("p1");
    // Another window adds a deny rule; its event has not arrived yet.
    core.rules.set("p1", [{ tool: "WebFetch", action: "deny" }]);
    await expect(policy.save([{ tool: "Bash", action: "ask" }], [])).rejects.toBeInstanceOf(ChangedElsewhere);
    expect(core.rules.get("p1")).toEqual([{ tool: "WebFetch", action: "deny" }]);
    expect(policy.rules).toEqual([{ tool: "WebFetch", action: "deny" }]);
    policy.dispose();
  });

  it("drops a saved reply when a read started after the change was sent", async () => {
    const core = new FakePolicyCore();
    const policy = new ProjectPolicy(core);
    await policy.show("p1");
    core.hold = "policy.set";
    const saving = policy.save([{ tool: "Bash", action: "ask" }], []);
    await settle();
    // Another window changes the policy after ours was kept; that read is newer.
    core.hold = null;
    core.rules.set("p1", [{ tool: "WebFetch", action: "deny" }]);
    core.emit({ type: "policy.changed", data: { project: "p1" } });
    await settle();
    core.release();
    await saving;
    expect(policy.rules).toEqual([{ tool: "WebFetch", action: "deny" }]);
    policy.dispose();
  });

  it("reads the rules again after a reconnect", async () => {
    const core = new FakePolicyCore();
    const policy = new ProjectPolicy(core);
    core.setStatus("open");
    await policy.show("p1");
    core.rules.set("p1", [{ tool: "WebFetch", action: "deny" }]);
    core.setStatus("closed");
    core.setStatus("open");
    await settle();
    expect(policy.rules).toEqual([{ tool: "WebFetch", action: "deny" }]);
    expect(core.calls.filter((c) => c.method === "policy.get")).toHaveLength(2);
    policy.dispose();
  });
});
