import { describe, expect, it } from "vitest";
import type { CatalogItem } from "../lib/protocol";
import {
  applyRow,
  argRows,
  asideQuestion,
  BUILT_INS,
  builtIns,
  leadingCommand,
  sessionCommands,
  slashArg,
  slashCommands,
  slashQuery,
  slashRows,
} from "./slash";

const item = (over: Partial<CatalogItem>): CatalogItem => ({
  kind: "command",
  name: "/ship",
  description: null,
  path: ".claude/commands/ship.md",
  agents: ["claude"],
  loads: "when_trusted",
  fields: [],
  files: [],
  problem: null,
  ...over,
});

describe("slash menu", () => {
  it("opens only for a / at the very start, while the caret is in that word", () => {
    expect(slashQuery("/", 1)).toBe("");
    expect(slashQuery("/rev", 4)).toBe("rev");
    expect(slashQuery("/rev more", 9)).toBeNull();
    expect(slashQuery("see src/lib", 11)).toBeNull();
    expect(slashQuery(" /x", 3)).toBeNull();
  });

  it("lists Claude's project commands and skills Ovra loads, once each, without the slash", () => {
    const commands = slashCommands([
      item({}),
      item({ kind: "skill", name: "review", description: "Reviews the diff", loads: "always" }),
      item({ name: "/ship" }),
      item({ name: "/gem", agents: ["gemini"] }),
      item({ name: "/mcp", loads: "not_in_ovra" }),
      item({ kind: "rules", name: "CLAUDE.md" }),
    ]);
    expect(commands.map((c) => [c.name, c.whenTrusted])).toEqual([
      ["ship", true],
      ["review", false],
    ]);
  });

  it("puts templates before commands and fills the box from the pick", () => {
    const templates = [{ id: "t1", name: "Review for bugs", text: "Review the diff for bugs.\nBe brief." }];
    const commands = slashCommands([item({ kind: "skill", name: "review", description: null, loads: "always" })]);
    const rows = slashRows("rev", { templates, commands });
    expect(rows.map((r) => [r.kind, r.label, r.detail])).toEqual([
      ["template", "Review for bugs", "Review the diff for bugs."],
      ["command", "/review", "Skill"],
    ]);
    const [template, command] = rows;
    if (!template || !command) throw new Error("no rows");
    expect(applyRow(template, "/rev", "rev")).toEqual({ value: "Review the diff for bugs.\nBe brief.", caret: 35 });
    expect(applyRow(command, "/rev  the login", "rev")).toEqual({ value: "/review the login", caret: 8 });
    expect(slashRows("zzz", { templates, commands })).toEqual([]);
  });

  it("keeps each group in one piece: Claude's, then templates, then the project's, without the trust words", () => {
    const templates = [{ id: "t1", name: "Spec it", text: "Write a spec." }];
    const project = slashCommands([
      item({ kind: "skill", name: "spec-apply", description: "Apply a spec" }),
      item({ kind: "skill", name: "spec-new", description: null, loads: "always" }),
    ]);
    const known = sessionCommands(
      ["spec-plugin"],
      project.map((c) => c.name),
      false,
    );
    const rows = slashRows("spec", { templates, commands: [...project, ...known], builtIns: [] });
    expect(rows.map((r) => [r.kind !== "arg" && r.group, r.label, r.detail])).toEqual([
      ["claude", "/spec-plugin", "Command"],
      ["templates", "Spec it", "Write a spec."],
      ["project", "/spec-new", "Skill"],
      ["project", "/spec-apply", "Apply a spec"],
    ]);
  });

  it("offers /btw first while the agent works, and reads the question after it", () => {
    const none = { templates: [], commands: [] };
    expect(slashRows("", { ...none, aside: true })[0]?.kind).toBe("aside");
    expect(slashRows("bt", { ...none, aside: true }).map((r) => r.label)).toEqual(["/btw"]);
    expect(slashRows("ship", { ...none, aside: true })).toEqual([]);
    expect(slashRows("", none)).toEqual([]);
    const [row] = slashRows("b", { ...none, aside: true });
    expect(row && applyRow(row, "/b why?", "b")).toEqual({ value: "/btw why?", caret: 5 });
    expect(asideQuestion("/btw  what now?\nand?")).toBe("what now?\nand?");
    expect(asideQuestion("/btw")).toBe("");
    expect(asideQuestion("/btwx")).toBeNull();
    expect(asideQuestion("ask /btw")).toBeNull();
  });

  it("offers Claude's own commands that work in each box, usage ones only when usage shows", () => {
    expect(builtIns("new", false).map((b) => b.name)).toEqual(["model", "init", "security-review"]);
    expect(builtIns("reply", false).map((b) => b.name)).toEqual([
      "clear",
      "compact",
      "context",
      "model",
      "effort",
      "init",
      "security-review",
    ]);
    expect(builtIns("reply", true).map((b) => b.name)).toContain("cost");
    const rows = slashRows("clea", { templates: [], commands: [], builtIns: builtIns("reply", false) });
    expect(rows.map((r) => [r.kind, r.label, r.detail])).toEqual([
      ["builtin", "/clear", "Start the conversation afresh"],
    ]);
    const [clear] = rows;
    expect(clear && applyRow(clear, "/clea", "clea")).toEqual({ value: "/clear ", caret: 7 });
  });

  it("lists a command's words after its name, and the pick completes them", () => {
    expect(slashArg("/model so", 9)).toEqual({ command: "model", query: "so" });
    expect(slashArg("/model ", 7)).toEqual({ command: "model", query: "" });
    expect(slashArg("/model opus now", 15)).toBeNull();
    expect(slashArg("/model", 6)).toBeNull();
    const model = BUILT_INS.find((b) => b.name === "model");
    if (!model) throw new Error("no /model");
    expect(argRows(model, "").map((r) => r.label)).toEqual(["fable", "opus", "sonnet", "haiku", "default"]);
    const [sonnet] = argRows(model, "so");
    expect(sonnet?.label).toBe("sonnet");
    expect(sonnet && applyRow(sonnet, "/model so", "so")).toEqual({ value: "/model sonnet", caret: 13 });
    expect(sonnet && applyRow(sonnet, "/model so\nthen go", "so")).toEqual({
      value: "/model sonnet \nthen go",
      caret: 14,
    });
  });

  it("adds the session's other commands, without hidden, listed or usage ones", () => {
    const names = ["clear", "ship", "doctor", "config", "review", "usage", "btw", "my:cmd", "review"];
    expect(sessionCommands(names, ["ship"], false).map((c) => c.name)).toEqual(["review", "my:cmd"]);
    expect(sessionCommands(names, [], true).map((c) => c.name)).toEqual(["ship", "review", "usage", "my:cmd"]);
  });

  it("finds the command a text starts with, only among the offered ones", () => {
    expect(leadingCommand("/init write it short", ["init"])).toBe("init");
    expect(leadingCommand("  /init", ["init"])).toBe("init");
    expect(leadingCommand("/tmp is full", ["init"])).toBeNull();
    expect(leadingCommand("/initx", ["init"])).toBeNull();
    expect(leadingCommand("run /init", ["init"])).toBeNull();
  });
});
