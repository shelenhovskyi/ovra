import { describe, expect, it } from "vitest";
import { AgentTerminals } from "./agent-terminals.svelte";
import { FakeTerminals } from "./fake-terminals";

const SIZE = { cols: 80, rows: 24 };
const settle = () => new Promise((resolve) => setImmediate(resolve));

function setup() {
  const core = new FakeTerminals();
  const terminals = new AgentTerminals(core);
  return { core, terminals };
}

describe("AgentTerminals", () => {
  it("shows a task's agent terminals live and drops one the agent closed", async () => {
    const { core, terminals } = setup();
    await settle();
    const id = core.agentOpens("s1", "Try the REPL");
    core.agentOpens("s9", "Another task");
    const shown = terminals.of(["s1", "s2"]);
    expect(shown.map((t) => t.terminal.description)).toEqual(["Try the REPL"]);
    const view = shown[0]?.view;
    if (!view) throw new Error("no view");
    let screen = "";
    view.attach({ write: (d) => (screen += d), reset: () => (screen = "") });
    await terminals.sessions.start(view, SIZE);
    core.output(id, ">>> ");
    expect(screen).toBe(">>> ");

    core.agentCloses(id);
    expect(terminals.of(["s1"])).toEqual([]);
    expect(terminals.sessions.sessions.map((s) => s.title)).toEqual(["Another task"]);
  });

  it("takes the terminal over when the person types and gives it back on press", async () => {
    const { core, terminals } = setup();
    await settle();
    core.agentOpens("s1", "Try the REPL");
    const [{ view } = { view: null }] = terminals.of(["s1"]);
    if (!view) throw new Error("no view");
    await terminals.sessions.start(view, SIZE);
    // The terminal's own answers to a program's questions are no keys.
    for (const reply of [
      "\x1b[12;5R\x1b[?1;2c\x1b[I",
      "\x1b[?2026;2$y",
      "\x1bP1$r0m\x1b\\",
      "\x1b]11;rgb:1e1e/1e1e/1e1e\x07",
      "\x1b[<35;10;5M",
    ])
      terminals.sessions.input(view, reply);
    await settle();
    expect(core.methods()).not.toContain("terminals.take");
    terminals.sessions.input(view, "1+1\r");
    terminals.sessions.input(view, "2+2\r");
    await settle();
    expect(core.methods().filter((m) => m === "terminals.take")).toHaveLength(1);
    expect(terminals.of(["s1"])[0]?.terminal.taken).toBe(true);
    const terminal = terminals.of(["s1"])[0]?.terminal;
    if (!terminal) throw new Error("gone");
    terminals.take(terminal, false);
    await settle();
    expect(core.agents[0]?.taken).toBe(false);
  });

  it("closes a terminal the person closes, in the core too", async () => {
    const { core, terminals } = setup();
    await settle();
    const id = core.agentOpens("s1", "Try the REPL");
    const terminal = terminals.of(["s1"])[0]?.terminal;
    if (!terminal) throw new Error("none");
    terminals.close(terminal);
    await settle();
    expect(core.open.has(id)).toBe(false);
    expect(terminals.list).toEqual([]);
  });

  it("brings back the terminals agents had once the core is there again", async () => {
    const core = new FakeTerminals();
    core.agentOpens("s1", "Before the reload");
    const terminals = new AgentTerminals(core);
    await settle();
    expect(terminals.of(["s1"]).map((t) => t.terminal.description)).toEqual(["Before the reload"]);
  });
});
