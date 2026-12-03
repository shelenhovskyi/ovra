import { describe, expect, it } from "vitest";
import {
  folderPath,
  HOOK_MOMENTS,
  hookRisk,
  nameProblem,
  newFile,
  newKinds,
  serverNameProblem,
  settingsFile,
  withHook,
  withServer,
} from "./new-items";

describe("names and folders", () => {
  it("takes skill names Claude takes", () => {
    expect(nameProblem("release-notes")).toBeNull();
    expect(nameProblem("Release")).toMatch(/lowercase/);
    expect(nameProblem("")).toMatch(/name/);
    expect(nameProblem("a".repeat(65))).toMatch(/64/);
  });

  it("keeps folders inside the project", () => {
    expect(folderPath("./ui/")).toBe("ui");
    expect(folderPath("")).toBe("");
    expect(folderPath("../x")).toBeNull();
    expect(folderPath("/etc")).toBeNull();
  });

  it("refuses server names the core would not turn on", () => {
    expect(serverNameProblem("docs")).toBeNull();
    expect(serverNameProblem("a__b")).toMatch(/underscores/);
    expect(serverNameProblem("ovra-x")).toMatch(/Ovra's own/);
    expect(serverNameProblem("a".repeat(65))).toMatch(/64/);
  });
});

describe("templates", () => {
  it("puts each kind where its agent looks", () => {
    expect(newFile("rules", "", "").path).toBe("AGENTS.md");
    expect(newFile("rules", "ui", "").path).toBe("ui/AGENTS.md");
    expect(newFile("subagent", "reviewer", "Reviews diffs.").text).toContain("You are a helper that reviews diffs.");
    expect(newFile("command", "ship", "Commit and push.")).toEqual({
      path: ".claude/commands/ship.md",
      text: "---\ndescription: Commit and push.\n---\n\nCommit and push.\n\n$ARGUMENTS\n",
    });
  });
});

describe("the account's own folder", () => {
  it("puts files inside it and offers no tool servers", () => {
    expect(newFile("skill", "notes", "Takes notes.", "personal").path).toBe("skills/notes/SKILL.md");
    expect(newFile("rules", "", "Be brief.", "personal")).toEqual({ path: "CLAUDE.md", text: "Be brief.\n" });
    expect(settingsFile("personal")).toBe("settings.json");
    expect(newKinds("personal").map((k) => k.kind)).not.toContain("mcp_server");
    expect(hookRisk(HOOK_MOMENTS[0], "personal")).toContain("in every project");
  });
});

describe("hooks and servers", () => {
  const stop = HOOK_MOMENTS.find((m) => m.id === "stop") ?? HOOK_MOMENTS[0];

  it("adds a hook next to the ones already there", () => {
    const text = withHook('{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "a"}]}]}}', stop, " b ");
    expect(JSON.parse(text).hooks.Stop).toEqual([
      { hooks: [{ type: "command", command: "a" }] },
      { hooks: [{ type: "command", command: "b" }] },
    ]);
    expect(JSON.parse(withHook(null, stop, "c")).hooks.Stop).toHaveLength(1);
  });

  it("never writes over a file it cannot read", () => {
    expect(() => withHook("{not json", stop, "x")).toThrow(/not valid JSON/);
    expect(() => withHook('{"hooks": []}', stop, "x")).toThrow(/not an object/);
  });

  it("adds a local or a remote server, never one already there", () => {
    expect(JSON.parse(withServer(null, "docs", "npx -y docs-server --stdio")).mcpServers.docs).toEqual({
      command: "npx",
      args: ["-y", "docs-server", "--stdio"],
    });
    expect(JSON.parse(withServer("{}", "api", "https://mcp.example.com")).mcpServers.api).toEqual({
      type: "http",
      url: "https://mcp.example.com",
    });
    expect(() => withServer('{"mcpServers": {"docs": {}}}', "docs", "x")).toThrow(/already there/);
    expect(() => withServer(null, "web", "http://example.com")).toThrow(/https/);
    expect(() => withServer(null, "web", 'node "my server.js"')).toThrow(/quoted/);
    expect(JSON.parse(withServer(null, "constructor", "x")).mcpServers.constructor).toEqual({ command: "x" });
  });
});
