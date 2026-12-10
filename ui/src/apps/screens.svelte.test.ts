import { describe, expect, it } from "vitest";
import type { CoreEvent, Screen } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Screens } from "./screens.svelte";

function fake(listed: Screen[] = []): { transport: Transport; emit: (event: CoreEvent) => void } {
  let listener: (event: CoreEvent) => void = () => {};
  const transport = {
    onEvent: (l: (event: CoreEvent) => void) => {
      listener = l;
      return () => {};
    },
    call: async () => ({ type: "apps.list", data: listed }),
  } as unknown as Transport;
  return { transport, emit: (event) => listener(event) };
}

const screen = (id: number, over: Partial<Screen> = {}): Screen => ({
  id: String(id),
  session: "s1",
  tool_use_id: `toolu_${id}`,
  server: "docs",
  tool: "chart",
  url: `http://localhost:4100/${id}`,
  ask_first: false,
  hosts: [],
  closed: false,
  ...over,
});

describe("Screens", () => {
  it("runs the newest three of a session and any opened again", () => {
    const { transport, emit } = fake();
    const all = new Screens(transport);
    for (const id of [1, 2, 3, 4]) emit({ type: "apps.shown", data: screen(id) });
    const one = all.of("s1", "toolu_1");
    expect(one).not.toBeNull();
    if (!one) return;
    expect(all.runs(one)).toBe(false);
    expect(all.runs(screen(4))).toBe(true);
    all.show(one);
    expect(all.runs(one)).toBe(true);
  });

  it("where the network is limited, waits for one press per server and task", () => {
    const { transport, emit } = fake();
    const all = new Screens(transport);
    const first = screen(1, { ask_first: true });
    const other = screen(2, { ask_first: true, server: "maps" });
    emit({ type: "apps.shown", data: first });
    emit({ type: "apps.shown", data: other });
    expect(all.runs(first)).toBe(false);
    all.show(first);
    expect(all.runs(first)).toBe(true);
    expect(all.runs(other)).toBe(false);
    emit({ type: "apps.shown", data: screen(3, { ask_first: true }) });
    expect(all.runs(screen(3, { ask_first: true }))).toBe(true);
  });

  it("reads a session's screens once and marks them closed with the session", async () => {
    const { transport, emit } = fake([screen(7)]);
    const all = new Screens(transport);
    all.load("s1");
    all.load("s1");
    await Promise.resolve();
    await Promise.resolve();
    expect(all.of("s1", "toolu_7")?.closed).toBe(false);
    emit({ type: "apps.closed", data: { session: "s1" } });
    expect(all.of("s1", "toolu_7")?.closed).toBe(true);
  });
});
