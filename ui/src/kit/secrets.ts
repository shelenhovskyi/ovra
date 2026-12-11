// Keys, passwords and access codes in what agents say and what their
// commands print are hidden on screen until the person presses them
// (owner, 2026-12-11: a lead pasted two links with personal access codes
// into a task's conversation). The agent is never stopped: this is only
// what the screen shows. The characters stay in the page, so copying,
// a code block's Copy and opening a link still give the real value; the
// screen draws dots (`.secret` in theme.css) until a press shows it.
//
// What counts: a value after a secret-named query parameter
// (`?code=`, `&token=`, `sig=`, ...), a secret header's value, a
// `password=`/`API_TOKEN:` assignment whose value has a digit, the
// password in `user:pass@host`, known token prefixes (the core's
// `audit::input::TOKEN_KINDS` and more), JWTs and private key blocks.

/** Where a secret value lies in a text: `[start, end)` in UTF-16 units. */
export type Span = { start: number; end: number };

/** One piece of a text: plain, or a secret value. */
export type Part = { text: string; secret: boolean };

/** Query parameters that carry a credential, compared in lower case. */
const PARAMS = [
  "code",
  "token",
  "access_token",
  "id_token",
  "refresh_token",
  "auth",
  "key",
  "api_key",
  "apikey",
  "secret",
  "client_secret",
  "password",
  "pass",
  "pwd",
  "sig",
  "signature",
  "x-amz-signature",
  "x-amz-credential",
  "x-amz-security-token",
  "x-goog-signature",
  "x-goog-credential",
  "session",
  "sessionid",
  "sid",
  "jwt",
  "otp",
];

/**
 * How known tokens start; each needs at least `MIN_TAIL` more characters.
 * Holds every prefix of the core's `TOKEN_KINDS` (`secrets.test.ts` reads
 * that list and checks it).
 */
export const TOKEN_PREFIXES = [
  "sk-",
  "sk_live_",
  "rk_live_",
  "ghp_",
  "gho_",
  "ghu_",
  "ghs_",
  "ghr_",
  "github_pat_",
  "glpat-",
  "xox",
  "AKIA",
  "ASIA",
  "AIza",
  "hf_",
  "npm_",
  "rpa_",
];
/** The shortest tail after a token prefix: a prefix alone is a word. */
const MIN_TAIL = 16;
/** AWS key ids are exactly this long after their prefix. */
const AWS_TAIL = 16;

const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\-]/g, "\\$&");

/** `?code=VALUE`: the value is group 1. */
const PARAM = new RegExp(`[?&#;](?:${PARAMS.map(literal).join("|")})=([^\\s&#"'<>\`)\\]\${}]{6,})`, "gi");
/** `Authorization: Bearer VALUE`, `Cookie: VALUE`, `X-Api-Key: VALUE`: the value is group 1. */
const HEADER =
  /\b(?:proxy-)?authorization["']?\s*:\s*["']?(?:(?:bearer|basic|token)\s+)?((?=[^\s"'\\]{8})[^\s"'\\]*\d[^\s"'\\]*)|\b(?:set-)?cookie["']?\s*:\s*["']?([^=\s"';]+=[^"'\r\n]{6,})|\bx-api-key["']?\s*:\s*["']?([^\s"'\\]{8,})/gi;
/** `Bearer VALUE` anywhere: group 1. */
const BEARER = /\bbearer\s+((?=[A-Za-z._~+/-]*\d)[A-Za-z0-9._~+/-]{16,}=*)/gi;
/** `API_TOKEN=VALUE`, `password: "VALUE"`: group 2 (group 1 is the quote). */
const ASSIGN =
  /\b[A-Za-z0-9_.-]*(?:password|passwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key)["']?\s*[:=]\s*(["']?)([^\s"'`,;(){}<>$%]{8,})\1/gi;
/** `scheme://user:PASSWORD@host`: group 1. */
const USERINFO = /\b[a-z][a-z0-9+.-]*:\/\/[^\s/:@]+:([^\s/@]+)@/gi;
/** A JWT: three base64url parts, the first a JSON header. */
const JWT = /\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}/g;
/** A private key block: its body is group 1. */
const PRIVATE_KEY = /-----BEGIN [A-Z ]*PRIVATE KEY-----([\s\S]*?)-----END [A-Z ]*PRIVATE KEY-----/g;
/** A known token prefix with its tail, not inside a longer word. */
const TOKEN = new RegExp(
  `(?<![A-Za-z0-9_-])(?:${TOKEN_PREFIXES.map(literal).join("|")})[A-Za-z0-9_-]{${AWS_TAIL},}`,
  "g",
);
/** Words that stand for a value rather than hold one (`password=changeme1`). */
const PLACEHOLDER =
  /^(?:\$\{[^}]*\}|\{\{[^}]*\}\}|x+|\*+|\.+|changeme\d*|example\w*|placeholder\w*|your[_-]\w*|redacted|<[^>]*>)$/i;

/** Cheap test first: most texts hold none of the marks any pattern needs. */
const MAYBE =
  /[=:@]|bearer|-----BEGIN|eyJ|sk-|sk_live_|rk_live_|gh[pousr]_|github_pat_|glpat-|xox|AKIA|ASIA|AIza|hf_|npm_|rpa_/i;

