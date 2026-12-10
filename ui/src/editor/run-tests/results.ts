// What a finished test run printed (docs/specs/editor-tests.md): the plain
// text of its terminal for Fix, and each test's own result where the runner
// prints one per line (cargo test, nextest, go test -v).

import type { FoundTest } from "../highlight/protocol";

/** How many of the last lines Fix sends. */
const FIX_LINES = 200;

/** A terminal's output as plain lines: no colours, cursor moves or titles; a line redrawn with `\r` keeps its last text. */
export function plainLines(output: string): string[] {
  const text = output
    // biome-ignore lint/suspicious/noControlCharactersInRegex: taking terminal escapes out is the point.
    .replace(/\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b\[[\d;?<>=]*[ -/]*[@-~]|\x1b[@-_]/g, "")
    .replace(/\r\n/g, "\n");
  return text.split("\n").map((line) => line.slice(line.lastIndexOf("\r") + 1));
}

/** The end of the output that Fix sends with the task. */
export function failureText(output: string): string {
  const lines = plainLines(output);
  while (lines.length > 0 && lines.at(-1)?.trim() === "") lines.pop();
  return lines.slice(-FIX_LINES).join("\n");
}

/** Each test's result as the runner printed it, by the name it printed. */
export function printedResults(lines: readonly string[]): Map<string, boolean> {
  const results = new Map<string, boolean>();
  for (const line of lines) {
    // cargo test: `test a::b ... ok` / `... FAILED`
    const cargo = /^test (\S+) \.\.\. (ok|FAILED)\b/.exec(line);
    if (cargo?.[1]) results.set(cargo[1], cargo[2] === "ok");
    // nextest: `        PASS [   0.004s] (1/9) ovra-core a::b`
    const nextest = /^\s*(PASS|FAIL|SIGSEGV|TIMEOUT|ABORT)\s+\[[^\]]*\](?:\s+\(\d+\/\d+\))?\s+\S+\s+(\S+)\s*$/.exec(
      line,
    );
    if (nextest?.[2]) results.set(nextest[2], nextest[1] === "PASS");
    // go test -v: `--- PASS: TestX (0.00s)`
    const go = /^\s*--- (PASS|FAIL): (\S+)/.exec(line);
    if (go?.[2]) results.set(go[2], go[1] === "PASS");
  }
  return results;
}

/** The result `printed` gives `test`: by its whole path, or a longer path that ends with it. */
export function resultOf(printed: ReadonlyMap<string, boolean>, test: FoundTest): boolean | undefined {
  const path = [...test.scopes, test.name].join("::");
  const exact = printed.get(path);
  if (exact !== undefined) return exact;
  for (const [name, passed] of printed) if (name.endsWith(`::${path}`)) return passed;
  return undefined;
}
