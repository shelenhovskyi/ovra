import { describe, expect, it, vi } from "vitest";
import { type BridgeHost, MAX_HEIGHT, ScreenBridge, TEARDOWN_WAIT_MS } from "./bridge";

function host(over: Partial<BridgeHost> = {}): BridgeHost & { posted: unknown[] } {
  const posted: unknown[] = [];
  return {
    posted,
    post: (message) => posted.push(message),
    call: vi.fn(async (method: string, params: unknown) => ({ method, params })),
    data: async () => ({ input: { q: "sales" }, result: { structuredContent: { n: 3 } } }),
    theme: () => "dark",
    width: () => 700,
    resize: vi.fn(),
    activated: () => true,
    draft: vi.fn(() => true),
    open: vi.fn(async () => {}),
    ...over,
  };
}

const request = (id: number, method: string, params: unknown = {}) => ({ jsonrpc: "2.0", id, method, params });

describe("ScreenBridge", () => {
  it("answers initialize with only theme, width and inline, and sends the call after initialized", async () => {
    const h = host();
    const bridge = new ScreenBridge("docs", h);
    await bridge.receive(request(1, "ui/initialize", { protocolVersion: "2026-01-26" }));
    expect(h.posted).toEqual([
      {
        jsonrpc: "2.0",
        id: 1,
        result: {
          protocolVersion: "2026-01-26",
          hostCapabilities: { openLinks: {}, serverTools: {}, serverResources: {} },
          hostInfo: { name: "Ovra", version: "1" },
          hostContext: {
            theme: "dark",
            displayMode: "inline",
            availableDisplayModes: ["inline"],
            containerDimensions: { width: 700, maxHeight: MAX_HEIGHT },
          },
        },
      },
    ]);
    // Nothing is posted unasked before `initialized`.
    bridge.teardown();
    expect(h.posted).toHaveLength(1);
    await bridge.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized" });
    await bridge.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized" });
    expect(h.posted.slice(1)).toEqual([
      { jsonrpc: "2.0", method: "ui/notifications/tool-input", params: { arguments: { q: "sales" } } },
      { jsonrpc: "2.0", method: "ui/notifications/tool-result", params: { structuredContent: { n: 3 } } },
    ]);
    bridge.teardown();
    expect(h.posted[3]).toMatchObject({ method: "ui/resource-teardown" });
  });

  it("ignores what is not JSON-RPC on its list and refuses the rest it does not do", async () => {
    const h = host();
    const bridge = new ScreenBridge("docs", h);
    for (const junk of [
      null,
      "x",
      { method: "ping", id: 1 },
      request(2, "sampling/createMessage"),
      { jsonrpc: "2.0", id: {}, method: "ping" },
    ]) {
      await bridge.receive(junk);
    }
    expect(h.posted).toEqual([]);
    await bridge.receive(request(3, "ping"));
    expect(h.posted).toEqual([{ jsonrpc: "2.0", id: 3, result: {} }]);
  });

  it("passes the server's tools and resources to the core and returns its answer or why not", async () => {
    const h = host({
      call: vi.fn(async (method: string) => {
        if (method === "resources/read") throw new Error("The person did not allow this call.");
        return { content: [] };
      }),
    });
    const bridge = new ScreenBridge("docs", h);
    await bridge.receive(request(1, "tools/call", { name: "refresh", arguments: {} }));
    await bridge.receive(request(2, "resources/read", { uri: "ui://docs/x" }));
    expect(h.call).toHaveBeenCalledWith("tools/call", { name: "refresh", arguments: {} });
    expect(h.posted).toEqual([
      { jsonrpc: "2.0", id: 1, result: { content: [] } },
      { jsonrpc: "2.0", id: 2, error: { code: -32000, message: "The person did not allow this call." } },
    ]);
  });

  it("caps the height it asks for", async () => {
    const h = host();
    const bridge = new ScreenBridge("docs", h);
    for (const height of [120.2, 5000, -1, "9"]) {
      await bridge.receive({ jsonrpc: "2.0", method: "ui/notifications/size-changed", params: { height } });
    }
    expect(vi.mocked(h.resize).mock.calls).toEqual([[121], [MAX_HEIGHT]]);
  });

  it("drafts a message and opens an https link only right after a click", async () => {
    let clicked = false;
    const h = host({ activated: () => clicked });
    const bridge = new ScreenBridge("docs", h);
    const say = request(1, "ui/message", { role: "user", content: [{ type: "text", text: "Show Q3" }] });
    await bridge.receive(say);
    await bridge.receive(request(2, "ui/open-link", { url: "https://example.com/a" }));
    expect(h.draft).not.toHaveBeenCalled();
    expect(h.open).not.toHaveBeenCalled();
    clicked = true;
    await bridge.receive(say);
    await bridge.receive(request(3, "ui/open-link", { url: "https://example.com/a" }));
    await bridge.receive(request(4, "ui/open-link", { url: "file:///etc/passwd" }));
    expect(h.draft).toHaveBeenCalledWith("From docs: Show Q3");
    expect(h.open).toHaveBeenCalledWith("https://example.com/a");
    expect(h.open).toHaveBeenCalledTimes(1);
    expect(h.posted.map((m) => ("error" in (m as object) ? "error" : "ok"))).toEqual([
      "error",
      "error",
      "ok",
      "ok",
      "error",
    ]);
  });

  it("posts nothing more once let go, and nothing when the call's data cannot be read", async () => {
    const h = host({ data: async () => Promise.reject(new Error("closed")) });
    const bridge = new ScreenBridge("docs", h);
    await bridge.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized" });
    expect(h.posted).toEqual([]);
    bridge.teardown();
    bridge.teardown();
    await bridge.receive(request(5, "ping"));
    expect(h.posted).toHaveLength(1);
    expect(h.posted[0]).toMatchObject({ method: "ui/resource-teardown" });
  });

  it("waits for the screen's answer to teardown, or a moment at most", async () => {
    vi.useFakeTimers();
    try {
      const h = host();
      const answered = new ScreenBridge("docs", h);
      await answered.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized" });
      let done = false;
      void answered.teardown().then(() => (done = true));
      await answered.receive({ jsonrpc: "2.0", id: "ovra-teardown", result: {} });
      await Promise.resolve();
      expect(done).toBe(true);
      const silent = new ScreenBridge("docs", host());
      await silent.receive({ jsonrpc: "2.0", method: "ui/notifications/initialized" });
      done = false;
      void silent.teardown().then(() => (done = true));
      await vi.advanceTimersByTimeAsync(TEARDOWN_WAIT_MS - 1);
      expect(done).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      expect(done).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});
