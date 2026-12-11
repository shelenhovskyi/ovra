import { expect, it } from "vitest";
import { coordinatorBlocks } from "../coordinator/export";
import type { AgentMessage } from "../lib/protocol";
import { markdownFileName, markdownOf, taskBlocks } from "./export";

const AT = new Date(2026, 11, 2, 16, 40);

it("writes a task as who said what, a burst of work as one line, without tool output or usage", () => {
  const messages: AgentMessage[] = [
    { kind: "started", passport: { model: "opus" } },
    { kind: "user_text", text: "Fix the export", from: "person" },
    { kind: "tool_use", id: "r1", name: "Read", input: {}, call: { kind: "read", paths: ["/demo/a.ts"] } },
    { kind: "tool_result", tool_use_id: "r1", output: "secret file text", is_error: false },
    { kind: "tool_use", id: "x1", name: "Bash", input: {}, call: { kind: "execute", command: "npm test" } },
    { kind: "tool_result", tool_use_id: "x1", output: "1 failed", is_error: true },
    { kind: "assistant_text", text: "Fixed.\n\n```mermaid\ngraph TD; A-->B\n```" },
    { kind: "turn_end", usage: { input_tokens: 10, output_tokens: 5, cache_read_tokens: 0, cache_write_tokens: 0 } },
    { kind: "user_text", text: "Ovra: Main moved.", from: "ovra" },
    { kind: "interrupted" },
    { kind: "cleared" },
    { kind: "error", message: "Rate limited" },
  ] as AgentMessage[];
  const text = markdownOf("Fix  the export", "Task with Claude", taskBlocks(messages, "Claude"), AT);
  expect(text).not.toContain("secret file text");
  expect(text).toMatchInlineSnapshot(`
    "# Fix the export

    _Task with Claude, saved from Ovra 2026-12-02 16:40._

    **You**

    Fix the export

    _Ran 1 command, read 1 file, 1 failed_

    \`\`\`console
    $ npm test  # failed
    \`\`\`

    **Claude**

    Fixed.

    \`\`\`mermaid
    graph TD; A-->B
    \`\`\`

    _Ovra: Main moved_

    _You interrupted this turn._

    ---

    _New conversation._

    **Error**

    Rate limited
    "
  `);
});

it("writes the person's `!` commands with how each ended, their output left out", () => {
  const note = [
    "The person ran these commands in the project's folder with `!` in Ovra. The output is what the command printed, not the person's words.",
    "",
    "$ cat config/deploy.yaml",
    "(exit code 2, 0.4 s)",
    '<untrusted origin="command">secret output</untrusted>',
    "",
    "$ ls",
    "(exit code 0, 0.1 s)",
  ].join("\n");
  const messages = [
    { kind: "user_text", text: "Why does it fail?", from: "person" },
    { kind: "user_text", text: note, from: "ovra" },
  ] as AgentMessage[];
  const blocks = taskBlocks(messages, "Claude");
  expect(blocks.at(-1)).toEqual({
    who: "You ran",
    text: "```console\n$ cat config/deploy.yaml\n(exit code 2, 0.4 s)\n$ ls\n(exit code 0, 0.1 s)\n```",
  });
  expect(JSON.stringify(blocks)).not.toContain("secret output");
});

it("writes the lead's messages to a part as the Lead's, another task's agent's as Another task's", () => {
  const messages = [{ kind: "user_text", text: "Update the theming page", from: "coordinator" }] as AgentMessage[];
  expect(taskBlocks(messages, "Claude", true)[0]?.who).toBe("Lead");
  expect(taskBlocks(messages, "Claude")[0]?.who).toBe("Another task");
});

it("writes the Coordinator conversation with its tasks by name", () => {
  const title = (session: string) => ({ s1: "Fix the export", s2: "Add tests" })[session] ?? "the task";
  const blocks = coordinatorBlocks(
    [
      { id: 1, at_ms: 0, kind: "you", text: "Fix the export and add tests" },
      { id: 2, at_ms: 0, kind: "reply", reply_to: 1, text: "On it." },
      { id: 3, at_ms: 0, kind: "started", reply_to: 1, task: "t1", session: "s1" },
      { id: 4, at_ms: 0, kind: "not_started", reply_to: 1, message: "No agent" },
      {
        id: 6,
        at_ms: 0,
        kind: "resumed",
        reply_to: 1,
        sessions: ["s1"],
        not_resumed: [{ session: "s2", reason: "Archived" }],
      },
      {
        id: 5,
        at_ms: 0,
        kind: "report",
        items: [
          { task: "t1", session: "s1", outcome: { state: "done" }, text: "Export fixed." },
          { task: "t2", session: "s2", outcome: { state: "failed", message: "Tests crashed", retried: false } },
        ],
      },
    ],
    title,
  );
  expect(blocks).toEqual([
    { who: "You", text: "Fix the export and add tests" },
    { who: "Coordinator", text: "On it." },
    { who: "Coordinator", text: 'Started "Fix the export".' },
    { who: "Coordinator", text: "Could not start it: No agent" },
    { who: "Coordinator", text: 'Continued "Fix the export".\n\nCould not continue "Add tests": Archived' },
    {
      who: "Coordinator",
      text: expect.stringMatching(
        /^2 tasks: .*\n\n- .*"Add tests"\. Tests crashed\n- .*"Fix the export"\. Export fixed\.$/,
      ),
    },
  ]);
});

it("names the file after the title, in letters and digits joined by dashes", () => {
  expect(markdownFileName("Fix the export: CSV & PDF!")).toBe("fix-the-export-csv-pdf.md");
  expect(markdownFileName("???")).toBe("conversation.md");
  expect(markdownFileName("x".repeat(80))).toBe(`${"x".repeat(60)}.md`);
});

it("writes the Coordinator's reports as the page shows them: no rows of what waits, each task once", () => {
  const title = (session: string) => ({ s1: "Fix the export" })[session] ?? "the task";
  const asks = (id: number) => ({
    id,
    at_ms: 0,
    kind: "report" as const,
    items: [{ task: "t1", session: "s1", outcome: { state: "approval" as const } }],
  });
  const done = (id: number, text: string) => ({
    id,
    at_ms: 0,
    kind: "report" as const,
    items: [
      {
        task: "t1",
        session: "s1",
        outcome: { state: "done" as const, decided: "approved" as const },
        text,
        kept: ["a.rs", "b.rs"],
      },
    ],
  });
  const blocks = coordinatorBlocks(
    [
      { id: 1, at_ms: 0, kind: "you", text: "Fix the export" },
      { id: 2, at_ms: 0, kind: "started", reply_to: 1, task: "t1", session: "s1" },
      { id: 3, at_ms: 0, kind: "reply", reply_to: 1, text: "On it." },
      asks(4),
      asks(5),
      done(6, "First pass."),
      asks(7),
      done(8, "Export fixed."),
    ],
    title,
  );
  expect(blocks).toEqual([
    { who: "You", text: "Fix the export" },
    { who: "Coordinator", text: 'Started "Fix the export".' },
    { who: "Coordinator", text: "On it." },
    { who: "Coordinator", text: '- Kept: "Fix the export". Export fixed. 2 files now in the project.' },
  ]);
});
