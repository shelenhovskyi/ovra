import { expect, it } from "vitest";
import type { ServerInfo } from "../lib/protocol/servers";
import { extraTabs, ownServers } from "./tabs";

const server = (id: string, work_dir: string | null, state: "ready" | "stopping", by?: string): ServerInfo => ({
  id,
  project: "p1",
  name: id,
  work_dir,
  status: { state },
  generation: 1,
  port: 5173,
  started_by: by ? { kind: "agent", session: by } : { kind: "person" },
});

it("shows Preview while the task has a page or a running server, and Terminal while it runs in one", () => {
  const servers = [server("mine", "s1", "ready"), server("main", null, "ready", "s1"), server("old", "s1", "stopping")];
  expect(ownServers("s1", servers).map((s) => s.id)).toEqual(["mine", "main"]);
  expect(extraTabs({ session: "s1", pages: 0, servers, terminal: false })).toEqual(["preview"]);
  expect(extraTabs({ session: "s2", pages: 0, servers, terminal: true })).toEqual(["terminal"]);
  expect(extraTabs({ session: "s2", pages: 1, servers: null, terminal: false })).toEqual(["preview"]);
  expect(extraTabs({ session: "s2", pages: 0, servers: null, terminal: false, sites: 1 })).toEqual(["preview"]);
});
