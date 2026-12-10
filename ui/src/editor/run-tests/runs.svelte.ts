// The editor's test runs (docs/specs/editor-tests.md): each in a new tab of
// the side's Terminal, a program the core runs with the person's own rights
// (`terminals.open` with `run`). Its exit code marks the test, or the file
// and the tests it printed a result for; a failure keeps its output for Fix,
// which starts a task through the Coordinator. Marks last until the window
// closes.

import { SvelteMap } from "svelte/reactivity";
import { agentSessions } from "../../agents/sessions.svelte";
import type { ProjectId, TerminalId } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";
import { showTerminal } from "../../terminal/open-in";
import { fitBytes } from "../agent-ask";
import type { FoundTest } from "../highlight/protocol";
import { failureText, plainLines, printedResults, resultOf } from "./results";
import { type Command, shown, type Target } from "./runner";

export type Mark = "running" | "passed" | "failed" | "not_run";

/** A mark and, once failed, what Fix sends; for `not_run`, `output` says why. */
export type Result = { mark: Mark; title: string; output: string; fixed: boolean };

/** The size a terminal starts at; its view fits it once shown. */
const SIZE = { cols: 100, rows: 30 };

/** A test's key in its file; the file's own mark has "". */
export function testKey(test: FoundTest): string {
  return [...test.scopes, test.name].join("\n");
}

function at(project: ProjectId, path: string, key: string): string {
  return `${project}\n${path}\n${key}`;
}

type Running = { project: ProjectId; path: string; title: string; test: FoundTest | null; tests: readonly FoundTest[] };

export class TestRuns {
  private readonly results = new SvelteMap<string, Result>();
  private readonly running = new Map<TerminalId, Running>();
  /** Exits that came while a `terminals.open` had not answered: one may be its. */
  private readonly early = new Map<TerminalId, number | null>();
  private opening = 0;

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => {
      if (event.type !== "terminals.exited") return;
      if (this.running.has(event.data.id)) void this.ended(event.data.id, event.data.code);
      else if (this.opening > 0) this.early.set(event.data.id, event.data.code);
    });
  }

  /** The mark of test `key` ("" for the file) of `path`. */
  result(project: ProjectId, path: string, key: string): Result | undefined {
    return this.results.get(at(project, path, key));
  }

  /** Runs `target` of `path` with `command` in a new Terminal tab; false, and the mark says why, when it could not. */
  async run(project: ProjectId, path: string, target: Target, command: Command): Promise<boolean> {
    const title = shown(command.run);
    const test = "test" in target ? target.test : null;
    const where = at(project, path, test ? testKey(test) : "");
    const notRun = (why: string) => {
      this.results.set(where, { mark: "not_run", title, output: why, fixed: false });
      return false;
    };
    let id: TerminalId;
    this.opening++;
    try {
      const params = { project, size: SIZE, run: command.run, ...(command.cwd ? { cwd: command.cwd } : {}) };
      id = (await this.transport.call({ method: "terminals.open", params })).data.id;
    } catch (err) {
      return notRun(err instanceof Error ? err.message : String(err));
    } finally {
      this.opening--;
    }
    const code = this.early.get(id);
    const exited = this.early.has(id);
    if (this.opening === 0) this.early.clear();
    if (!showTerminal(id, title, project)) {
      // Nobody here could see or stop it.
      await this.transport.call({ method: "terminals.close", params: { id } }).catch(() => {});
      return notRun("Open this project's window to run its tests.");
    }
    this.results.set(where, { mark: "running", title, output: "", fixed: false });
    this.running.set(id, { project, path, title, test, tests: "test" in target ? [] : target.tests });
    if (exited) await this.ended(id, code ?? null);
    return true;
  }

  /** Fix of a failed test: a task with the test's name, the command and its output. Once per failure. */
  async fix(project: ProjectId, path: string, test: FoundTest): Promise<void> {
    const where = at(project, path, testKey(test));
    const result = this.results.get(where);
    if (result?.mark !== "failed" || result.fixed) return;
    this.results.set(where, { ...result, fixed: true });
    const name = [...test.scopes, test.name].join(" > ");
    try {
      await agentSessions(this.transport).tellCoordinator(project, `Fix the failing test \`${name}\` in \`${path}\`.`, [
        { kind: "terminal", title: result.title, text: fitBytes(result.output) },
      ]);
    } catch (err) {
      this.results.set(where, { ...result, fixed: false });
      throw err;
    }
  }

  private async ended(id: TerminalId, code: number | null): Promise<void> {
    const run = this.running.get(id);
    if (!run) return;
    this.running.delete(id);
    const { project, path, title, test } = run;
    const own = at(project, path, test ? testKey(test) : "");
    if (code === null) {
      this.results.delete(own);
      return;
    }
    const output = await this.transport
      .call({ method: "terminals.scrollback", params: { id } })
      .then(({ data }) => data.data)
      .catch(() => "");
    const failed = failureText(output);
    const mark = (passed: boolean): Result => ({
      mark: passed ? "passed" : "failed",
      title,
      output: passed ? "" : failed,
      fixed: false,
    });
    this.results.set(own, mark(code === 0));
    if (test) return;
    const printed = printedResults(plainLines(output));
    for (const each of run.tests) {
      const where = at(project, path, testKey(each));
      const passed = code === 0 ? true : resultOf(printed, each);
      if (passed === undefined) this.results.delete(where);
      else this.results.set(where, mark(passed));
    }
  }
}

const instances = new WeakMap<Transport, TestRuns>();

/** The window's test runs over `transport`. */
export function testRuns(transport: Transport): TestRuns {
  let runs = instances.get(transport);
  if (!runs) {
    runs = new TestRuns(transport);
    instances.set(transport, runs);
  }
  return runs;
}
