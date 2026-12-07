import { expect, it } from "vitest";
import type { CoreEvent, Request, TunnelInfo } from "../lib/protocol";
import { PublicLinks } from "./public-links.svelte";

const link = (id: string, server: string): TunnelInfo => ({
  id,
  project: "p1",
  server,
  name: "web",
  url: `https://${id}.trycloudflare.com`,
  session: "s1",
  opened_ms: 1,
});

function fake(open: TunnelInfo[]) {
  const calls: Request[] = [];
  let listener: ((event: CoreEvent) => void) | null = null;
  const transport = {
    call: async (request: Request) => {
      calls.push(request);
      if (request.method === "tunnels.list") return { type: "tunnels.list", data: [...open] };
      if (request.method === "tunnels.close") {
        const at = open.findIndex((t) => t.id === request.params.id);
        open.splice(at, 1);
      }
      return { type: "ok" };
    },
    onEvent: (l: (event: CoreEvent) => void) => {
      listener = l;
      return () => {
        listener = null;
      };
    },
  };
  return { transport: transport as never, calls, emit: (event: CoreEvent) => listener?.(event) };
}

it("shows each server's link and stops it on the person's press", async () => {
  const open = [link("t1", "srv1")];
  const { transport, calls, emit } = fake(open);
  const links = new PublicLinks(transport, "p1");
  const stop = links.follow(transport);
  await links.load();
  expect(links.of("srv1")?.url).toBe("https://t1.trycloudflare.com");
  expect(links.of("srv2")).toBeUndefined();

  open.push(link("t2", "srv2"));
  emit({ type: "tunnels.changed", data: { project: "other" } });
  emit({ type: "tunnels.changed", data: { project: "p1" } });
  await links.load();
  expect(links.of("srv2")?.id).toBe("t2");

  const first = links.of("srv1");
  if (first) await links.stop(first);
  expect(calls).toContainEqual({ method: "tunnels.close", params: { project: "p1", id: "t1" } });
  expect(links.of("srv1")).toBeUndefined();
  stop();
});

it("drops a link that closed meanwhile without an error, and says another failure in the core's words", async () => {
  const { CoreError } = await import("../lib/transport");
  let code = "not_found";
  const transport = {
    call: async (request: Request) => {
      if (request.method === "tunnels.list") return { type: "tunnels.list", data: [link("t1", "srv1")] };
      throw new CoreError({
        code,
        message: code === "not_found" ? "no such public link" : "cloudflared did not stop",
      } as never);
    },
  };
  const links = new PublicLinks(transport as never, "p1");
  await links.load();
  await links.stop(link("t1", "srv1"));
  expect(links.of("srv1")).toBeUndefined();
  expect(links.error).toBeNull();
  code = "internal";
  await links.load();
  await links.stop(link("t1", "srv1"));
  expect(links.error).toBe("cloudflared did not stop");
});
