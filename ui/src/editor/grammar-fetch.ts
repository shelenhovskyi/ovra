// Grammars not built into Ovra (`languages/downloads.json`): the core fetches
// each on first use, checks it against its pinned hash and keeps it. Until
// one arrives, or while offline, the file shows as plain text.

import type { Transport } from "../lib/transport";

let transport: Pick<Transport, "call"> | null = null;
const fetched = new Map<string, Promise<Uint8Array>>();

/** Fetches grammars through `t`; called once at start. */
export function fetchGrammarsWith(t: Pick<Transport, "call">): void {
  transport = t;
  fetched.clear();
}

/** The grammar `file`, fetched once per run; a failed fetch is tried again next time. */
export function fetchedGrammar(file: string): Promise<Uint8Array> {
  let bytes = fetched.get(file);
  if (!bytes) {
    const via = transport;
    if (!via) return Promise.reject(new Error(`grammar ${file} is not built in`));
    bytes = via.call({ method: "grammars.get", params: { file } }).then(({ data }) => fromBase64(data.base64));
    fetched.set(file, bytes);
    bytes.catch(() => fetched.delete(file));
  }
  return bytes;
}

function fromBase64(text: string): Uint8Array {
  const raw = atob(text);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return bytes;
}
