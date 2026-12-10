// What a re-recorded session changed in the CLI's protocol, not in the
// model's words: compares the shape of each fixture in two folders.
//
//   node tests/agents/shape.ts <committed fixtures> <recorded fixtures>
//
// A line's shape is its key paths (arrays as `[]`) and the values of the
// keys that name a kind of message (`type`, `subtype`, ...). What the model
// chose (a tool's input, text, thinking) is left out: it differs between
// runs of the same CLI. Prints what was added and removed per fixture and
// exits 1 when anything was, so the nightly job can report it.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const KINDS = new Set(["type", "subtype", "role", "method", "behavior", "stop_reason", "permissionMode"]);
const MODEL = new Set(["input", "text", "thinking", "signature", "content", "message", "result", "prompt"]);

function walk(value: unknown, path: string, out: Set<string>): void {
  if (Array.isArray(value)) {
    for (const item of value) walk(item, `${path}[]`, out);
    return;
  }
  if (value === null || typeof value !== "object") return;
  for (const [key, inner] of Object.entries(value)) {
    const at = path ? `${path}.${key}` : key;
    out.add(at);
    if (KINDS.has(key) && typeof inner === "string") out.add(`${at}=${inner}`);
    // A content block's kind still counts; its text does not.
    if (MODEL.has(key) && typeof inner === "string") continue;
    if (key === "input" || key === "tool_input") continue;
    walk(inner, at, out);
  }
}

export function shape(text: string): Set<string> {
  const out = new Set<string>();
  for (const line of text.split("\n")) {
    if (!line.trim()) continue;
    walk(JSON.parse(line), "", out);
  }
  return out;
}

function fixtures(folder: string): Map<string, Set<string>> {
  const found = new Map<string, Set<string>>();
  for (const name of readdirSync(folder)
    .filter((n) => n.endsWith(".jsonl"))
    .sort()) {
    found.set(name, shape(readFileSync(join(folder, name), "utf8")));
  }
  return found;
}

const [before, after] = process.argv.slice(2);
if (!before || !after) {
  console.error("usage: node tests/agents/shape.ts <committed fixtures> <recorded fixtures>");
  process.exit(2);
}
const old = fixtures(before);
const now = fixtures(after);
const report: string[] = [];
for (const name of new Set([...old.keys(), ...now.keys()])) {
  const a = old.get(name) ?? new Set<string>();
  const b = now.get(name) ?? new Set<string>();
  const added = [...b].filter((k) => !a.has(k)).sort();
  const removed = [...a].filter((k) => !b.has(k)).sort();
  if (added.length + removed.length === 0) continue;
  report.push(`### ${name}`, ...added.map((k) => `+ ${k}`), ...removed.map((k) => `- ${k}`), "");
}
if (report.length) {
  console.log(report.join("\n"));
  process.exit(1);
}
console.log("The recorded sessions have the shape of the committed fixtures.");
