import { expect, it } from "vitest";
import type { RunInfo } from "../lib/protocol";
import { runCopy } from "./commands.svelte";

const run = (state: RunInfo["state"], lines: string[]): RunInfo =>
  ({
    id: 1,
    project: "p1",
    command: "cat deploy.yaml",
    state,
    lines,
    dropped: 0,
    after_seq: 0,
    started_ms: 0,
    to_agent: "waits",
  }) as unknown as RunInfo;

it("copies a run as a console block with how it ended, for a ticket", () => {
  const ended = run({ state: "ended", end: { kind: "exited", code: 2 }, ms: 400 }, ["no such file", "```"]);
  expect(runCopy(ended)).toBe("````console\n$ cat deploy.yaml\nno such file\n```\n````\nFailed, exit 2 · 0.4 s");
  expect(runCopy(run({ state: "running" }, []))).toBe("```console\n$ cat deploy.yaml\n```");
});
