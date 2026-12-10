// The shown file's tests and their runner, for its run marks
// (docs/specs/editor-tests.md). The runner is looked up once per buffer:
// reopening the file looks again.

import type { ProjectId } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";
import type { Buffer } from "../buffers.svelte";
import type { FoundTest } from "../highlight/protocol";
import { findRunner, type Read, type Runner, testsOf } from "./runner";

export type Found = { path: string; tests: FoundTest[]; runner: Runner };

const runners = new WeakMap<Buffer, Promise<Runner | null>>();

/** A project file's text through the core; null when it cannot be read as text. */
function reader(transport: Transport, project: ProjectId): Read {
  return (path) =>
    transport.call({ method: "fs.read_file", params: { project, path } }).then(
      ({ data }) => (data.body.kind === "text" ? data.body.text : null),
      () => null,
    );
}

/** The tests of `buffer`'s text that a runner of the project runs; null when there are none. */
export async function findTests(transport: Transport, project: ProjectId, buffer: Buffer): Promise<Found | null> {
  const path = buffer.path;
  const tests = testsOf(path, await buffer.tests());
  if (tests.length === 0) return null;
  let runner = runners.get(buffer);
  if (!runner) {
    runner = findRunner(path, reader(transport, project));
    runners.set(buffer, runner);
  }
  const found = await runner;
  return found && { path, tests, runner: found };
}
