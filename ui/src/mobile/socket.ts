// The phone's connection to the computer: a WebSocket that proves this phone
// by signing the server's challenge, then carries the usual frames
// (`lib/transport.ts`). The server ends each one after 15 minutes; the
// transport opens a new one and the phone signs again.

import type { Request } from "../lib/protocol";
import { connectSocket, type Link, type SocketLike } from "../lib/transport";
import { challengeText, type Identity, sign } from "./identity";

/** The part of `WebSocket` used here, so tests can pass a fake. */
export interface RawSocket {
  send(data: string): void;
  close(): void;
  addEventListener(type: "close", listener: () => void): void;
  addEventListener(type: "message", listener: (event: { data: unknown }) => void): void;
}

type Message = { data: unknown };

/**
 * A socket that reports `open` only once the computer accepted the
 * signature. `onUnpaired` runs when the computer no longer knows this phone.
 */
export class SignedSocket implements SocketLike {
  private step: "challenge" | "proof" | "open" | "closed" = "challenge";
  private readonly opens = new Set<() => void>();
  private readonly closes = new Set<() => void>();
  private readonly messages = new Set<(event: Message) => void>();

  constructor(
    private readonly raw: RawSocket,
    private readonly identity: Identity,
    private readonly onUnpaired: () => void,
  ) {
    raw.addEventListener("message", (event) => void this.receive(String(event.data)));
    raw.addEventListener("close", () => {
      if (this.step === "closed") return;
      this.step = "closed";
      for (const listener of this.closes) listener();
    });
  }

  send(data: string): void {
    if (this.step === "open") this.raw.send(data);
  }

  close(): void {
    this.raw.close();
  }

  addEventListener(type: "open" | "close", listener: () => void): void;
  addEventListener(type: "message", listener: (event: Message) => void): void;
  addEventListener(type: "open" | "close" | "message", listener: (event: Message) => void): void {
    if (type === "message") this.messages.add(listener);
    else (type === "open" ? this.opens : this.closes).add(listener as () => void);
  }

  private async receive(text: string): Promise<void> {
    if (this.step === "open") {
      for (const listener of this.messages) listener({ data: text });
      return;
    }
    let frame: { challenge?: unknown; paired?: unknown; error?: unknown };
    try {
      frame = JSON.parse(text) as typeof frame;
    } catch {
      this.raw.close();
      return;
    }
    if (this.step === "challenge" && typeof frame.challenge === "string") {
      this.step = "proof";
      const signature = await sign(this.identity.key, challengeText(this.identity.origin, frame.challenge));
      this.raw.send(JSON.stringify({ device: this.identity.device, signature }));
    } else if (this.step === "proof" && typeof frame.paired === "string") {
      this.step = "open";
      for (const listener of this.opens) listener();
    } else {
      if (frame.error === "not_paired") this.onUnpaired();
      this.raw.close();
    }
  }
}

/** A socket that never opens: what the transport gets once this phone is unpaired, so it stops trying. */
const silent: SocketLike = { send: () => {}, addEventListener: () => {} };

/**
 * How long the computer has to answer `phone.ping` before the socket counts
 * as dead. On a LAN it answers in milliseconds; a socket whose network went
 * away (the phone slept, or moved from Wi-Fi to cellular) stays "open" for
 * half a minute or more and never answers.
 */
export const PROBE_MS = 4000;
/** While the app is on screen, the socket is checked this often. */
export const HEARTBEAT_MS = 25_000;

/** The phone's transport: a `Link` that can be asked to make sure it is alive. */
export type PhoneLink = Link & {
  /**
   * Makes sure the phone is connected now: a socket that is not open is
   * replaced at once (no waiting out the retry delay); an open one must
   * answer within `PROBE_MS`, else it is replaced. Safe to call often.
   */
  check(): void;
};

/**
 * The transport for a paired phone. `open` makes the raw socket (a
 * `WebSocket` to `wss://<computer>/ws` in the app).
 */
export function connectPhone(identity: Identity, open: () => RawSocket, onUnpaired: () => void): PhoneLink {
  let unpaired = false;
  const lost = () => {
    if (unpaired) return;
    unpaired = true;
    onUnpaired();
  };
  // A phone has no token for the computer to refuse: a socket closed before
  // it opened is a busy or briefly unreachable computer (right after
  // pairing, Safari's and the app's own connections can fill this phone's
  // share for a moment), so it keeps trying. Being forgotten is said
  // outright (`not_paired`).
  const serverUp = () => Promise.resolve(false);
  const link = connectSocket(() => (unpaired ? silent : new SignedSocket(open(), identity, lost)), serverUp);
  let status = "connecting";
  link.onStatus((next) => (status = next));
  let probing = false;
  const check = () => {
    if (unpaired || probing) return;
    if (status !== "open") {
      link.restart();
      return;
    }
    probing = true;
    let answered = false;
    // Any answer proves the socket alive, an error too (a computer from
    // before `phone.ping` says it does not know it).
    const ping = { method: "phone.ping" } as unknown as Request;
    link.call(ping).then(
      () => (answered = true),
      () => (answered = true),
    );
    setTimeout(() => {
      probing = false;
      if (!answered && status === "open") link.restart();
    }, PROBE_MS);
  };
  return Object.assign(link, { check });
}

/** The page events `watchLink` listens to; `window` and `document` in the app. */
export type Page = {
  addEventListener(type: string, listener: () => void): void;
  removeEventListener(type: string, listener: () => void): void;
  /** Whether the app is on screen. */
  visible(): boolean;
};

/**
 * Checks the link whenever the phone may have lost it without hearing: the
 * app comes back on screen or from the back-forward cache, the network
 * comes back, and every `HEARTBEAT_MS` while on screen (timers stop while
 * the app is put away). Returns the function that stops watching.
 */
export function watchLink(link: Pick<PhoneLink, "check">, page: Page): () => void {
  const back = () => {
    if (page.visible()) link.check();
  };
  const types = ["visibilitychange", "pageshow", "online", "focus"];
  for (const type of types) page.addEventListener(type, back);
  const beat = setInterval(back, HEARTBEAT_MS);
  return () => {
    for (const type of types) page.removeEventListener(type, back);
    clearInterval(beat);
  };
}

/** The WebSocket address of the computer at `origin`. */
export function socketUrl(origin: string): string {
  return `${origin.replace(/^http/, "ws")}/ws`;
}
