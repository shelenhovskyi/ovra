import { describe, expect, it } from "vitest";
import { AgentPrefs } from "./prefs.svelte";

function memory(): Pick<Storage, "getItem" | "setItem"> {
  const items = new Map<string, string>();
  return { getItem: (k) => items.get(k) ?? null, setItem: (k, v) => void items.set(k, v) };
}

describe("AgentPrefs", () => {
  it("hides resource usage until the person turns it on, and keeps the choice", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect(prefs.showResources).toBe(false);
    prefs.showResources = true;
    expect(new AgentPrefs(store).showResources).toBe(true);
  });

  it("keeps the context meter and plan limits off until turned on; resource usage brings the meter along", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect([prefs.contextMeter, prefs.planLimits]).toEqual([false, false]);
    prefs.planLimits = true;
    expect([new AgentPrefs(store).contextMeter, new AgentPrefs(store).planLimits]).toEqual([false, true]);
    // Saved before the meter had its own switch, with resource usage on.
    const old = memory();
    old.setItem("ovra.agents.prefs", JSON.stringify({ showResources: true }));
    expect(new AgentPrefs(old).contextMeter).toBe(true);
  });

  it("keeps the passport and the done sound off until turned on, each on its own", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect([prefs.showPassport, prefs.doneSound]).toEqual([false, false]);
    prefs.doneSound = true;
    expect([new AgentPrefs(store).showPassport, new AgentPrefs(store).doneSound]).toEqual([false, true]);
    prefs.showPassport = true;
    expect(new AgentPrefs(store).showPassport).toBe(true);
  });

  it("opens a task's agents beside it until the person picks the middle, and keeps the choice", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect(prefs.agentsOpen).toBe("beside");
    prefs.agentsOpen = "middle";
    expect(new AgentPrefs(store).agentsOpen).toBe("middle");
    const odd = memory();
    odd.setItem("ovra.agents.prefs", JSON.stringify({ agentsOpen: "left" }));
    expect(new AgentPrefs(odd).agentsOpen).toBe("beside");
  });

  it("keeps the frame rate readout off until turned on", () => {
    const store = memory();
    expect(new AgentPrefs(store).frameRate).toBe(false);
    new AgentPrefs(store).frameRate = true;
    expect(new AgentPrefs(store).frameRate).toBe(true);
  });

  it("keeps the Web Inspector off until turned on", () => {
    const store = memory();
    expect(new AgentPrefs(store).webInspector).toBe(false);
    new AgentPrefs(store).webInspector = true;
    expect(new AgentPrefs(store).webInspector).toBe(true);
  });

  it("falls back to off when storage is unreadable or missing", () => {
    const broken = { getItem: () => "{not json", setItem: () => {} };
    expect(new AgentPrefs(broken).showResources).toBe(false);
    const prefs = new AgentPrefs(null);
    prefs.showResources = true;
    expect(prefs.showResources).toBe(true);
  });

  it("offers attempts only once the person turns them on, without touching the other choice", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect(prefs.attempts).toBe(false);
    prefs.showResources = true;
    prefs.attempts = true;
    const again = new AgentPrefs(store);
    expect([again.attempts, again.showResources]).toEqual([true, true]);
  });

  it("offers Plan first only once the person turns it on, and keeps the other choices", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect(prefs.planFirst).toBe(false);
    prefs.attempts = true;
    prefs.planFirst = true;
    const again = new AgentPrefs(store);
    expect([again.planFirst, again.attempts, again.showResources]).toEqual([true, true, false]);
  });

  it("offers other repositories only once the person turns them on, keeping the other choices", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect(prefs.multiRepo).toBe(false);
    prefs.attempts = true;
    prefs.multiRepo = true;
    const again = new AgentPrefs(store);
    expect([again.multiRepo, again.attempts, again.showResources]).toEqual([true, true, false]);
  });
});

describe("AgentPrefs templates", () => {
  it("keeps templates across reloads", () => {
    const store = memory();
    const prefs = new AgentPrefs(store);
    expect(prefs.templates).toEqual([]);
    const added = prefs.addTemplate("  Review  ", "Review the diff.");
    prefs.addTemplate("Tests", "Write tests.");
    if (!added) throw new Error("not added");
    prefs.updateTemplate(added.id, "Review for bugs", "Review the diff for bugs.");
    const again = new AgentPrefs(store);
    expect(again.templates.map((t) => [t.name, t.text])).toEqual([
      ["Review for bugs", "Review the diff for bugs."],
      ["Tests", "Write tests."],
    ]);
    again.removeTemplate(added.id);
    expect(new AgentPrefs(store).templates.map((t) => t.name)).toEqual(["Tests"]);
  });

  it("drops stored templates that are not well formed", () => {
    const store = memory();
    store.setItem(
      "ovra.agents.prefs",
      JSON.stringify({ templates: [{ id: "a", name: "A", text: "x" }, { id: 1 }, null] }),
    );
    expect(new AgentPrefs(store).templates).toEqual([{ id: "a", name: "A", text: "x" }]);
  });
});
