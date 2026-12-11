import { describe, expect, it } from "vitest";
import { ideResult, shotIds, spawnedAgent } from "./tool-results";

describe("ideResult", () => {
  it("tells Ovra's tool answers in words and leaves the rest alone", () => {
    expect(ideResult("mcp__ovra__list_agents", '{"agents":[{},{}]}')).toBe("Listed 2 agents");
    expect(ideResult("mcp__ovra__request_review", '{"review_id":"r1","files":["a.md"]}')).toBe(
      "Ready for review, 1 changed file",
    );
    expect(ideResult("mcp__ovra__send_message", "Sent to s2.")).toBe("Message sent");
    expect(ideResult("mcp__ovra__message_task", "Sent to task s7.")).toBe("Message sent");
    expect(ideResult("mcp__ovra__list_tasks", '{"tasks":[{}]}')).toBe("Listed 1 task");
    // An answer it does not know, or another tool's, keeps the raw fold.
    expect(ideResult("mcp__ovra__spawn_agent", "not json")).toBeNull();
    expect(ideResult("Bash", '{"agents":[]}')).toBeNull();
    // A part by its title, where one is known, else by its id.
    const started = '{"agent_id":"s2","name":"figma-check","branch":"ovra/t1/figma-check"}';
    expect(ideResult("mcp__ovra__spawn_agent", started, () => "Check the paywall")).toBe(
      "Agent Check the paywall started on a separate copy of the project (branch ovra/t1/figma-check)",
    );
    expect(ideResult("mcp__ovra__spawn_agent", started, () => undefined)).toBe(
      "Agent figma-check started on a separate copy of the project (branch ovra/t1/figma-check)",
    );
  });
});

describe("shotIds", () => {
  it("reads the kept ids only from the screenshot tools", () => {
    expect(shotIds("mcp__ovra__browser_screenshot", '{"shot":3}\n[image]')).toEqual([3]);
    expect(shotIds("mcp__ovra__browser_screenshot", "[image]")).toEqual([]);
    expect(shotIds("mcp__ovra__browser_screenshot", '{"shot":"3"}')).toEqual([]);
    expect(
      shotIds(
        "mcp__ovra__browser_sizes",
        '{"device":"phone","shot":4}\n[image]\n{"device":"tablet","shot":null}\n[image]\n{"device":"desktop","shot":6}\n[image]\n{"page_id":"pg1"}',
      ),
    ).toEqual([4, 6]);
    expect(shotIds("mcp__ovra__browser_diff", '{"shot":7,"changed_percent":2.5,"areas":[]}\n[image]')).toEqual([7]);
    expect(shotIds("mcp__ovra__simulator_screenshot", '[image]\n{"width":1179,"height":2556,"shot":8}')).toEqual([8]);
    expect(
      shotIds("mcp__ovra__show_image", '{"shot":9}\nThe person sees it in your conversation and in Reviews.'),
    ).toEqual([9]);
    expect(shotIds("mcp__ovra__browser_open", '{"shot":3}')).toEqual([]);
  });

  it("reads a picture the core kept from any other tool's answer, as its own line only", () => {
    expect(shotIds("Read", '{"shot":12}')).toEqual([12]);
    expect(shotIds("mcp__other__look", 'text\n{"shot":4}\n[image]')).toEqual([4]);
    expect(shotIds("Bash", '{"shot":3,"x":1}\n {"shot":5}\n{"shot":0}')).toEqual([]);
    // Each once, however often a command printed it.
    expect(shotIds("Bash", '{"shot":3}\n{"shot":3}')).toEqual([3]);
  });
});

describe("spawnedAgent", () => {
  it("names the agent a part or a task in another project started, so the step links to it", () => {
    expect(spawnedAgent("mcp__ovra__spawn_agent", '{"agent_id":"s2","name":"a"}', false)).toBe("s2");
    const elsewhere = '{"agent_id":"s9"}\nStarted task t4 in spark-docs. It works in its own copy.';
    expect(spawnedAgent("mcp__ovra__start_task", elsewhere, false)).toBe("s9");
    // A refusal, an older answer without the line, and other tools start nothing.
    expect(spawnedAgent("mcp__ovra__start_task", elsewhere, true)).toBeNull();
    expect(spawnedAgent("mcp__ovra__start_task", "Started task t4 in spark-docs.", false)).toBeNull();
    expect(spawnedAgent("mcp__ovra__message_task", '{"agent_id":"s9"}', false)).toBeNull();
  });
});
