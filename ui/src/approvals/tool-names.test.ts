import { describe, expect, it } from "vitest";
import { describeTool } from "./describe";

const action = (tool: string, input: unknown = {}) => describeTool(tool, input, undefined).action;

describe("tool names", () => {
  it("words Ovra's own tools by hand, with short safe input", () => {
    expect(action("mcp__ovra__read_board")).toBe("Read the board");
    expect(action("mcp__ovra__set_steps")).toBe("Update the task's steps");
    expect(action("mcp__ovra__settle_review")).toBe("Settle agents' work on your words");
    expect(action("mcp__ovra__run_long")).toBe("Start a long run");
    expect(action("mcp__ovra__browser_screenshot")).toBe("Take a screenshot");
    expect(action("mcp__ovra__server_start", { name: "web" })).toBe("Start dev server web");
    expect(action("mcp__ovra__server_start", { name: "a b; rm" })).toBe("Start a dev server");
    expect(action("mcp__ovra__browser_navigate", { action: "back" })).toBe("Go back");
    expect(action("mcp__ovra__browser_record", { on: false })).toBe("Stop recording the page");
    expect(action("mcp__ovra__debug_continue", { step: "stop" })).toBe("Stop debugging");
    expect(action("mcp__ovra__debug_continue", { step: "over" })).toBe("Run the program on");
    // The part words stay as they were.
    expect(action("mcp__ovra__list_agents")).toBe("List the task's agents");
  });

  it("words other MCP tools from their id, server last", () => {
    expect(action("mcp__redmine__get_issue")).toBe("Use get issue (Redmine)");
    expect(action("mcp__claude_ai_Gmail__search_threads")).toBe("Use search threads (Gmail)");
    expect(action("mcp__ovra__new_tool")).toBe("Use new tool (Ovra)");
    expect(action("mcp__broken")).toBe("Use mcp__broken");
    expect(action("TodoWrite")).toBe("Use TodoWrite");
  });
});
