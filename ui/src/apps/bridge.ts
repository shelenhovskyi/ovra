// The host side of one tool server screen's postMessage bridge (MCP Apps,
// docs/specs/mcp-apps.md, "The bridge"). It reads only JSON-RPC 2.0 with a
// method on the list below; the frame's source and origin are checked by
// the caller before a message reaches it. Calls of the server go to the
// core (`apps.call`), which decides them; a message or a link only counts
// right after the person clicked in the screen.

/** The MCP Apps protocol version Ovra speaks. */
export const PROTOCOL_VERSION = "2026-01-26";
/** The tallest a screen grows; past it, it scrolls inside. */
export const MAX_HEIGHT = 640;
/** A screen's message to the reply box is cut to this many characters. */
const MAX_MESSAGE = 4096;
/** How long a screen may take to answer teardown before its frame goes anyway. */
export const TEARDOWN_WAIT_MS = 500;
const TEARDOWN_ID = "ovra-teardown";

const METHODS = new Set([
  "ui/initialize",
  "ui/notifications/initialized",
  "ui/notifications/size-changed",
  "ui/message",
  "ui/open-link",
  "tools/call",
  "resources/read",
  "ping",
]);

/** What the bridge needs of the page around the frame. */
export type BridgeHost = {
  /** Posts `message` to the frame, at its origin only. */
  post(message: unknown): void;
  /** The screen's call of its server, through the core; rejects with why. */
  call(method: string, params: unknown): Promise<unknown>;
  /** The tool call's input and result, for the screen. */
  data(): Promise<{ input: unknown; result: unknown | null }>;
  /** `dark` or `light`. */
  theme(): "dark" | "light";
  /** The frame's width in pixels. */
  width(): number;
  /** The screen asks for this height, already capped. */
  resize(height: number): void;
  /** Whether the person clicked in the screen a moment ago. */
  activated(): boolean;
  /** Puts `text` into the task's reply box if it is empty; false if not. */
  draft(text: string): boolean;
  /** Opens an `https:` link in the person's browser. */
  open(url: string): Promise<void>;
};

type Incoming = { jsonrpc: "2.0"; id?: string | number; method: string; params?: unknown };

function incoming(data: unknown): Incoming | null {
  if (typeof data !== "object" || data === null) return null;
  const message = data as Record<string, unknown>;
  if (message.jsonrpc !== "2.0" || typeof message.method !== "string" || !METHODS.has(message.method)) return null;
  const id = message.id;
  if (id !== undefined && typeof id !== "string" && typeof id !== "number") return null;
  return message as Incoming;
}

function isTeardownAnswer(data: unknown): boolean {
  if (typeof data !== "object" || data === null) return false;
  const message = data as Record<string, unknown>;
  return message.jsonrpc === "2.0" && message.id === TEARDOWN_ID && !("method" in message);
}

function field(params: unknown, name: string): unknown {
  return typeof params === "object" && params !== null ? (params as Record<string, unknown>)[name] : undefined;
}

export class ScreenBridge {
  /** The screen said `initialized`: from now on Ovra may post to it. */
  private ready = false;
  /** Let go: nothing more is posted. */
  private torn = false;
  private letGo: (() => void) | null = null;

  constructor(
    private readonly server: string,
    private readonly host: BridgeHost,
  ) {}

  /** Handles one message from the frame. */
  async receive(data: unknown): Promise<void> {
    if (this.letGo && isTeardownAnswer(data)) {
      this.letGo();
      return;
    }
    const message = incoming(data);
    if (!message) return;
    const { id, method, params } = message;
    if (id === undefined) {
      await this.notified(method, params);
      return;
    }
    try {
      this.answer(id, { result: await this.request(method, params) });
    } catch (err) {
      const text = err instanceof Error ? err.message : String(err);
      this.answer(id, { error: { code: -32000, message: text } });
    }
  }

  /**
   * Asks the screen to let go before its frame is removed, once it is ready; resolves when it answered, or after
   * [`TEARDOWN_WAIT_MS`]. The frame must stay until then: a message to a removed frame is never read.
   */
  teardown(): Promise<void> {
    if (!this.ready || this.torn) return Promise.resolve();
    this.torn = true;
    return new Promise((resolve) => {
      const done = (): void => {
        clearTimeout(timer);
        this.letGo = null;
        resolve();
      };
      const timer = setTimeout(done, TEARDOWN_WAIT_MS);
      this.letGo = done;
      this.host.post({
        jsonrpc: "2.0",
        id: TEARDOWN_ID,
        method: "ui/resource-teardown",
        params: { reason: "Ovra closed the screen" },
      });
    });
  }

  private answer(id: string | number, body: { result: unknown } | { error: unknown }): void {
    if (this.torn) return;
    // A request answers whether or not `initialized` came: it asked.
    this.host.post({ jsonrpc: "2.0", id, ...body });
  }

  private async notified(method: string, params: unknown): Promise<void> {
    if (method === "ui/notifications/size-changed") {
      const height = field(params, "height");
      if (typeof height === "number" && Number.isFinite(height) && height > 0) {
        this.host.resize(Math.min(Math.ceil(height), MAX_HEIGHT));
      }
      return;
    }
    if (method !== "ui/notifications/initialized" || this.ready) return;
    this.ready = true;
    let data: { input: unknown; result: unknown | null };
    try {
      data = await this.host.data();
    } catch {
      // The session ended or the core has no screens: the screen gets nothing.
      return;
    }
    if (this.torn) return;
    const { input, result } = data;
    this.host.post({ jsonrpc: "2.0", method: "ui/notifications/tool-input", params: { arguments: input ?? {} } });
    if (result !== null) this.host.post({ jsonrpc: "2.0", method: "ui/notifications/tool-result", params: result });
  }

  private async request(method: string, params: unknown): Promise<unknown> {
    switch (method) {
      case "ui/initialize":
        return {
          protocolVersion: PROTOCOL_VERSION,
          hostCapabilities: { openLinks: {}, serverTools: {}, serverResources: {} },
          hostInfo: { name: "Ovra", version: "1" },
          hostContext: {
            theme: this.host.theme(),
            displayMode: "inline",
            availableDisplayModes: ["inline"],
            containerDimensions: { width: this.host.width(), maxHeight: MAX_HEIGHT },
          },
        };
      case "ping":
        return {};
      case "tools/call":
      case "resources/read":
        return this.host.call(method, params);
      case "ui/message":
        return this.message(params);
      case "ui/open-link":
        return this.link(params);
      default:
        throw new Error(`Ovra does not answer ${method}`);
    }
  }

  private message(params: unknown): object {
    if (!this.host.activated()) throw new Error("A screen sends a message only right after a click in it");
    const content = field(params, "content");
    const parts = Array.isArray(content) ? content : [];
    const text = parts
      .map((part) => (field(part, "type") === "text" ? field(part, "text") : null))
      .filter((part): part is string => typeof part === "string")
      .join("\n")
      .trim()
      .slice(0, MAX_MESSAGE);
    if (!text) throw new Error("A message needs text");
    if (!this.host.draft(`From ${this.server}: ${text}`)) throw new Error("The reply box is not empty");
    return {};
  }

  private async link(params: unknown): Promise<object> {
    if (!this.host.activated()) throw new Error("A screen opens a link only right after a click in it");
    const url = field(params, "url");
    let parsed: URL | null = null;
    try {
      parsed = typeof url === "string" ? new URL(url) : null;
    } catch {
      parsed = null;
    }
    if (parsed?.protocol !== "https:") throw new Error("Only https links open");
    await this.host.open(parsed.href);
    return {};
  }
}
