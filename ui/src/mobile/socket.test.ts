import "./test-crypto";
import { afterEach, expect, it, vi } from "vitest";
import { fromBase64url, type Identity, makeKey } from "./identity";
import { connectPhone, HEARTBEAT_MS, PROBE_MS, type RawSocket, SignedSocket, socketUrl, watchLink } from "./socket";

class FakeRaw implements RawSocket {
  sent: string[] = [];
  closed = false;
  private onMessage: ((e: { data: unknown }) => void) | null = null;
  private onClose: (() => void) | null = null;
  send(data: string) {
    this.sent.push(data);
  }
  close() {
    this.closed = true;
    this.onClose?.();
  }
  addEventListener(type: "close" | "message", listener: (e: { data: unknown }) => void) {
    if (type === "message") this.onMessage = listener;
    else this.onClose = listener as () => void;
  }
  receive(frame: unknown) {
    this.onMessage?.({ data: JSON.stringify(frame) });
  }
}

async function identity(): Promise<Identity> {
  return { device: "d1", name: "iPhone", origin: "https://192.168.1.20:52044", key: await makeKey() };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("opens only after the computer accepts the signed challenge", async () => {
  const id = await identity();
  const raw = new FakeRaw();
  const socket = new SignedSocket(raw, id, () => {});
  const events: string[] = [];
  socket.addEventListener("open", () => events.push("open"));
  socket.addEventListener("message", (e) => events.push(String(e.data)));
  socket.send("too early");
  raw.receive({ challenge: "c1" });
  await vi.waitFor(() => expect(raw.sent).toHaveLength(1));
  const proof = JSON.parse(raw.sent[0] ?? "") as { device: string; signature: string };
  expect(proof.device).toBe("d1");
  const ok = await crypto.subtle.verify(
    { name: "ECDSA", hash: "SHA-256" },
    id.key.publicKey,
    fromBase64url(proof.signature),
    new TextEncoder().encode("ovra-companion-v1\nhttps://192.168.1.20:52044\nc1"),
  );
  expect(ok).toBe(true);
  expect(events).toEqual([]);
  raw.receive({ paired: "iPhone" });
  await vi.waitFor(() => expect(events).toEqual(["open"]));
  raw.receive({ event: { type: "info.ready" } });
  await vi.waitFor(() => expect(events).toHaveLength(2));
  socket.send("frame");
  expect(raw.sent.at(-1)).toBe("frame");
});

it("keeps trying when sockets close before they open, as right after pairing", async () => {
  vi.useFakeTimers();
  // The computer answers plain requests the whole time.
  vi.stubGlobal("fetch", () => Promise.resolve(new Response(null)));
  const id = await identity();
  const opened: FakeRaw[] = [];
  const statuses: string[] = [];
  const router = connectPhone(
    id,
    () => {
      const raw = new FakeRaw();
      opened.push(raw);
      return raw;
    },
    () => {},
  );
  router.onStatus?.((status) => statuses.push(status));
  for (let i = 0; i < 4; i++) {
    opened.at(-1)?.close();
    await vi.advanceTimersByTimeAsync(10_000);
  }
  expect(opened).toHaveLength(5);
  expect(statuses).not.toContain("refused");
  opened.at(-1)?.receive({ challenge: "c1" });
  await vi.waitFor(() => expect(opened.at(-1)?.sent).toHaveLength(1));
  opened.at(-1)?.receive({ paired: "iPhone" });
  await vi.waitFor(() => expect(statuses.at(-1)).toBe("open"));
});

it("tells the app when the computer forgot this phone and stops trying", async () => {
  vi.useFakeTimers();
  const id = await identity();
  const opened: FakeRaw[] = [];
  const unpaired = vi.fn();
  connectPhone(
    id,
    () => {
      const raw = new FakeRaw();
      opened.push(raw);
      return raw;
    },
    unpaired,
  );
  opened[0]?.receive({ challenge: "c1" });
  await vi.waitFor(() => expect(opened[0]?.sent).toHaveLength(1));
  opened[0]?.receive({ error: "not_paired" });
  await vi.waitFor(() => expect(unpaired).toHaveBeenCalledOnce());
  expect(opened[0]?.closed).toBe(true);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(opened).toHaveLength(1);
});

it("closes on anything but the handshake it expects", async () => {
  const raw = new FakeRaw();
  new SignedSocket(raw, await identity(), () => {});
  raw.receive({ paired: "early" });
  expect(raw.closed).toBe(true);
  expect(socketUrl("https://192.168.1.20:52044")).toBe("wss://192.168.1.20:52044/ws");
  expect(socketUrl("http://127.0.0.1:7777")).toBe("ws://127.0.0.1:7777/ws");
});

/** Lets `raw` through the handshake, as a computer that knows this phone. */
async function accept(raw: FakeRaw | undefined): Promise<void> {
  raw?.receive({ challenge: "c" });
  await vi.waitFor(() => expect(raw?.sent.length).toBeGreaterThan(0));
  raw?.receive({ paired: "iPhone" });
}

async function link() {
  const opened: FakeRaw[] = [];
  const statuses: string[] = [];
  const phone = connectPhone(
    await identity(),
    () => {
      const raw = new FakeRaw();
      opened.push(raw);
      return raw;
    },
    () => {},
  );
  phone.onStatus((status) => statuses.push(status));
  return { phone, opened, statuses };
}

// The whole class "the phone stays stuck reconnecting": whatever the socket
// was doing when the phone came back (open but dead, waiting out a long
// retry delay, stuck mid-handshake), one check makes it open again within
// PROBE_MS, never after the retry delay or the OS's own socket timeout.
for (const [name, before] of [
  [
    "an open socket whose network went away",
    async ({ opened }: Awaited<ReturnType<typeof link>>) => {
      await accept(opened[0]);
    },
  ],
  [
    "a closed socket waiting out the longest retry delay",
    async ({ opened }: Awaited<ReturnType<typeof link>>) => {
      await accept(opened[0]);
      for (let i = 0; i < 8; i++) {
        opened.at(-1)?.close();
        await vi.advanceTimersByTimeAsync(0);
        await vi.advanceTimersByTimeAsync(2 ** i * 250);
      }
      opened.at(-1)?.close();
    },
  ],
  ["a socket stuck in its handshake", async () => {}],
] as const) {
  it(`a check opens the link at once after ${name}`, async () => {
    vi.useFakeTimers();
    const state = await link();
    await before(state);
    const before_count = state.opened.length;
    const resyncs: string[] = [];
    state.phone.onEvent((event) => resyncs.push(event.type));
    state.phone.check();
    await vi.advanceTimersByTimeAsync(PROBE_MS);
    expect(state.opened.length).toBeGreaterThan(before_count);
    expect(state.opened.at(-2)?.closed).toBe(true);
    await accept(state.opened.at(-1));
    await vi.waitFor(() => expect(state.statuses.at(-1)).toBe("open"));
    expect(state.opened.length).toBe(before_count + 1);
  });
}

it("keeps a socket that answers the check, and reads everything again after a restart", async () => {
  vi.useFakeTimers();
  const { phone, opened, statuses } = await link();
  await accept(opened[0]);
  await vi.waitFor(() => expect(statuses.at(-1)).toBe("open"));
  phone.check();
  const ping = JSON.parse(opened[0]?.sent.at(-1) ?? "{}") as { id: number; method: string };
  expect(ping.method).toBe("phone.ping");
  opened[0]?.receive({ id: ping.id, result: null });
  await vi.advanceTimersByTimeAsync(PROBE_MS);
  expect(opened).toHaveLength(1);
  expect(opened[0]?.closed).toBe(false);

  const events: string[] = [];
  phone.onEvent((event) => events.push(event.type));
  phone.check();
  await vi.advanceTimersByTimeAsync(PROBE_MS);
  await accept(opened[1]);
  await vi.waitFor(() => expect(events).toEqual(["info.resync"]));
});

it("checks when the app comes back on screen or the network returns, and on a beat while shown", () => {
  vi.useFakeTimers();
  const listeners = new Map<string, () => void>();
  let visible = false;
  const check = vi.fn();
  const stop = watchLink(
    { check },
    {
      addEventListener: (type, listener) => listeners.set(type, listener),
      removeEventListener: (type) => listeners.delete(type),
      visible: () => visible,
    },
  );
  listeners.get("visibilitychange")?.();
  vi.advanceTimersByTime(HEARTBEAT_MS);
  expect(check).not.toHaveBeenCalled();
  visible = true;
  for (const type of ["visibilitychange", "pageshow", "online", "focus"]) listeners.get(type)?.();
  expect(check).toHaveBeenCalledTimes(4);
  vi.advanceTimersByTime(HEARTBEAT_MS);
  expect(check).toHaveBeenCalledTimes(5);
  stop();
  expect(listeners.size).toBe(0);
  vi.advanceTimersByTime(HEARTBEAT_MS);
  expect(check).toHaveBeenCalledTimes(5);
});
