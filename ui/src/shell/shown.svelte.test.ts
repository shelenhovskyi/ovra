import { flushSync } from "svelte";
import { SvelteSet } from "svelte/reactivity";
import { expect, it } from "vitest";
import type { Project, Request, SessionInfo } from "../lib/protocol";
import { FrameRouter } from "../lib/transport";
import { reportShown } from "./shown.svelte";

const project = (id: string): Project => ({ id, name: id, root: `/${id}`, last_opened_ms: null, trusted: false });

it("tells the core what the window shows once its blocks came back, on each change and after a reconnect", async () => {
  const sent: Request[] = [];
  const transport = new FrameRouter((raw) => {
    const { id, ...request } = JSON.parse(raw) as Request & { id: number };
    sent.push(request);
    transport.deliver(JSON.stringify({ id, result: { type: "ok" } }));
  });
  const blocks = $state({ list: [project("p2")] });
  const sessions = { closed: new SvelteSet<string>(["s9"]), byId: new Map([["s1", {} as SessionInfo]]) };
  let restore = () => {};
  const restored = new Promise<void>((resolve) => {
    restore = resolve;
  });
  const stop = $effect.root(() => reportShown(transport, blocks, sessions, restored));
  const shown = () => sent.flatMap((r) => (r.method === "projects.set_shown" ? [r.params.shown] : []));
  flushSync();
  // Not before the blocks of the last session came back: the phone would see none for a moment.
  expect(shown()).toEqual([]);
  restore();
  await restored;
  flushSync();
  // A hidden session the window no longer knows is left out.
  expect(shown()).toEqual([{ projects: ["p2"], hidden: [] }]);
  blocks.list = [project("p2"), project("p1")];
  sessions.closed.add("s1");
  flushSync();
  expect(shown().at(-1)).toEqual({ projects: ["p2", "p1"], hidden: ["s1"] });
  // The same again is not sent; after a reconnect it is.
  sessions.closed.add("s1");
  flushSync();
  expect(shown()).toHaveLength(2);
  transport.setStatus("closed");
  transport.setStatus("open");
  flushSync();
  expect(shown()).toHaveLength(3);
  stop();
});