/** The secret values in `text`, in order, without overlaps. */
export function secretSpans(text: string): Span[] {
  if (!text || !MAYBE.test(text)) return [];
  const found: Span[] = [];
  const add = (match: RegExpExecArray, group: number) => {
    const value = match[group];
    if (value === undefined || match.index === undefined) return;
    if (PLACEHOLDER.test(value)) return;
    const start = match.index + match[0].lastIndexOf(value);
    found.push({ start, end: start + value.length });
  };
  for (const match of text.matchAll(PARAM)) add(match, 1);
  for (const match of text.matchAll(HEADER)) add(match, match[1] !== undefined ? 1 : match[2] !== undefined ? 2 : 3);
  for (const match of text.matchAll(BEARER)) add(match, 1);
  for (const match of text.matchAll(ASSIGN)) {
    // A value with a digit looks generated; `token: string` or `password: getPassword` does not.
    if (/\d/.test(match[2] ?? "") && !/^\d+$/.test(match[2] ?? "")) add(match, 2);
  }
  for (const match of text.matchAll(USERINFO)) add(match, 1);
  for (const match of text.matchAll(JWT)) add(match, 0);
  for (const match of text.matchAll(PRIVATE_KEY)) {
    const body = (match[1] ?? "").trim();
    if (body) {
      const start = (match.index ?? 0) + match[0].indexOf(body);
      found.push({ start, end: start + body.length });
    }
  }
  for (const match of text.matchAll(TOKEN)) {
    const prefix = TOKEN_PREFIXES.find((p) => match[0].startsWith(p)) ?? "";
    const tail = match[0].length - prefix.length;
    if (prefix === "AKIA" || prefix === "ASIA" ? tail === AWS_TAIL : tail >= MIN_TAIL) add(match, 0);
  }
  found.sort((a, b) => a.start - b.start || b.end - a.end);
  const merged: Span[] = [];
  for (const span of found) {
    const last = merged.at(-1);
    if (last && span.start <= last.end) last.end = Math.max(last.end, span.end);
    else merged.push({ ...span });
  }
  return merged;
}

/** `text` cut into plain and secret parts, in order; one plain part when it holds no secret. */
export function secretParts(text: string): Part[] {
  const spans = secretSpans(text);
  if (spans.length === 0) return [{ text, secret: false }];
  const parts: Part[] = [];
  let at = 0;
  for (const { start, end } of spans) {
    if (start > at) parts.push({ text: text.slice(at, start), secret: false });
    parts.push({ text: text.slice(start, end), secret: true });
    at = end;
  }
  if (at < text.length) parts.push({ text: text.slice(at), secret: false });
  return parts;
}

/** What stands for a hidden value where it cannot be pressed (a notification, words read out). */
export const HIDDEN_WORD = "••••••";

/** `text` with each secret value as dots: for places with no Show, like a system notification. */
export function withoutSecrets(text: string): string {
  return secretParts(text)
    .map((p) => (p.secret ? HIDDEN_WORD : p.text))
    .join("");
}

/** The words a hidden value gives on hover and to a screen reader; `Masked.svelte` uses them too. */
export const SHOW = "Hidden: press to show";
export const HIDDEN = "Hidden value";
const HIDE = "Press to hide";

/**
 * Gives `el` the marks of a hidden value: a press shows it (`toggleSecrets`).
 * Inside a link or a fold's line it is no control of its own (a control in a
 * control): a click still shows it, and the keyboard reaches the link.
 */
function markSecret(el: HTMLElement, inControl = false): void {
  el.className = "secret";
  el.title = SHOW;
  el.setAttribute("aria-label", HIDDEN);
  if (inControl) return;
  el.setAttribute("role", "button");
  el.tabIndex = 0;
  el.setAttribute("aria-pressed", "false");
}

/** Wraps each secret value in the text under `root` in a hidden `.secret` span. */
export function maskSecretsIn(root: Element): void {
  const doc = root.ownerDocument;
  const walker = doc.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const texts: Text[] = [];
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    if (!node.parentElement?.closest(".secret")) texts.push(node);
  }
  for (const node of texts) {
    const parts = secretParts(node.data);
    if (!parts.some((p) => p.secret)) continue;
    node.replaceWith(
      ...parts.map((part) => {
        if (!part.secret) return part.text;
        const span = doc.createElement("span");
        markSecret(span, node.parentElement?.closest("a, summary, button") != null);
        span.textContent = part.text;
        return span;
      }),
    );
  }
}

/** Shows or hides the value `el` (a `.secret`) holds. */
function toggle(el: HTMLElement): void {
  const shown = !("shown" in el.dataset);
  if (shown) el.dataset.shown = "";
  else delete el.dataset.shown;
  el.title = shown ? HIDE : SHOW;
  el.setAttribute("aria-label", shown ? (el.textContent ?? "") : HIDDEN);
  if (el.hasAttribute("aria-pressed")) el.setAttribute("aria-pressed", String(shown));
}

/**
 * A press on a hidden value anywhere in `doc` shows it, and hides it again:
 * a click (not the end of a drag that selected words) or Enter / Space.
 * Values drawn from sanitized HTML have no handlers of their own.
 */
export function toggleSecrets(doc: Document): () => void {
  const at = (target: EventTarget | null) =>
    target instanceof Element ? target.closest<HTMLElement>(".secret") : null;
  const onclick = (event: MouseEvent) => {
    const el = at(event.target);
    if (!el) return;
    const selection = doc.getSelection();
    if (selection && !selection.isCollapsed) return;
    // Inside a link the press shows the value; it does not open the link.
    event.preventDefault();
    event.stopPropagation();
    toggle(el);
  };
  const onkey = (event: KeyboardEvent) => {
    const el = at(event.target);
    if (!el || el.getAttribute("role") !== "button" || (event.key !== "Enter" && event.key !== " ")) return;
    event.preventDefault();
    toggle(el);
  };
  doc.addEventListener("click", onclick, true);
  doc.addEventListener("keydown", onkey);
  return () => {
    doc.removeEventListener("click", onclick, true);
    doc.removeEventListener("keydown", onkey);
  };
}
