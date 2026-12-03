import { describe, expect, it } from "vitest";
import type { CoreEvent, Request, ResponseFor } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { FakeServersCore } from "../servers/fake-servers";
import { sessionBrowsers } from "./browser.svelte";
import { FakeBrowserCore } from "./fake-browser";
import { TryIt } from "./try-it.svelte";

/** One core: `browser.*` to the fake browser, the rest to the fake servers; events from both. */
class Core implements Transport {
  readonly servers = new FakeServersCore();
  readonly browser = new FakeBrowserCore();
  call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    return request.method.startsWith("browser.") ? this.browser.call(request) : this.servers.call(request);
  }
  onEvent(listener: (event: CoreEvent) => void): () => void {
    const offs = [this.servers.onEvent(listener), this.browser.onEvent(listener)];
    return () => {
      for (const off of offs) off();
    };
  }
  status(id: string, state: "ready" | "failed"): void {
    const status = state === "ready" ? { state } : { state, reason: "port 5173 is taken" };
    this.servers.emit({ type: "servers.status", data: { id, project: "p1", status, generation: 1 } });
  }
}

const settle = () => new Promise((done) => setTimeout(done));

describe("TryIt", () => {
  it("starts every server in the agent's copy, waits for the first, and shows it in that agent's browser", async () => {
    const core = new Core();
    core.servers.definitions = [
      { name: "web", command: ["pnpm", "dev"], port: 5173 },
      { name: "api", command: ["cargo", "run"], port: 8080 },
    ];
    const tryIt = new TryIt(core, "p1", "w1");
    await tryIt.load();
    expect(tryIt.available).toBe(true);
    const run = tryIt.run();
    await settle();
    expect(tryIt.state).toEqual({ kind: "starting", name: "web" });
    const started = core.servers.calls.filter((c) => c.method === "servers.start").map((c) => c.params);
    expect(started).toEqual([
      { project: "p1", name: "web", work_dir: "w1" },
      { project: "p1", name: "api", work_dir: "w1" },
    ]);
    expect(core.browser.sent("browser.open")).toEqual([]);
    core.status("srv1", "ready");
    await run;
    expect(core.browser.sent("browser.open")).toEqual([{ session: "w1", url: "http://localhost:5173/" }]);
    const browsers = sessionBrowsers(core);
    expect(browsers.shown).toBe(true);
    expect(browsers.wanted?.session).toBe("w1");
    expect(tryIt.state).toEqual({ kind: "idle" });

    // Again: nothing starts twice, and the open page comes back on screen.
    await tryIt.run();
    expect(core.servers.calls.filter((c) => c.method === "servers.start")).toHaveLength(2);
    expect(core.browser.sent("browser.open")).toHaveLength(1);
    tryIt.dispose();
  });

  it("says when the server stops before it is ready, and opens nothing", async () => {
    const core = new Core();
    const tryIt = new TryIt(core, "p1", "w1");
    await tryIt.load();
    const run = tryIt.run();
    await settle();
    core.status("srv1", "failed");
    await run;
    expect(tryIt.state).toEqual({
      kind: "failed",
      message: "web stopped before it was ready. Its output is in Servers.",
    });
    expect(core.browser.sent("browser.open")).toEqual([]);
  });

  it("never runs a command unseen, and sends the person to Servers to see it", async () => {
    const core = new Core();
    core.servers.confirms = true;
    const tryIt = new TryIt(core, "p1", "w1");
    await tryIt.load();
    await tryIt.run();
    expect(tryIt.state).toEqual({ kind: "failed", message: "Start web in Servers to see its command first." });
    expect(core.servers.servers).toEqual([]);
    expect(core.servers.calls.some((c) => c.method === "servers.start" && "confirm" in c.params)).toBe(false);
    expect(core.browser.sent("browser.open")).toEqual([]);
    tryIt.dispose();
  });

  it("is not offered without servers, or where the agent's browser cannot run", async () => {
    const core = new Core();
    core.browser.status.set("w1", { state: "refused", code: "no_chromium", reason: "no browser" });
    const refused = new TryIt(core, "p1", "w1");
    await refused.load();
    expect(refused.available).toBe(false);
    core.servers.definitions = [];
    const none = new TryIt(core, "p1", "w2");
    await none.load();
    expect(none.available).toBe(false);
  });
});
