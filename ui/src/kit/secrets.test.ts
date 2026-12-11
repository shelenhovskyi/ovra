import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { plainChat, renderChat } from "../agents/markdown";
import { paintCodeBlocks } from "../viewers/paint-code";
import { maskSecretsIn, secretParts, secretSpans, TOKEN_PREFIXES, toggleSecrets, withoutSecrets } from "./secrets";

/** The secret values `text` holds, as the person would see them hidden. */
const hidden = (text: string) => secretSpans(text).map(({ start, end }) => text.slice(start, end));

// Made-up values in the shapes real ones have.
const JWT = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
const CASES: [string, string[]][] = [
  // The owner's case (2026-12-11): a link with a personal access code.
  ["https://cd5sf23x9f1j30-7860.proxy.runpod.net/?code=0uR9SaDIjpjf", ["0uR9SaDIjpjf"]],
  ["open https://x.example/cb?state=abc&access_token=ya29.a0AfH6SMB and go", ["ya29.a0AfH6SMB"]],
  [
    "https://bucket.s3.amazonaws.com/f?X-Amz-Credential=AKIAXYZ%2F2026&X-Amz-Signature=9f86d081884c7d65",
    ["AKIAXYZ%2F2026", "9f86d081884c7d65"],
  ],
  ["curl -H 'Authorization: Bearer abcdefghijklmnop1234' https://api.example", ["abcdefghijklmnop1234"]],
  ["Cookie: session=0123456789abcdef", ["session=0123456789abcdef"]],
  ["export RUNPOD_API_KEY=rpa_0123456789ABCDEFGHIJ", ["rpa_0123456789ABCDEFGHIJ"]],
  ['password: "hunter2hunter2"', ["hunter2hunter2"]],
  ["git clone https://bob:s3cretPass9@github.com/o/r.git", ["s3cretPass9"]],
  ["token ghp_0123456789abcdefghij0123456789abcdef in the log", ["ghp_0123456789abcdefghij0123456789abcdef"]],
  ["sk-ant-api03-abcdefghijklmnopqrstuvwxyz", ["sk-ant-api03-abcdefghijklmnopqrstuvwxyz"]],
  ["AWS AKIAIOSFODNN7EXAMPLE here", ["AKIAIOSFODNN7EXAMPLE"]],
  [`jwt ${JWT}`, [JWT]],
  ['{"api_key": "abcd1234efgh5678", "password": "hunter2hunter2"}', ["abcd1234efgh5678", "hunter2hunter2"]],
  ["Set-Cookie: sid=0123456789abcdef; Path=/", ["sid=0123456789abcdef; Path=/"]],
  ["-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nIBAAK\n-----END RSA PRIVATE KEY-----", ["MIIEow\nIBAAK"]],
];

it("hides the values of keys, passwords and access codes, and only the values", () => {
  for (const [text, values] of CASES) expect(hidden(text), text).toEqual(values);
});

it("leaves ordinary words, code and placeholders alone", () => {
  for (const text of [
    "The tests passed (code 200), 2983 of them.",
    "https://example.com/search?q=runpod&page=2",
    "RUNPOD_POD_ID=<id> uv run python server.py link Triare",
    "function login(token: string, password: getPassword()) {}",
    "password = changeme1",
    "const key = process.env.API_KEY;",
    "sk-learn is a library; ghp_ is a GitHub prefix",
    "Edit `src/a.ts:12` and run `just check`.",
    "Fixed the session cookie: the SameSite flag was missing on it",
    "Authorization: required for every call",
    "Use bearer authentication/authorization here",
    "fetch(`https://h.example/cb?code=${code}`)",
    "curl 'https://h.example/?token={{token}}'",
  ])
    expect(hidden(text), text).toEqual([]);
});

