import { expect, it } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { compactedText, latestPassport, passportRows } from "./passport";

it("says why the context was compacted, with the size before when known", () => {
  expect(compactedText({ kind: "compacted", trigger: "auto", tokens_before: 151_400 }, "Claude")).toEqual({
    line: "Context compacted",
    title:
      "Claude summarized the conversation to make room. Details from before may be lost. It held 151k tokens before.",
  });
  expect(compactedText({ kind: "compacted", trigger: "manual" }, "Claude").line).toBe("Context compacted on request");
});

it("takes the latest passport and notices a start that ran with another", () => {
  const started = (model: string): AgentMessage => ({ kind: "started", passport: { version: "2.1.331", model } });
  expect(latestPassport([{ kind: "user_text", text: "hi", from: "person" }])).toBeNull();
  expect(latestPassport([started("opus"), started("opus")])).toEqual({
    passport: { version: "2.1.331", model: "opus" },
    changed: false,
  });
  expect(latestPassport([started("opus"), started("sonnet")])?.changed).toBe(true);
  // A new command is not another setting: the passport does not show commands.
  const withCommands = (commands: string[]): AgentMessage => ({
    kind: "started",
    passport: { model: "opus", commands },
  });
  const latest = latestPassport([withCommands(["clear"]), withCommands(["clear", "ship"])]);
  expect(latest).toEqual({ passport: { model: "opus", commands: ["clear", "ship"] }, changed: false });
});

it("lists what the agent reported, and no rule files as None", () => {
  expect(
    passportRows(
      {
        version: "2.1.331",
        model: "claude-opus-5-5",
        rules: ["~/.claude/CLAUDE.md", "CLAUDE.md"],
        servers: [
          { name: "db", status: "connected" },
          { name: "docs", status: "failed" },
        ],
      },
      "Claude",
    ),
  ).toEqual([
    { label: "Version", value: "Claude 2.1.331" },
    { label: "Model", value: "claude-opus-5-5" },
    { label: "Rule files", value: "~/.claude/CLAUDE.md, CLAUDE.md" },
    { label: "MCP servers", value: "db, docs (failed)" },
  ]);
  expect(passportRows({}, "Claude")).toEqual([{ label: "Rule files", value: "None" }]);
});
