// Pairing (ADR 0014): the QR code opens `https://<computer>/#pair=<secret>`.
// The phone makes its key, sends the public half with the secret, and waits
// while the person compares the code and clicks Allow on the computer.

import { type Identity, makeKey, pairingCode, publicKey } from "./identity";

/** The secret in `hash` (`#pair=...`), or null. */
export function pairSecret(hash: string): string | null {
  const match = /^#pair=([A-Za-z0-9_-]{16,128})$/.exec(hash);
  return match?.[1] ?? null;
}

/** What a pasted text gives: the secret, or why it is not a pairing link here. */
export type Pasted = { secret: string } | { problem: string };

/**
 * The secret in a pasted pairing link, if it is a link to `origin`. A fall
 * back for the Home Screen app on an iPhone, which keeps its own storage
 * and cannot be opened by the camera, when Safari's hand-off did not reach it.
 */
export function pairLink(text: string, origin: string): Pasted {
  let url: URL;
  try {
    url = new URL(text.trim());
  } catch {
    return { problem: "That is not a link. In the camera, press and hold the code's link and choose Copy." };
  }
  if (url.origin !== origin) {
    return { problem: `That link is for ${url.host}, and this app opens ${new URL(origin).host}. Scan a new code.` };
  }
  const secret = pairSecret(url.hash);
  return secret ? { secret } : { problem: "That link has no pairing code. Copy the link of the code itself." };
}

/**
 * Safari on an iPhone hands the secret to the Home Screen app: iOS copies
 * the site's cookies into the app when it is added. `__Host-`: only this
 * HTTPS origin can set it, so plain HTTP on the way cannot plant one. Gone
 * after 5 minutes, like the code, and taken once.
 */
export const HAND_OFF = "__Host-ovra_pair";

export interface CookieJar {
  get(): string;
  set(cookie: string): void;
}

export const documentJar: CookieJar = {
  get: () => document.cookie,
  set: (cookie) => {
    // biome-ignore lint/suspicious/noDocumentCookie: Safari has no Cookie Store API before iOS 18.4, and iOS copies cookies, not storage
    document.cookie = cookie;
  },
};

export function handOff(secret: string, jar: CookieJar = documentJar): void {
  jar.set(`${HAND_OFF}=${secret}; Max-Age=300; Path=/; Secure; SameSite=Strict`);
}

/** The secret Safari handed off, once: it is cleared as it is read. */
export function takeHandOff(jar: CookieJar = documentJar): string | null {
  const found = jar
    .get()
    .split(";")
    .map((c) => c.trim())
    .find((c) => c.startsWith(`${HAND_OFF}=`));
  if (!found) return null;
  jar.set(`${HAND_OFF}=; Max-Age=0; Path=/; Secure; SameSite=Strict`);
  return pairSecret(`#pair=${found.slice(HAND_OFF.length + 1)}`);
}

/** `waiting`: the key is made and `code` is what the computer should show. */
export type PairStep =
  | { kind: "waiting"; code: string }
  | { kind: "paired"; identity: Identity }
  | { kind: "failed"; message: string };

/**
 * Pairs with the computer at `origin`. `post` is `fetch` in the app. Calls
 * `onStep` with the code first, then the outcome.
 */
export async function pair(
  origin: string,
  secret: string,
  name: string,
  onStep: (step: PairStep) => void,
  post: typeof fetch = fetch,
): Promise<void> {
  let key: CryptoKeyPair;
  let raw: string;
  try {
    key = await makeKey();
    raw = await publicKey(key);
  } catch {
    onStep({ kind: "failed", message: "This browser cannot make a key. Open the page in Safari or Chrome." });
    return;
  }
  onStep({ kind: "waiting", code: await pairingCode(secret, raw) });
  let response: Response;
  try {
    response = await post(`${origin}/api/pair`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ secret, key: raw, name }),
    });
  } catch {
    onStep({ kind: "failed", message: "The computer cannot be reached. Check that the phone is on the same network." });
    return;
  }
  if (!response.ok) {
    const text = response.status === 403 ? await response.text().catch(() => "") : "";
    onStep({ kind: "failed", message: failure(response.status, text) });
    return;
  }
  const body = (await response.json()) as { device: string; name: string };
  onStep({ kind: "paired", identity: { device: body.device, name: body.name, origin, key } });
}

function failure(status: number, text: string): string {
  if (status === 429) return "Too many tries. Wait a minute, then scan a new code.";
  if (status === 403 && text.includes("did not allow")) return "The computer did not allow this phone.";
  if (status === 403) return "This code does not work any more. Show a new one on the computer and scan it again.";
  return `Pairing failed (${status}).`;
}