it("knows every token prefix the core's audit log redacts", () => {
  const rust = readFileSync(`${import.meta.dirname}/../../../crates/core/src/audit/input.rs`, "utf8");
  const list = rust.slice(rust.indexOf("TOKEN_KINDS"), rust.indexOf("];", rust.indexOf("TOKEN_KINDS")));
  const prefixes = [...list.matchAll(/\("([^"]+)",/g)].map((m) => m[1]);
  expect(prefixes.length).toBeGreaterThan(5);
  for (const prefix of prefixes) expect(TOKEN_PREFIXES).toContain(prefix);
});

it("cuts a text into plain and hidden parts that join back to it", () => {
  const text = "a https://h.example/?code=0uR9SaDIjpjf b ?token=abcdef123 c";
  const parts = secretParts(text);
  expect(parts.map((p) => p.text).join("")).toBe(text);
  expect(parts.filter((p) => p.secret).map((p) => p.text)).toEqual(["0uR9SaDIjpjf", "abcdef123"]);
  expect(withoutSecrets(text)).toBe("a https://h.example/?code=•••••• b ?token=•••••• c");
});

it("hides access codes in an agent's answer, in code blocks, links and text, keeping the characters", () => {
  const root = document.createElement("div");
  root.innerHTML = renderChat(
    [
      "Links now:",
      "",
      "```",
      "https://pod-7860.proxy.runpod.net/?code=0uR9SaDIjpjf",
      "```",
      "",
      "Or open <https://pod-7860.proxy.runpod.net/?code=bM_c1c2CUtSr>, token `ghp_0123456789abcdefghij0123456789abcdef`.",
    ].join("\n"),
  );
  const secrets = [...root.querySelectorAll<HTMLElement>(".secret")];
  expect(secrets.map((s) => s.textContent)).toEqual([
    "0uR9SaDIjpjf",
    "bM_c1c2CUtSr",
    "ghp_0123456789abcdefghij0123456789abcdef",
  ]);
  for (const s of secrets) {
    // Inside the link the link is the control; elsewhere the value is one.
    expect(s.getAttribute("role")).toBe(s.closest("a") ? null : "button");
    expect(s.getAttribute("aria-label")).toBe("Hidden value");
  }
  // The link still opens the real address, and the block's own Copy gives it whole.
  expect(root.querySelector("a")?.getAttribute("href")).toContain("code=bM_c1c2CUtSr");
  expect(root.querySelector("pre")?.textContent).toContain("?code=0uR9SaDIjpjf");
  // Masking again (the phone writes link addresses out) wraps nothing twice.
  maskSecretsIn(root);
  expect(root.querySelectorAll(".secret .secret")).toHaveLength(0);
});

it("shows a hidden value on a press and hides it on the next, but not at the end of a drag", () => {
  const root = document.createElement("div");
  root.innerHTML = renderChat("Link: `https://h.example/?code=0uR9SaDIjpjf`");
  document.body.append(root);
  const stop = toggleSecrets(document);
  const secret = root.querySelector<HTMLElement>(".secret") as HTMLElement;
  secret.click();
  expect("shown" in secret.dataset).toBe(true);
  expect(secret.getAttribute("aria-label")).toBe("0uR9SaDIjpjf");
  secret.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  expect("shown" in secret.dataset).toBe(false);

  const selection = window.getSelection() as Selection;
  selection.selectAllChildren(root);
  secret.click();
  expect("shown" in secret.dataset).toBe(false);
  selection.removeAllRanges();
  stop();
  root.remove();
});

it("leaves a code block that hides a value uncoloured, so colours never redraw it shown", () => {
  const root = document.createElement("div");
  root.innerHTML = renderChat("```sh\ncurl 'https://h.example/?token=abcdef123456'\n```");
  paintCodeBlocks(root);
  expect(root.querySelector("pre .secret")?.textContent).toBe("abcdef123456");
});

it("keeps a hidden value hidden in the words read out or quoted from an answer", () => {
  expect(plainChat("Open https://h.example/?code=0uR9SaDIjpjf now")).toBe("Open https://h.example/?code=•••••• now");
});

it("inside a link a hidden value is no control of its own, and a press still shows it", () => {
  const root = document.createElement("div");
  root.innerHTML = renderChat("Open <https://h.example/?code=0uR9SaDIjpjf>");
  document.body.append(root);
  const stop = toggleSecrets(document);
  const secret = root.querySelector<HTMLElement>("a .secret") as HTMLElement;
  expect(secret.hasAttribute("role")).toBe(false);
  expect(secret.hasAttribute("tabindex")).toBe(false);
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  secret.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
  expect("shown" in secret.dataset).toBe(true);
  stop();
  root.remove();
});
